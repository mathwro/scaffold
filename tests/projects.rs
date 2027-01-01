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
