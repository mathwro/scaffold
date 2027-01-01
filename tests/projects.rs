use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn scaffold(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_scaffold"))
        .current_dir(dir)
        .env("SCAFFOLD_HOME", dir.join("config"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn docker_is_opt_in_and_uses_the_generated_project_name() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let output = scaffold(dir, &["new", "My Console", "-t", "csharp", "--docker"]);
    assert!(output.status.success(), "{output:?}");
    let project = dir.join("My Console");
    let dockerfile = fs::read_to_string(project.join("Dockerfile")).unwrap();
    assert!(project.join("my-console.csproj").is_file());
    assert!(dockerfile.contains("my-console.csproj"));
    assert!(dockerfile.contains("my-console.dll"));
    assert!(project.join(".dockerignore").is_file());

    let output = scaffold(dir, &["new", "My Module", "-t", "powershell-module"]);
    assert!(output.status.success(), "{output:?}");
    let module = dir.join("My Module");
    assert!(!module.join("Dockerfile").exists());
    assert!(!module.join(".dockerignore").exists());
    assert!(module.join("my-module.psm1").is_file());
    assert!(
        fs::read_to_string(module.join("my-module.psd1"))
            .unwrap()
            .contains("my-module.psm1")
    );
}

#[test]
fn unsupported_docker_and_rendered_path_conflicts_do_not_create_partial_projects() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir_all(dir.join("config/templates")).unwrap();
    fs::write(
        dir.join("config/templates/custom.toml"),
        r#"dockerfile = "FROM scratch"
[files]
"Dockerfile" = "FROM busybox"
"{{slug}}.txt" = "generated"
"duplicate.txt" = "existing"
"#,
    )
    .unwrap();
    for args in [
        &["new", "base", "--docker"][..],
        &["new", "conflict", "-t", "custom", "--docker"],
        &["new", "duplicate", "-t", "custom"],
    ] {
        let output = scaffold(dir, args);
        assert!(!output.status.success(), "{output:?}");
        assert!(!dir.join(args[1]).exists());
    }
    let output = scaffold(dir, &["new", "plain", "-t", "custom"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        fs::read_to_string(dir.join("plain/Dockerfile")).unwrap(),
        "FROM busybox"
    );
}

#[test]
fn imports_a_reusable_snapshot_without_local_files_or_build_artifacts() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source = dir.join("My App");
    fs::create_dir_all(source.join("src")).unwrap();
    fs::write(source.join("src/main.py"), "print('héllo')\r\n").unwrap();
    fs::write(source.join("src/__init__.py"), "").unwrap();
    fs::write(source.join(".env.example"), "PORT=8080\n").unwrap();
    fs::write(source.join(".gitignore"), "*.log\nprivate/\n").unwrap();
    fs::write(source.join("src/.gitignore"), "internal.py\n").unwrap();
    fs::write(source.join("README.md"), "# {{name}}\n").unwrap();
    for path in [
        ".git/config",
        ".venv/script.py",
        "src/node_modules/dep/index.js",
        "target/debug/out",
        "src/internal.py",
        "local.log",
        "private/settings",
        ".env",
        "src/.env.local",
        "src/signing.key",
    ] {
        let path = source.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "excluded").unwrap();
    }
    fs::write(source.join("image.bin"), [0, 1, 2]).unwrap();
    fs::write(source.join("invalid.bin"), [255, 254]).unwrap();
    fs::write(source.join("large.txt"), vec![b'x'; 1024 * 1024 + 1]).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir, source.join("loop")).unwrap();

    let args = ["import", "My App", "--name", "starter"];
    let result = scaffold(dir, &args);
    assert!(result.status.success(), "{result:?}");
    assert_eq!(
        fs::read_to_string(source.join("README.md")).unwrap(),
        "# {{name}}\n"
    );
    fs::write(source.join("src/main.py"), "changed").unwrap();
    assert!(!scaffold(dir, &args).status.success());
    let result = scaffold(dir, &["new", "Second", "-t", "starter", "--no-git"]);
    assert!(result.status.success(), "{result:?}");
    let out = dir.join("Second");
    assert_eq!(
        fs::read_to_string(out.join("src/main.py")).unwrap(),
        "print('héllo')\r\n"
    );
    assert_eq!(
        fs::read_to_string(out.join("README.md")).unwrap(),
        "# Second\n"
    );
    assert_eq!(
        fs::read_to_string(out.join(".env.example")).unwrap(),
        "PORT=8080\n"
    );
    assert!(out.join("src/__init__.py").is_file());
    assert!(out.join(".gitignore").is_file());
    assert!(out.join("src/.gitignore").is_file());
    assert_eq!(fs::read_dir(&out).unwrap().count(), 4);
    assert_eq!(fs::read_dir(out.join("src")).unwrap().count(), 3);
}

