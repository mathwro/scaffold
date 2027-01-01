mod project;
mod template;
mod tui;

use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use template::{Catalog, Environment};

#[derive(Parser)]
#[command(
    version,
    about,
    after_help = "Run without arguments to open the interactive template browser and editor."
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
    },
}

fn main() -> Result<()> {
    let args = Cli::parse();
    let mut catalog = Catalog::load()?;
    match args.command.unwrap_or(Action::Tui) {
        Action::Tui => tui::run(&mut catalog)?,
        Action::List => {
            for (name, template) in &catalog.templates {
                println!(
                    "{name:16}  {:>3} files   env: {}",
                    template.files.len(),
                    template.env.label()
                );
            }
            println!("\nPersonal templates: {}", catalog.dir.display());
        }
        Action::New {
            path,
            template,
            env,
        } => {
            let selected = catalog
                .templates
                .get(&template)
                .with_context(|| format!("Unknown template '{template}'; run 'scaffold list'"))?;
            println!(
                "{}",
                project::create(&path, selected, env.unwrap_or(selected.env))?
            );
        }
    }
    Ok(())
}
