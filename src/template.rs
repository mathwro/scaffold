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
            "Add a file or choose a Python environment"
        );
        validate_paths(self.files.keys().map(String::as_str))
    }
}

fn validate_paths<'a>(paths: impl Iterator<Item = &'a str>) -> Result<()> {
    let mut files = HashSet::new();
    for path in paths {
        ensure!(
            !path.contains(['\\', ':', '*', '?', '"', '<', '>', '|'])
                && !path.chars().any(char::is_control)
                && path.split('/').all(|part| !part.is_empty()
                    && !part.ends_with(['.', ' '])
                    && !part.eq_ignore_ascii_case(".git")
                    && !part.eq_ignore_ascii_case(".venv")),
            "Use a relative path with / separators, outside .git and .venv: {path:?}"
        );
        ensure!(files.insert(path.to_lowercase()), "Duplicate file: {path}");
    }
    for file in &files {
        for parent in Path::new(file).ancestors().skip(1) {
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
}

pub fn validate_name(name: &str) -> Result<()> {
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
    pub fn load() -> Result<Self> {
        let home = env::var_os("SCAFFOLD_HOME")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .or_else(|| dirs::config_dir().map(|dir| dir.join("scaffold")))
            .context("No configuration directory found; set SCAFFOLD_HOME")?;
        let dir = home.join("templates");
        let templates = toml::from_str(include_str!("builtins.toml"))?;
        let mut catalog = Self { dir, templates };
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
            catalog.templates.insert(
                name.to_owned(),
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
        self.templates.insert(name.to_owned(), template.clone());
        Ok(())
    }
}
