use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{ErrorKind, Write},
    path::Path,
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use super::Catalog;

pub(super) const FILE: &str = ".categories.toml";
const DEFAULTS: [&str; 5] = [
    "General",
    "Infrastructure",
    "Languages",
    "Modules",
    "Personal",
];

#[derive(Default, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Categories {
    custom: BTreeSet<String>,
    assignments: BTreeMap<String, String>,
}

impl Categories {
    pub(super) fn load(dir: &Path) -> Result<Self> {
        let text = match fs::read_to_string(dir.join(FILE)) {
            Ok(text) => text,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        };
        let categories: Self = toml::from_str(&text)?;
        for name in &categories.custom {
            validate_label(name)?;
        }
        for name in categories.assignments.values() {
            ensure!(
                categories.names().any(|label| label == name),
                "Unknown category: {name}"
            );
        }
        Ok(categories)
    }

    fn names(&self) -> impl Iterator<Item = &str> {
        DEFAULTS
            .into_iter()
            .chain(self.custom.iter().map(String::as_str))
    }

    // Lock a stable sibling: saving atomically replaces the metadata file itself.
    fn begin_update(&self, dir: &Path) -> Result<(fs::File, Self)> {
        fs::create_dir_all(dir)?;
        let lock = fs::File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join(".categories.lock"))?;
        lock.try_lock().context("Categories are busy. Try again.")?;
        let current = Self::load(dir)?;
        ensure!(
            current == *self,
            "Categories changed in another session. Reopen Scaffold."
        );
        Ok((lock, current))
    }

    fn save(&self, dir: &Path) -> Result<()> {
        let mut file = NamedTempFile::new_in(dir)?;
        file.write_all(toml::to_string_pretty(self)?.as_bytes())?;
        file.persist(dir.join(FILE))?;
        Ok(())
    }
}

fn validate_label(name: &str) -> Result<()> {
    ensure!(
        !name.trim().is_empty() && name == name.trim() && !name.chars().any(char::is_control),
        "Enter a category name without surrounding spaces or control characters"
    );
    Ok(())
}

impl Catalog {
    pub fn category_names(&self) -> Vec<&str> {
        let mut names: Vec<_> = self.categories.names().collect();
        names.sort_unstable();
        names
    }

    pub fn default_category(&self, name: &str) -> &'static str {
        if self.is_personal(name) {
            return "Personal";
        }
        match name {
            "basic" => "General",
            "terraform" => "Infrastructure",
            "lua-module" | "powershell-module" => "Modules",
            _ => "Languages",
        }
    }

    pub(super) fn category(&self, name: &str) -> &str {
        self.categories
            .assignments
            .get(name)
            .map_or_else(|| self.default_category(name), String::as_str)
    }

    pub fn validate_new_category(&self, name: &str) -> Result<()> {
        validate_label(name)?;
        let key = name.to_lowercase();
        ensure!(
            !self
                .categories
                .names()
                .any(|label| label.to_lowercase() == key),
            "That category already exists: {name}"
        );
        Ok(())
    }

    pub fn create_category(&mut self, name: String) -> Result<()> {
        self.validate_new_category(&name)?;
        let (_lock, mut next) = self.categories.begin_update(&self.dir)?;
        next.custom.insert(name);
        next.save(&self.dir)?;
        self.categories = next;
        Ok(())
    }

    pub fn move_template(&mut self, name: &str, category: &str) -> Result<()> {
        ensure!(
            self.templates.contains_key(name),
            "Unknown template: {name}"
        );
        ensure!(
            self.categories.names().any(|c| c == category),
            "Unknown category: {category}"
        );
        if self.category(name) == category {
            return Ok(());
        }
        let (_lock, mut next) = self.categories.begin_update(&self.dir)?;
        if category == self.default_category(name) {
            next.assignments.remove(name);
        } else {
            next.assignments
                .insert(name.to_owned(), category.to_owned());
        }
        next.save(&self.dir)?;
        self.categories = next;
        Ok(())
    }

    // Rename and delete both unlink a personal file. Keep its placement if the unlink fails.
    pub(super) fn unlink_personal(
        &mut self,
        name: &str,
        path: &Path,
        renamed: Option<&str>,
    ) -> Result<()> {
        let (_lock, mut next) = self.categories.begin_update(&self.dir)?;
        let Some(category) = next.assignments.remove(name) else {
            fs::remove_file(path)?;
            return Ok(());
        };
        if let Some(new) = renamed {
            next.assignments.insert(new.to_owned(), category);
        }
        next.save(&self.dir)?;
        if let Err(e) = fs::remove_file(path) {
            self.categories
                .save(&self.dir)
                .context("Could not restore template placement")?;
            return Err(e.into());
        }
        self.categories = next;
        Ok(())
    }
}
