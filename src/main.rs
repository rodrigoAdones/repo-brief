//! Scan a repository and describe it for coding agents.
//!
//! The pipeline is `scan` (files to facts), `render` (facts to Markdown) and
//! `output` (Markdown to disk without losing hand-written text). `check` compares
//! the same facts with what the repository already has, and writes nothing.

mod check;
mod hidden;
mod output;
mod render;
mod scan;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand, ValueEnum};

use output::Change;

/// Scan a repository and write its AGENTS.md. Works offline and uses no AI.
#[derive(Parser)]
#[command(version, about, args_conflicts_with_subcommands = true)]
struct Cli {
    #[command(subcommand)]
    task: Option<Task>,

    #[command(flatten)]
    write: Write,
}

#[derive(Subcommand)]
enum Task {
    /// Check that AGENTS.md matches the repository, without writing anything
    ///
    /// Also gives a readiness score from 0 to 100. Exits with 1 when it finds errors or the
    /// score is below --min-score or --baseline, and with 2 when it cannot run. Suggestions alone do not
    /// change the exit code.
    Check {
        /// Root of the repository to check
        #[arg(default_value = ".")]
        path: PathBuf,

        /// Fail when the readiness score is lower than this
        #[arg(long, value_name = "SCORE", value_parser = clap::value_parser!(u8).range(0..=100))]
        min_score: Option<u8>,

        /// Fail when the readiness score is lower than in this earlier result of --format json
        #[arg(long, value_name = "FILE")]
        baseline: Option<PathBuf>,

        /// How to print the result
        #[arg(long, value_enum, default_value_t = Format::Text)]
        format: Format,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Format {
    /// For people
    Text,
    /// For GitHub Actions, which shows each finding on its line of the pull request
    Github,
    /// For programs, as one JSON object
    Json,
}

impl Format {
    /// Prints a line to the error output. On GitHub it is a command too, because the text can
    /// come from the repository and the runner looks for commands in all the output.
    fn log(self, level: &str, message: &str) {
        match self {
            Format::Text | Format::Json => eprintln!("{level}: {message}"),
            Format::Github => eprintln!("{}", check::github::command(level, None, message)),
        }
    }
}

#[derive(Args)]
struct Write {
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
    let cli = Cli::parse();
    // The code for "cannot run" differs in `check`, where 1 means that it found errors.
    let (result, failure, format) = match &cli.task {
        Some(Task::Check {
            path,
            min_score,
            baseline,
            format,
        }) => (
            check(path, *min_score, baseline.as_deref(), *format),
            ExitCode::from(2),
            *format,
        ),
        None => (
            write(&cli.write).map(|()| ExitCode::SUCCESS),
            ExitCode::FAILURE,
            Format::Text,
        ),
    };
    result.unwrap_or_else(|error| {
        format.log("error", &format!("{error:#}"));
        failure
    })
}

fn open(path: &Path) -> Result<PathBuf> {
    let root = path
        .canonicalize()
        .with_context(|| format!("cannot open {}", path.display()))?;
    if !root.is_dir() {
        bail!("{} is not a directory", path.display());
    }
    Ok(root)
}

fn check(
    path: &Path,
    minimum: Option<u8>,
    baseline: Option<&Path>,
    format: Format,
) -> Result<ExitCode> {
    let baseline = baseline.map(check::Baseline::read).transpose()?;
    let limits = check::Limits { minimum, baseline };
    let root = open(path)?;
    let (repo, brief) = scan::scan(&root)?;
    for warning in &brief.warnings {
        format.log("warning", warning);
    }
    let findings = check::run(&repo, &brief)?;
    let score = check::Score::new(&repo, &brief, &findings);
    if let Some(baseline) = &limits.baseline {
        for warning in baseline.warnings(score.as_ref()) {
            format.log("warning", &warning);
        }
    }
    let report = match format {
        Format::Text => check::report(&findings, score.as_ref(), &limits),
        Format::Github => check::github::report(&root, &findings, score.as_ref(), &limits),
        Format::Json => check::json::report(&findings, score.as_ref())?,
    };
    print!("{report}");
    let too_low = match &score {
        Some(score) => !limits.failures(score).is_empty(),
        None if limits.need_score() => {
            bail!("there is no score to compare, because no project was recognized")
        }
        None => false,
    };
    Ok(if too_low || check::has_errors(&findings) {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

fn write(cli: &Write) -> Result<()> {
    let root = open(&cli.path)?;
    let (_, brief) = scan::scan(&root)?;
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
