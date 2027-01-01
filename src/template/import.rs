use std::{fs, path::Path};

use anyhow::{Context, Result, ensure};
use ignore::{DirEntry, WalkBuilder};

use super::{Catalog, Template};

const MAX_FILE_BYTES: u64 = 1024 * 1024;
const MAX_TEMPLATE_BYTES: usize = 8 * 1024 * 1024;
const MAX_ENTRIES: usize = 1000;

impl Catalog {
    pub fn import(&self, source: &Path) -> Result<Template> {
        ensure!(
            source.is_dir(),
            "Not a project directory: {}",
            source.display()
        );
        let root = source.canonicalize()?;
        let storage = self.dir.canonicalize().ok();
        let walker = WalkBuilder::new(&root)
            .hidden(false)
            .parents(false)
            .git_global(false)
            .require_git(false)
            .follow_links(false)
            .max_filesize(Some(MAX_FILE_BYTES))
            .filter_entry(move |entry| Some(entry.path()) != storage.as_deref() && include(entry))
            .build();
        let mut template = Template::default();
        let mut bytes = 0;
        for entry in walker {
            let entry = entry?;
            if let Some(error) = entry.error() {
                anyhow::bail!("Cannot apply ignore rules: {error}");
            }
            let Some(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            let text = if kind.is_dir() {
                // Don't turn directories containing only excluded files into empty folders.
                if entry.depth() == 0 || fs::read_dir(path)?.next().is_some() {
                    continue;
                }
                String::new()
            } else if kind.is_file() {
                let data =
                    fs::read(path).with_context(|| format!("Cannot read {}", path.display()))?;
                if data.contains(&0) {
                    continue;
                }
                let Ok(text) = String::from_utf8(data) else {
                    continue;
                };
                text
            } else {
                continue;
            };
            bytes += text.len();
            ensure!(
                template.files.len() < MAX_ENTRIES && bytes <= MAX_TEMPLATE_BYTES,
                "Import exceeds 1,000 entries or 8 MiB. Choose a smaller directory or exclude files in .ignore"
            );
            let relative = path
                .strip_prefix(&root)?
                .to_str()
                .context("Template paths must be UTF-8")?;
            let mut relative = relative.replace(std::path::MAIN_SEPARATOR, "/");
            if kind.is_dir() {
                relative.push('/');
            }
            template.files.insert(relative, text);
        }
        ensure!(
            !template.files.is_empty(),
            "No importable text files or empty folders in {}",
            source.display()
        );
        template.validate()?;
        Ok(template)
    }
}

fn include(entry: &DirEntry) -> bool {
    if entry.depth() == 0 {
        return true;
    }
    let name = entry.file_name().to_ascii_lowercase();
    let Some(name) = name.to_str() else {
        return true;
    };
    if entry.file_type().is_some_and(|kind| kind.is_dir()) {
        return !matches!(
            name,
            ".git"
                | ".hg"
                | ".svn"
                | ".venv"
                | "venv"
                | "__pycache__"
                | ".pytest_cache"
                | ".mypy_cache"
                | ".ruff_cache"
                | ".tox"
                | "node_modules"
                | ".next"
                | "target"
                | "dist"
                | "build"
                | "coverage"
                | ".cache"
                | ".ssh"
                | ".aws"
        );
    }
    !matches!(
        name,
        ".git"
            | ".env"
            | ".npmrc"
            | ".pypirc"
            | ".netrc"
            | ".git-credentials"
            | "credentials.json"
            | "id_rsa"
            | "id_ed25519"
            | ".ds_store"
    ) && (!name.starts_with(".env.")
        || matches!(name, ".env.example" | ".env.sample" | ".env.template"))
        && !name.ends_with(".pem")
        && !name.ends_with(".key")
}
