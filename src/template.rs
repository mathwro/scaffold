mod categories;
mod import;

use std::{
    borrow::Cow,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dockerfile: Option<String>,
    pub files: BTreeMap<String, String>,
}

impl Template {
    pub fn from_file(path: &Path) -> Result<Self> {
        ensure!(path.is_file(), "Choose a regular template file");
        let text = fs::read_to_string(path)?;
        let template: Self = toml::from_str(&text)
            .map_err(|e: toml::de::Error| anyhow::anyhow!("Invalid template: {}", e.message()))?;
        template.validate()?;
        Ok(template)
    }

    fn write_to(&self, path: &Path, overwrite: bool) -> Result<()> {
        let mut file = NamedTempFile::new_in(path.parent().context("Missing template directory")?)?;
        file.write_all(toml::to_string_pretty(self)?.as_bytes())?;
        if overwrite {
            file.persist(path)?;
        } else {
            file.persist_noclobber(path)?;
        }
        Ok(())
    }

    pub fn dockerfile(&self) -> Option<&str> {
        self.dockerfile.as_deref().filter(|recipe| {
            !recipe.trim().is_empty()
                && !self.files.keys().any(|path| {
                    let root = path.split('/').next().unwrap();
                    root.eq_ignore_ascii_case("Dockerfile")
                        || root.eq_ignore_ascii_case(".dockerignore")
                })
        })
    }

