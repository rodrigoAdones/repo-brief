//! Scan a repository and describe it for coding agents.
//!
//! The pipeline is `scan` (files to facts), `render` (facts to Markdown) and
//! `output` (Markdown to disk without losing hand-written text).

mod output;
mod render;
mod scan;

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::Parser;

use output::Change;

/// Scan a repository and write its AGENTS.md. Works offline and uses no AI.
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// Root of the repository to scan
    #[arg(default_value = ".")]
    path: PathBuf,

    /// Also make CLAUDE.md import AGENTS.md
    #[arg(long)]
    claude: bool,

    /// Add the generated block to an AGENTS.md that repo-brief did not create
    #[arg(long)]
    append: bool,

    /// Print the resulting files instead of writing them
    #[arg(long)]
    dry_run: bool,
}

fn main() -> ExitCode {
    match run(&Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: &Cli) -> Result<()> {
    let root = cli
        .path
        .canonicalize()
        .with_context(|| format!("cannot open {}", cli.path.display()))?;
    if !root.is_dir() {
        bail!("{} is not a directory", cli.path.display());
    }

    let brief = scan::scan(&root)?;
    for warning in &brief.warnings {
        eprintln!("warning: {warning}");
    }

    // Plan every file before writing any, so an error leaves the repo untouched.
    let mut files = vec![output::plan_agents(
        &root,
        &render::block(&brief),
        cli.append,
    )?];
    if cli.claude {
        files.push(output::plan_claude(&root)?);
    } else if output::claude_hides_agents(&root) {
        eprintln!(
            "warning: CLAUDE.md does not import AGENTS.md, so Claude Code will not read AGENTS.md \
             by default; run again with --claude to add the import"
        );
    }

    for file in &files {
        if cli.dry_run {
            eprintln!("--- {} ({})", file.name, file.change.label());
            print!("{}", file.content);
            continue;
        }
        if file.change != Change::Unchanged {
            let path = root.join(file.name);
            std::fs::write(&path, &file.content)
                .with_context(|| format!("cannot write {}", path.display()))?;
        }
        eprintln!("{}: {}", file.name, file.change.label());
    }

    let missing = brief.missing();
    if !missing.is_empty() {
        eprintln!("not detected: {}", missing.join(", "));
    }
    Ok(())
}
