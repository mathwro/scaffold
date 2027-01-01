use std::{fs, path::Path};

use anyhow::{Context, Result, ensure};
use ignore::{DirEntry, WalkBuilder};

use super::{Catalog, Template};

const MAX_FILE_BYTES: u64 = 1024 * 1024;
const MAX_TEMPLATE_BYTES: usize = 8 * 1024 * 1024;
const MAX_FILES: usize = 1000;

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
            if !entry.file_type().is_some_and(|kind| kind.is_file()) {
                continue;
            }
            let path = entry.path();
            let data = fs::read(path).with_context(|| format!("Cannot read {}", path.display()))?;
            if data.contains(&0) {
                continue;
            }
            let Ok(text) = String::from_utf8(data) else {
                continue;
            };
            bytes += text.len();
            ensure!(
                template.files.len() < MAX_FILES && bytes <= MAX_TEMPLATE_BYTES,
                "Import exceeds 1,000 files or 8 MiB. Choose a smaller directory or exclude files in .ignore"
            );
            let relative = path
                .strip_prefix(&root)?
                .to_str()
                .context("Template paths must be UTF-8")?;
            let relative = relative.replace(std::path::MAIN_SEPARATOR, "/");
            template.files.insert(relative, text);
        }
        ensure!(
            !template.files.is_empty(),
            "No importable text files in {}",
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