    pub fn entries(&self, slug: &str, docker: bool) -> Result<Vec<(Cow<'_, str>, &str)>> {
        let mut entries = Vec::with_capacity(self.files.len() + if docker { 2 } else { 0 });
        for (path, body) in &self.files {
            let path = if path.contains("{{slug}}") {
                ensure!(
                    !slug.is_empty(),
                    "Project name needs an ASCII letter or digit for file names"
                );
                Cow::Owned(path.replace("{{slug}}", slug))
            } else {
                Cow::Borrowed(path.as_str())
            };
            entries.push((path, body.as_str()));
        }
        if docker {
            let recipe = self
                .dockerfile()
                .context("No optional Dockerfile available for this template")?;
            entries.push((Cow::Borrowed("Dockerfile"), recipe));
            entries.push((Cow::Borrowed(".dockerignore"), include_str!("dockerignore")));
        }
        // Expansion can turn two distinct template paths into the same file.
        if entries
            .iter()
            .any(|(path, _)| matches!(path, Cow::Owned(_)))
        {
            validate_paths(entries.iter().map(|(path, _)| path.as_ref()))?;
        }
        Ok(entries)
    }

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
    categories: categories::Categories,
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
    pub fn grouped(&self) -> Vec<(&str, &String)> {
        let mut rows: Vec<_> = self
            .templates
            .keys()
            .map(|name| (self.category(name), name))
            .collect();
        rows.sort_by_key(|&(category, _)| category);
        rows
    }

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
        Self::load_from(home.join("templates"))
    }

    fn load_from(dir: PathBuf) -> Result<Self> {
        let templates = toml::from_str(include_str!("builtins.toml"))?;
        let mut catalog = Self {
            categories: categories::Categories::load(&dir)
                .with_context(|| format!("Cannot load {}", dir.join(categories::FILE).display()))?,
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
            if path.ends_with(categories::FILE) || path.extension().is_none_or(|ext| ext != "toml")
            {
                continue;
            }
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .context("Invalid template filename")?;
            let template = validate_name(name)
                .and_then(|_| Template::from_file(&path))
                .with_context(|| format!("Cannot load {}", path.display()))?;
            catalog.install(name, template);
        }
        Ok(catalog)
    }

    pub fn save(&mut self, name: &str, template: &Template) -> Result<()> {
        validate_name(name)?;
        template.validate()?;
        fs::create_dir_all(&self.dir)?;
        let path = self.dir.join(format!("{name}.toml"));
        template.write_to(&path, self.templates.contains_key(name))?;
        self.install(name, template.clone());
        Ok(())
    }

    pub fn export(&self, name: &str, destination: &Path) -> Result<PathBuf> {
        ensure!(
            self.is_personal(name),
            "Only personal templates can be exported"
        );
        let mut path = std::path::absolute(destination)?;
        if path.is_dir() {
            path.push(format!("{name}.toml"));
        }
        ensure!(
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("toml")),
            "Enter an existing directory or a .toml file path"
        );
        let parent = path.parent().context("Missing export directory")?;
        ensure!(parent.is_dir(), "Export directory does not exist");
        ensure!(
            parent.canonicalize()? != self.dir.canonicalize()?,
            "Export outside the personal template directory"
        );
        ensure!(
            !path.try_exists()?,
            "File already exists: {}",
            path.display()
        );
        self.templates[name].write_to(&path, false)?;
        Ok(path)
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
        if let Err(error) = self.unlink_personal(old, &source, Some(new)) {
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
        self.unlink_personal(name, &path, None)
            .with_context(|| format!("Cannot delete {}", path.display()))?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn category_moves_survive_reload_without_creating_overrides() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let load = || Catalog::load_from(tmp.path().join("templates"));
        let mut catalog = load()?;
        catalog.create_category("Side Projects".into())?;
        let mut catalog = load()?;
        assert!(catalog.create_category("side projects".into()).is_err());
        assert!(catalog.create_category("Languages".into()).is_err());
        catalog.move_template("rust", "Side Projects")?;
        let mut catalog = load()?;
        assert_eq!(catalog.category("rust"), "Side Projects");
        assert!(!catalog.is_personal("rust"));
        assert!(!catalog.dir.join("rust.toml").exists());
        catalog.move_template("rust", "Languages")?;
        assert_eq!(load()?.category("rust"), "Languages");
        Ok(())
    }

    #[test]
    fn stale_browser_cannot_overwrite_another_sessions_moves() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let load = || Catalog::load_from(tmp.path().join("templates"));
        let mut first = load()?;
        let mut stale = load()?;
        first.create_category("Team".into())?;
        first.move_template("rust", "Team")?;
        assert!(stale.create_category("Other".into()).is_err());
        assert!(stale.move_template("basic", "Modules").is_err());
        let current = load()?;
        assert_eq!(current.category("rust"), "Team");
        assert_eq!(current.category("basic"), "General");
        Ok(())
    }

    #[test]
    fn personal_placement_follows_rename_but_not_reuse_of_a_deleted_name() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let load = || Catalog::load_from(tmp.path().join("templates"));
        let mut catalog = load()?;
        let template = catalog.templates["basic"].clone();
        catalog.save("first", &template)?;
        catalog.move_template("first", "Modules")?;
        catalog.rename("first", "second")?;
        let mut catalog = load()?;
        assert_eq!(catalog.category("second"), "Modules");
        catalog.delete("second")?;
        catalog.save("second", &template)?;
        assert_eq!(load()?.category("second"), "Personal");
        Ok(())
    }

    #[test]
    fn export_preserves_template_data_and_never_replaces_files() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut catalog = Catalog::load_from(tmp.path().join("templates"))?;
        let original = Template {
            env: Environment::Uv,
            dockerfile: Some("FROM python:3.14-slim\n".into()),
            files: BTreeMap::from([
                ("cache/".into(), String::new()),
                ("src/app.py".into(), "print('{{name}}')\n".into()),
            ]),
        };
        catalog.save("app", &original)?;
        let exported = catalog.export("app", tmp.path())?;
        let imported = Template::from_file(&exported)?;
        assert_eq!(imported.env, original.env);
        assert_eq!(imported.dockerfile(), original.dockerfile());
        assert_eq!(imported.files, original.files);

        fs::write(&exported, "keep this")?;
        assert!(catalog.export("app", &exported).is_err());
        assert_eq!(fs::read_to_string(exported)?, "keep this");
        assert!(
            catalog
                .export("app", &catalog.dir.join("rust.toml"))
                .is_err()
        );
        assert!(!catalog.dir.join("rust.toml").exists());
        Ok(())
    }
}