#[test]
fn imports_folder_only_projects_without_placeholders_or_excluded_directories() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    for path in ["modules", "assets/images", "target", "local"] {
        fs::create_dir_all(dir.join("source").join(path)).unwrap();
    }
    fs::write(dir.join("source/local/.env"), "excluded").unwrap();
    let imported = scaffold(dir, &["import", "source", "--name", "folders"]);
    assert!(imported.status.success(), "{imported:?}");
    let created = scaffold(dir, &["new", "out", "-t", "folders", "--no-git"]);
    assert!(created.status.success(), "{created:?}");
    for path in ["modules", "assets/images"] {
        assert!(
            fs::read_dir(dir.join("out").join(path))
                .unwrap()
                .next()
                .is_none()
        );
    }
    assert!(!dir.join("out/target").exists());
    assert!(!dir.join("out/local").exists());
}

#[test]
fn import_rejects_empty_sources_and_builtin_names_without_saving() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir(dir.join("empty")).unwrap();
    fs::write(dir.join("empty/.env"), "excluded").unwrap();
    fs::write(dir.join("script.lua"), "return 1").unwrap();
    for (path, name) in [
        ("empty", "no-files"),
        ("script.lua", "not-dir"),
        (".", "lua"),
        (".", "../bad"),
    ] {
        assert!(
            !scaffold(dir, &["import", path, "--name", name])
                .status
                .success()
        );
    }
    assert!(!dir.join("config").exists());
}

#[test]
fn creates_rust_package_without_clobbering_existing_work() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let args = ["new", "My Tool", "-t", "rust"];
    fs::create_dir_all(dir.join("My Tool/.git")).unwrap();
    let output = scaffold(dir, &args);
    assert!(output.status.success(), "{output:?}");
    let read = |file: &str| fs::read_to_string(dir.join("My Tool").join(file)).unwrap();
    assert!(read("Cargo.toml").contains("name = \"my-tool\""));
    assert!(read("README.md").starts_with("# My Tool\n"));
    assert!(read("src/main.rs").contains("fn main()"));

    fs::write(dir.join("My Tool/src/main.rs"), "my code").unwrap();
    fs::remove_file(dir.join("My Tool/Cargo.toml")).unwrap();
    assert!(!scaffold(dir, &args).status.success());
    assert_eq!(read("src/main.rs"), "my code");
    assert!(!dir.join("My Tool/Cargo.toml").exists());
}

#[test]
fn personal_override_supports_empty_files_and_disabling_the_default_env() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir_all(dir.join("config/templates")).unwrap();
    fs::write(
        dir.join("config/templates/python.toml"),
        r#"env = "uv"
[files]
"src/__init__.py" = ""
"about.txt" = "{{name}}: {{slug}}"
"#,
    )
    .unwrap();
    let output = scaffold(dir, &["new", "Example", "-t", "python", "--env", "none"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        fs::read_to_string(dir.join("Example/about.txt")).unwrap(),
        "Example: example"
    );
    assert_eq!(
        fs::metadata(dir.join("Example/src/__init__.py"))
            .unwrap()
            .len(),
        0
    );
    assert!(!dir.join("Example/main.py").exists());
    assert!(!dir.join("Example/.venv").exists());
}

#[test]
fn git_is_opt_in_and_never_nested() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    for args in [vec!["new", "default"], vec!["new", "skip", "--no-git"]] {
        let output = scaffold(dir, &args);
        assert!(output.status.success(), "{output:?}");
        assert!(!dir.join(args[1]).join(".git").exists());
    }
    let output = scaffold(dir, &["new", "my repo", "--git"]);
    assert!(output.status.success(), "{output:?}");
    assert!(dir.join("my repo/.git/HEAD").is_file());

    let output = scaffold(dir, &["new", "my repo/src/app", "--git"]);
    assert!(output.status.success(), "{output:?}");
    assert!(dir.join("my repo/src/app/README.md").is_file());
    assert!(!dir.join("my repo/src/app/.git").exists());
}

#[test]
fn git_does_not_replace_a_worktree_marker() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir(dir.join("linked")).unwrap();
    let marker = dir.join("linked/.git");
    fs::write(&marker, "gitdir: ../repo/.git/worktrees/linked\n").unwrap();
    let output = scaffold(dir, &["new", "linked", "--git"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        fs::read_to_string(marker).unwrap(),
        "gitdir: ../repo/.git/worktrees/linked\n"
    );
}

#[test]
fn rejects_unsafe_or_conflicting_paths_before_creating_the_destination() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir_all(dir.join("config/templates")).unwrap();
    for path in [
        "../escape",
        "/absolute",
        "C:/absolute",
        r"..\escape",
        ".git/config",
        ".venv/file",
        "SRC",
        "src/lib.rs/child",
    ] {
        fs::write(
            dir.join("config/templates/bad.toml"),
            format!("[files]\n'src/lib.rs' = ''\n'{path}' = 'bad'\n"),
        )
        .unwrap();
        let output = scaffold(dir, &["new", "out", "-t", "bad"]);
        assert!(!output.status.success(), "accepted {path}");
        assert!(!dir.join("out").exists());
        assert!(!dir.join("escape").exists());
    }
}
