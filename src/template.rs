mod import;

use std::{
    collections::{BTreeMap, HashSet},
    env, fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize, ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Environment {
    #[default]
    None,
    Uv,
    Venv,
}

impl Environment {
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Uv => "uv",
            Self::Venv => "venv",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::None => Self::Uv,
            Self::Uv => Self::Venv,
            Self::Venv => Self::None,
        }
    }
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Template {
    #[serde(default)]
    pub env: Environment,
    pub files: BTreeMap<String, String>,
}

impl Template {
    pub fn is_python(&self) -> bool {
        self.env != Environment::None
            || self.files.keys().any(|path| {
                let file = path.rsplit('/').next().unwrap();
                matches!(
                    file,
                    "pyproject.toml"
                        | "requirements.txt"
                        | "Pipfile"
                        | "setup.cfg"
                        | ".python-version"
                ) || file.ends_with(".py")
                    || file.ends_with(".pyi")
                    || file.ends_with(".pyw")
            })
    }

    pub fn validate_path(&self, path: &str, replacing: Option<&str>) -> Result<()> {
        let others = self
            .files
            .keys()
            .map(String::as_str)
            .filter(|p| Some(*p) != replacing);
        validate_paths(others.chain([path]))
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            !self.files.is_empty() || self.env != Environment::None,
            "Add a file or folder, or choose a Python environment"
        );
        for (path, body) in &self.files {
            ensure!(
                !path.ends_with('/') || body.is_empty(),
                "Folder cannot have file contents: {path}"
            );
        }
        validate_paths(self.files.keys().map(String::as_str))
    }
}

fn validate_paths<'a>(paths: impl Iterator<Item = &'a str>) -> Result<()> {
    let mut files = HashSet::new();
    for path in paths {
        ensure!(
            !path.contains(['\\', ':', '*', '?', '"', '<', '>', '|'])
                && !path.chars().any(char::is_control)
                && path
                    .strip_suffix('/')
                    .unwrap_or(path)
                    .split('/')
                    .all(|part| !part.is_empty()
                        && !part.ends_with(['.', ' '])
                        && !part.eq_ignore_ascii_case(".git")
                        && !part.eq_ignore_ascii_case(".venv")),
            "Use a relative path with / separators, outside .git and .venv: {path:?}"
        );
        ensure!(files.insert(path.to_lowercase()), "Duplicate path: {path}");
    }
    for file in &files {
        let path = file.strip_suffix('/').unwrap_or(file);
        ensure!(
            path == file || !files.contains(path),
            "Both file and folder: {path}"
        );
        for parent in Path::new(path).ancestors().skip(1) {
            ensure!(
                !files.contains(parent.to_str().unwrap()),
                "A file blocks the directory for {file}"
            );
        }
    }
    Ok(())
}

pub struct Catalog {
    pub dir: PathBuf,
    pub templates: BTreeMap<String, Template>,
    // Each personal template may shadow a built-in that deletion should restore.
    originals: BTreeMap<String, Option<Template>>,
}

fn validate_name(name: &str) -> Result<()> {
    ensure!(
        !name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_')),
        "Use lowercase letters, digits, - or _ for template names"
    );
    Ok(())
}

impl Catalog {
    pub fn validate_new_name(&self, name: &str) -> Result<()> {
        validate_name(name)?;
        ensure!(
            !self.templates.contains_key(name),
            "That template already exists: {name}"
        );
        Ok(())
    }

    pub fn load() -> Result<Self> {
        let home = env::var_os("SCAFFOLD_HOME")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .or_else(|| dirs::config_dir().map(|dir| dir.join("scaffold")))
            .context("No configuration directory found; set SCAFFOLD_HOME")?;
        let dir = home.join("templates");
        let templates = toml::from_str(include_str!("builtins.toml"))?;
        let mut catalog = Self {
            dir,
            templates,
            originals: BTreeMap::new(),
        };
        let entries = match fs::read_dir(&catalog.dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(catalog),
            Err(e) => return Err(e).with_context(|| catalog.dir.display().to_string()),
        };
        for entry in entries {
            let path = entry?.path();
            if path.extension().is_none_or(|ext| ext != "toml") {
                continue;
            }
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .context("Invalid template filename")?;
            let load = || -> Result<Template> {
                validate_name(name)?;
                let template: Template = toml::from_str(&fs::read_to_string(&path)?)?;
                template.validate()?;
                Ok(template)
            };
            catalog.install(
                name,
                load().with_context(|| format!("Cannot load {}", path.display()))?,
            );
        }
        Ok(catalog)
    }

    pub fn save(&mut self, name: &str, template: &Template) -> Result<()> {
        validate_name(name)?;
        template.validate()?;
        fs::create_dir_all(&self.dir)?;
        let path = self.dir.join(format!("{name}.toml"));
        let mut file = NamedTempFile::new_in(&self.dir)?;
        file.write_all(toml::to_string_pretty(template)?.as_bytes())?;
        if self.templates.contains_key(name) {
            file.persist(path)?;
        } else {
            file.persist_noclobber(path)?;
        }
        self.install(name, template.clone());
        Ok(())
    }

    fn install(&mut self, name: &str, template: Template) {
        let previous = self.templates.insert(name.to_owned(), template);
        self.originals.entry(name.to_owned()).or_insert(previous);
    }

    pub fn is_personal(&self, name: &str) -> bool {
        self.originals.contains_key(name)
    }

    pub fn rename(&mut self, old: &str, new: &str) -> Result<()> {
        ensure!(self.is_personal(old), "Cannot rename a built-in template");
        self.validate_new_name(new)?;
        let source = self.dir.join(format!("{old}.toml"));
        let target = self.dir.join(format!("{new}.toml"));
        // Unlike rename, linking cannot overwrite a file created since the catalog loaded.
        fs::hard_link(&source, &target).with_context(|| format!("Cannot rename {old} to {new}"))?;
        if let Err(error) = fs::remove_file(&source) {
            fs::remove_file(&target).context("Rename incomplete: both template names remain")?;
            return Err(error).with_context(|| format!("Cannot remove {}", source.display()));
        }
        let template = self.uninstall(old);
        self.install(new, template);
        Ok(())
    }

    pub fn deletion_prompt(&self, name: &str) -> Option<String> {
        self.originals.get(name).map(|original| {
            if original.is_some() {
                format!("Delete your changes to '{name}' and restore the built-in template?")
            } else {
                format!("Permanently delete the personal template '{name}'?")
            }
        })
    }

    pub fn delete(&mut self, name: &str) -> Result<()> {
        ensure!(
            self.originals.contains_key(name),
            "Cannot delete a built-in template"
        );
        let path = self.dir.join(format!("{name}.toml"));
        fs::remove_file(&path).with_context(|| format!("Cannot delete {}", path.display()))?;
        self.uninstall(name);
        Ok(())
    }

    fn uninstall(&mut self, name: &str) -> Template {
        let template = self.templates.remove(name).unwrap();
        if let Some(original) = self.originals.remove(name).unwrap() {
            self.templates.insert(name.to_owned(), original);
        }
        template
    }
}
