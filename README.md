# Scaffold

Create a project from a starter template, optionally set up a Python virtual environment, and initialize Git. The command line and interactive editor share the same templates.

## Install and run

With stable Rust and Cargo installed, run these commands from the repository root:

```sh
cargo install --path . --locked
scaffold
```

To try it without installing, run `cargo run` instead. Use the arrow keys to preview templates and **Enter** to choose one. Type a project path and press **Enter** to create the project. For Python projects, **Tab** cycles through `none`, `uv`, and `venv` before creation.

## Where templates are saved

**Run `scaffold list` to see the exact directory on your machine.** Scaffold creates it the first time you save a personal template. Each template is a separate `<name>.toml` file, shared across projects.

| Platform | Default personal template directory |
| --- | --- |
| Windows | `%APPDATA%\scaffold\templates` |
| macOS | `~/Library/Application Support/scaffold/templates` |
| Linux | `$XDG_CONFIG_HOME/scaffold/templates`, or `~/.config/scaffold/templates` if unset |

Set `SCAFFOLD_HOME` to use a different location. Scaffold appends `templates` to that path. For example, `SCAFFOLD_HOME=D:\dev\scaffold` stores `my-tool` in `D:\dev\scaffold\templates\my-tool.toml`.

### Share a template

- **Export:** Select a personal template in the browser and press **X**. Enter an existing directory (`.` for the current directory) to write `<name>.toml`, or specify a new `.toml` file path. Scaffold won't overwrite files or export into its own template directory. To export a built-in, copy it with **C** and save the copy first.
- **Import:** Press **T** and enter the path to a shared `.toml` file. Accept the suggested name or enter an unused one. Review the draft, then press **S** to save it to your personal templates. **Esc** lets you discard the draft. Use **I** instead for a project directory.

The file includes template contents, placeholders, empty folders, and the Python environment setting. Check for secrets before sharing and review unfamiliar templates before using them.

### Manage personal templates

**Rename a personal template:** Select it in the main browser, press **R**, edit the name, and press **Enter**. **Esc** cancels. The new name must be unused. Renaming a customized built-in restores the original under its old name and keeps your changes under the new name.

**Delete a personal template:** Select it in the main template browser, press **D**, then **Y** to permanently remove its TOML file. Press **N**, **Enter**, or **Esc** to cancel. Existing projects are unaffected.

Built-ins ship with the binary and cannot be deleted. Editing one saves a personal override. Deleting that override restores the built-in immediately.

## Create a project from the CLI

```sh
scaffold list
scaffold new my-tool -t rust --git
scaffold new my-script -t lua --no-git
scaffold new my-api -t python --env uv
scaffold new my-job -t python --env venv
```

Use a new or empty directory. An existing `.git` entry is allowed, but Scaffold refuses to overwrite other files. Relative paths start in your current working directory. Use `.` to scaffold into that directory.

- **Template:** `-t` or `--template` defaults to `basic`. Built-ins: `basic`, `c`, `cpp`, `go`, `java`, `lua`, `lua-module`, `node`, `python`, `ruby`, `rust`, `terraform`, `typescript`.
- **Terraform:** `scaffold new infra -t terraform` creates a provider-neutral project with local state and a `modules/` directory. Edit `terraform.auto.tfvars` to set the environment. Git ignores variable values and state files.
- **Python:** `--env uv` requires `uv`; `--env venv` uses Python 3's standard `venv` module. Both create `.venv` inside the project. `--env none` disables a template's default environment. Scaffold does not activate the environment or install project dependencies.
- **Git:** Outside an existing repository, Scaffold asks whether to run `git init` after creating the files. **Enter** defaults to no. Use `--git` or `--no-git` to skip the prompt. Non-interactive runs default to no. Even with `--git`, Scaffold skips initialization if the destination or a parent already contains `.git`.

## Turn an existing project into a template

Press **I** in the template browser, enter a project directory (`.` for the current one), and choose an unused template name. Scaffold opens an editable draft. Review the files for secrets, press **D** to remove anything you don't want, and replace project-specific text with `{{name}}` or `{{slug}}` where appropriate. Press **S** to save, or **Esc** to discard the draft. The source project stays unchanged.

To save a snapshot directly, **without the review step**, use the CLI:

```sh
scaffold import ./existing-project --name my-starter
scaffold new next-project -t my-starter
```

Imports keep relative paths and UTF-8 text, including empty files. Scaffold doesn't guess which names to replace. Existing `{{name}}` and `{{slug}}` tokens will expand when you create a project. Later changes to the source won't update the template.

- Scaffold respects `.gitignore` and `.ignore` inside the project, even without Git. It skips common dependency, cache and build directories such as `.venv`, `node_modules`, `target`, `build`, and `dist`.
- It skips common sensitive files such as `.env`, `.env.local`, `*.key`, and `*.pem`, but keeps `.env.example`. **This is not a secret scanner.** Check other configuration and source files before sharing.
- Empty directories are preserved, including nested ones. Directories containing only skipped files are not treated as empty.
- Symlinks, non-UTF-8 files, files containing NUL bytes, and files over 1 MiB are skipped. Imports over 1,000 entries (files and empty folders combined) or 8 MiB of text stop without saving. Choose a smaller directory or use `.ignore` to narrow the import.

## Create or edit a template

1. Run `scaffold`. Press **N** for a blank template, **C** to copy the selection, or **E** to edit it. Names can contain lowercase ASCII letters, digits, `-`, and `_`.
2. Press **A** to add a file or **F** to create a folder, including nested paths like `assets/images`. Folders appear with a trailing `/` and need no placeholder files. Press **Enter** to edit a file, **R** to rename an entry, or **D** to remove it. Renaming or removing a folder entry leaves separately listed files unchanged.
3. In the file editor, press **Ctrl+S** or **F2** to apply changes to the draft. **Esc** cancels the file edit.
4. For Python templates, press **V** to cycle the default environment. Press **S** to save the **whole template** to disk.

Python controls appear when a template includes Python files (such as `src/main.py`), Python configuration (such as `pyproject.toml` or `requirements.txt`), or an existing `uv` or `venv` default.

### Write a template by hand

Save this as `notes.toml` in the personal template directory, then run `scaffold new "My Notes" -t notes`:

```toml
env = "none"

[files]
"README.md" = "# {{name}}\n\nProject ID: {{slug}}\n"
"notes/first.md" = ""
"attachments/" = ""
```

In file contents, `{{name}}` becomes the directory name (`My Notes`) and `{{slug}}` becomes a lowercase, hyphen-separated identifier (`my-notes`). An empty string creates an empty file. Use `/` for nested paths on every platform. Paths cannot escape the project or write inside `.git` or `.venv`.
