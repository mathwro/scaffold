mod project;
mod template;
mod tui;

use std::{
    io::{self, IsTerminal, Write},
    path::PathBuf,
};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use template::{Catalog, Environment};

#[derive(Parser)]
#[command(
    version,
    about,
    after_help = "Run without arguments to open the interactive template browser and editor.",
    after_long_help = concat!(
        "Run without arguments to open the interactive template browser and editor.\n\n",
        include_str!("../LICENSE")
    )
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Action>,
}

#[derive(Subcommand)]
enum Action {
    /// Browse, create or edit templates interactively
    Tui,
    /// List available templates and the personal template directory
    List,
    /// Save a project's text files and empty folders as a new personal template
    Import {
        /// Existing project directory (use . for the current directory)
        path: PathBuf,
        /// New template name, not an existing template or built-in
        #[arg(short, long)]
        name: String,
    },
    /// Create a project in a new or empty directory
    New {
        /// Project directory (its final component supplies the project name)
        path: PathBuf,
        /// Template from 'scaffold list'
        #[arg(short, long, default_value = "basic")]
        template: String,
        /// Override the template's Python .venv setting
        #[arg(long, value_enum)]
        env: Option<Environment>,
        /// Add a language-specific Dockerfile and .dockerignore when supported
        #[arg(long)]
        docker: bool,
        /// Initialize Git without asking, unless already in a repository
        #[arg(long, conflicts_with = "no_git")]
        git: bool,
        /// Skip Git initialization without asking
        #[arg(long)]
        no_git: bool,
    },
}

fn ask_git(path: &std::path::Path) -> Result<bool> {
    if !io::stdin().is_terminal() || !io::stderr().is_terminal() {
        return Ok(false);
    }
    eprint!("Initialize a Git repository in {}? [y/N] ", path.display());
    io::stderr().flush()?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    Ok(matches!(
        answer.trim().to_ascii_lowercase().as_str(),
        "y" | "yes"
    ))
}

fn main() -> Result<()> {
    let args = Cli::parse();
    let mut catalog = Catalog::load()?;
    match args.command.unwrap_or(Action::Tui) {
        Action::Tui => tui::run(&mut catalog)?,
        Action::List => {
            let mut section = "";
            for (category, name) in catalog.grouped() {
                if section != category {
                    println!("{category}");
                    section = category;
                }
                let template = &catalog.templates[name];
                print!("  {name:20}  {:>3} entries", template.files.len());
                if template.dockerfile().is_some() {
                    print!("   --docker");
                }
                if template.is_python() {
                    print!("   env: {}", template.env.label());
                }
                println!();
            }
            println!("\nPersonal templates: {}", catalog.dir.display());
        }
        Action::Import { path, name } => {
            catalog.validate_new_name(&name)?;
            let draft = catalog.import(&path)?;
            catalog.save(&name, &draft)?;
            println!(
                "Saved {name} ({} entries) in {}",
                draft.files.len(),
                catalog.dir.display()
            );
        }
        Action::New {
            path,
            template,
            env,
            docker,
            git,
            no_git,
        } => {
            let selected = catalog
                .templates
                .get(&template)
                .with_context(|| format!("Unknown template '{template}'; run 'scaffold list'"))?;
            println!(
                "{}",
                project::create(&path, selected, env.unwrap_or(selected.env), docker, || {
                    if git || no_git {
                        Ok(git)
                    } else {
                        ask_git(&path)
                    }
                })?
            );
        }
    }
    Ok(())
}
