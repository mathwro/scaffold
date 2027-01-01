use std::{
    fs::{self, File},
    io::{ErrorKind, Write},
    path::Path,
    process::Command,
};

use anyhow::{Context, Result, ensure};

use crate::template::{Environment, Template};

pub fn create(
    destination: &Path,
    template: &Template,
    env: Environment,
    docker: bool,
    want_git: impl FnOnce() -> Result<bool>,
) -> Result<String> {
    ensure!(!destination.as_os_str().is_empty(), "Enter a project path");
    ensure!(
        !template.files.is_empty() || env != Environment::None,
        "Nothing to create"
    );
    let root = std::path::absolute(destination)?;
    let name = root
        .file_name()
        .and_then(|n| n.to_str())
        .context("Use a named project directory")?;
    let slug = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .to_ascii_lowercase();
    ensure!(
        !slug.is_empty()
            || !template
                .files
                .values()
                .any(|text| text.contains("{{slug}}")),
        "Project name needs an ASCII letter or digit for the package name"
    );

    let entries = template.entries(&slug, docker)?;
    let count = entries.len();
    fs::create_dir_all(&root).with_context(|| format!("Cannot create {}", root.display()))?;
    for entry in fs::read_dir(&root)? {
        ensure!(
            entry?.file_name() == ".git",
            "{} is not empty; choose a new or empty directory",
            root.display()
        );
    }
    if env != Environment::None {
        create_env(&root.join(".venv"), env)?;
    }
    for (path, body) in entries {
        let target = root.join(path.as_ref());
        if path.ends_with('/') {
            fs::create_dir_all(&target)
                .with_context(|| format!("Cannot create {}", target.display()))?;
            continue;
        }
        fs::create_dir_all(target.parent().unwrap())?;
        let mut file = File::create_new(&target)
            .with_context(|| format!("Cannot create {}", target.display()))?;
        let rendered;
        let content = if body.contains("{{") {
            rendered = body.replace("{{slug}}", &slug).replace("{{name}}", name);
            &rendered
        } else {
            body
        };
        file.write_all(content.as_bytes())
            .with_context(|| format!("Cannot write {}", target.display()))?;
    }
    let mut message = format!("Created {} ({count} entries)", root.display());
    if env != Environment::None {
        message.push_str(&format!(" with .venv via {}", env.label()));
    }
    if !in_repository(&root)? && want_git()? {
        let output = Command::new("git")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_COMMON_DIR")
            .args(["init", "--quiet"])
            .arg(&root)
            .output()
            .with_context(|| format!("{message}, but could not start Git"))?;
        ensure!(
            output.status.success(),
            "{message}, but git init failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
        message.push_str("; initialized Git");
    }
    Ok(message)
}

fn in_repository(root: &Path) -> Result<bool> {
    // Linked worktrees and submodules have a .git file rather than a directory.
    for dir in root.canonicalize()?.ancestors() {
        if dir.join(".git").try_exists()? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn create_env(path: &Path, env: Environment) -> Result<()> {
    // Reserve the directory first: neither backend should touch an existing environment.
    fs::create_dir(path).with_context(|| format!("Cannot create {}", path.display()))?;
    let result = match env {
        Environment::Uv => Command::new("uv")
            .args(["venv", "--no-project", "--no-config"])
            .arg(path)
            .output(),
        Environment::Venv => {
            let run = |program: &str| {
                Command::new(program)
                    .args(["-I", "-m", "venv"])
                    .arg(path)
                    .output()
            };
            if cfg!(windows) {
                run("python")
            } else {
                match run("python3") {
                    Err(e) if e.kind() == ErrorKind::NotFound => run("python"),
                    result => result,
                }
            }
        }
        Environment::None => unreachable!(),
    };
    let output = result
        .inspect_err(|_| {
            let _ = fs::remove_dir(path);
        })
        .with_context(|| {
            format!(
                "Cannot start {}; install {} or use --env none",
                env.label(),
                if env == Environment::Uv {
                    "uv"
                } else {
                    "Python 3"
                }
            )
        })?;
    ensure!(
        output.status.success(),
        "{} failed ({}); check {} for partial files: {}{}",
        env.label(),
        output.status,
        path.display(),
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    Ok(())
}
