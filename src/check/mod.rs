//! Compares the repository with its AGENTS.md. Writes nothing.
//!
//! An error makes CI fail, so it needs clear evidence. Anything that can be a matter of
//! opinion, or a wrong guess, is a suggestion.

mod baseline;
mod env;
mod gaps;
pub mod github;
mod instructions;
pub mod json;
mod managers;
mod references;
mod score;
mod size;
mod testing;
mod unmeasured;

use std::fmt::Write;
use std::ops::Range;

use anyhow::Result;
use serde::Serialize;

use crate::hidden;
use crate::output::{self, AGENTS, CLAUDE};
use crate::render;
use crate::scan::{Brief, Repo};
pub use baseline::Baseline;
use managers::Manager;
use references::Scripts;
use score::Loss;
pub use score::Score;

/// What the score must reach. Without any, it never fails.
#[derive(Debug, Default)]
pub struct Limits {
    pub minimum: Option<u8>,
    pub baseline: Option<Baseline>,
}

impl Limits {
    /// Whether a repository without a score fails. If the baseline has none either, nothing
    /// got worse.
    pub fn need_score(&self) -> bool {
        self.minimum.is_some() || self.baseline.as_ref().is_some_and(Baseline::has_score)
    }

    /// Why the score is too low, one reason per limit.
    pub fn failures(&self, score: &Score) -> Vec<String> {
        let minimum = self
            .minimum
            .filter(|minimum| score.value() < *minimum)
            .map(|minimum| format!("the score is below the minimum of {minimum}"));
        let fall = self
            .baseline
            .as_ref()
            .filter(|baseline| baseline.is_above(score))
            .and_then(|baseline| baseline.change(score));
        minimum.into_iter().chain(fall).collect()
    }
}

/// Changed lines shown for an outdated block.
const MAX_CHANGES: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Level {
    Error,
    Suggestion,
}

/// What a finding is about, whatever its message says. The names are the `id` in the JSON
/// report, so renaming one breaks the programs that read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    MissingAgentsMd,
    MissingBlock,
    OutdatedBlock,
    AgentsMdNotImported,
    InvisibleCharacters,
    InstructionsTooLong,
    MissingPath,
    MissingScript,
    ScriptInOtherDirectory,
    OtherPackageManager,
    MissingTests,
    MissingTestCommand,
    MissingLinter,
    MissingLintCommand,
    MissingCi,
    UncheckedPullRequests,
    MissingLockfile,
    MissingLanguageVersion,
    MissingEnvExample,
    UndocumentedVariables,
}

#[derive(Debug)]
pub struct Finding {
    level: Level,
    kind: Kind,
    /// File and line, or only the file.
    place: Option<(String, Option<usize>)>,
    message: String,
    details: Vec<String>,
    /// What it takes from the score, if anything.
    loss: Option<Loss>,
}

impl Finding {
    fn new(level: Level, kind: Kind, message: impl Into<String>) -> Self {
        Self {
            level,
            kind,
            place: None,
            message: message.into(),
            details: Vec::new(),
            loss: None,
        }
    }

    fn at(mut self, file: &str, line: Option<usize>) -> Self {
        self.place = Some((printable(file), line));
        self
    }

    fn costs(mut self, loss: Loss) -> Self {
        self.loss = Some(loss);
        self
    }
}

pub fn run(repo: &Repo, brief: &Brief) -> Result<Vec<Finding>> {
    let scripts = Scripts::read(repo);
    let manager = Manager::read(repo);
    let mentions = |file: &str, text: &str| {
        let mut findings = references::check(repo, &scripts, file, text);
        if let Some(manager) = &manager {
            findings.extend(manager.check(&scripts, file, text));
        }
        findings
    };
    let mut findings = Vec::new();
    match output::read_agents(repo.root)? {
        None => findings.push(
            Finding::new(
                Level::Error,
                Kind::MissingAgentsMd,
                "the file does not exist; run `repo-brief` to create it",
            )
            .at(AGENTS, None)
            .costs(Loss::Agents),
        ),
        Some(agents) => {
            findings.extend(invisible(AGENTS, &agents.text));
            let hand_written = match agents.block {
                Some(block) => {
                    findings.extend(outdated(&agents.text[block.clone()], &render::block(brief)));
                    without(&agents.text, block)
                }
                None => {
                    findings.push(
                        Finding::new(
                            Level::Suggestion,
                            Kind::MissingBlock,
                            "there is no generated block; run `repo-brief --append` to add it",
                        )
                        .at(AGENTS, None),
                    );
                    agents.text
                }
            };
            findings.extend(mentions(AGENTS, &hand_written));
        }
    }
    if let Some(text) = output::read_claude(repo.root)? {
        findings.extend(invisible(CLAUDE, &text));
        findings.extend(mentions(CLAUDE, &text));
    }
    for file in instructions::others(repo) {
        if let Some(text) = repo.read("", file) {
            findings.extend(invisible(file, &text));
            findings.extend(mentions(file, &text));
        }
    }
    findings.extend(size::check(repo));
    if output::claude_hides_agents(repo.root) {
        findings.push(
            Finding::new(
                Level::Suggestion,
                Kind::AgentsMdNotImported,
                "it does not import AGENTS.md, so Claude Code does not read AGENTS.md by default; \
                 run `repo-brief --claude` to add the import",
            )
            .at(CLAUDE, None),
        );
    }
    findings.extend(gaps::check(repo, brief));
    findings.extend(env::undocumented(repo, brief));
    findings.sort_by_key(|finding| finding.level);
    Ok(findings)
}

pub fn has_errors(findings: &[Finding]) -> bool {
    findings.iter().any(|finding| finding.level == Level::Error)
}

/// `minimum` only adds a note; the caller decides the exit code.
pub fn report(findings: &[Finding], score: Option<&Score>, limits: &Limits) -> String {
    let mut out = String::new();
    for finding in findings {
        match &finding.place {
            Some((file, Some(line))) => {
                let _ = write!(out, "{file}:{line}: ");
            }
            Some((file, None)) => {
                let _ = write!(out, "{file}: ");
            }
            None => {}
        }
        let level = match finding.level {
            Level::Error => "error",
            Level::Suggestion => "suggestion",
        };
        let _ = writeln!(out, "{level}: {}", finding.message);
        for detail in &finding.details {
            let _ = writeln!(out, "    {detail}");
        }
    }
    let (summary, failures) = summary(findings, score, limits);
    out.push_str(&summary);
    for failure in failures {
        let _ = writeln!(out, "{failure}");
    }
    out
}

/// The last lines of the report, and why the score fails.
fn summary(findings: &[Finding], score: Option<&Score>, limits: &Limits) -> (String, Vec<String>) {
    let count = |level, name: &str| {
        let count = findings.iter().filter(|f| f.level == level).count();
        format!("{count} {name}{}", if count == 1 { "" } else { "s" })
    };
    let mut out = format!(
        "{}, {}\n",
        count(Level::Error, "error"),
        count(Level::Suggestion, "suggestion")
    );
    let Some(score) = score else {
        return (out, Vec::new());
    };
    let _ = writeln!(out, "score: {score}");
    if let Some(unmeasured) = score.unmeasured_names() {
        let _ = writeln!(out, "not measured: {unmeasured}");
    }
    if let Some(baseline) = &limits.baseline
        && !baseline.is_above(score)
        && let Some(change) = baseline.change(score)
    {
        let _ = writeln!(out, "{change}");
    }
    (out, limits.failures(score))
}

/// Looks at the whole file, because a model also reads the comments and the generated block.
fn invisible(file: &str, text: &str) -> Vec<Finding> {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let mut findings = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let found = hidden::find(line);
        if !found.dangerous.is_empty() {
            let message = format!(
                "invisible characters that can hide instructions: {}; remove them",
                hidden::names(&found.dangerous)
            );
            findings.push(
                Finding::new(Level::Error, Kind::InvisibleCharacters, message)
                    .at(file, Some(index + 1))
                    .costs(Loss::Instructions),
            );
        }
        if !found.doubtful.is_empty() {
            let message = format!(
                "invisible characters, often from copy and paste: {}",
                hidden::names(&found.doubtful)
            );
            findings.push(
                Finding::new(Level::Suggestion, Kind::InvisibleCharacters, message)
                    .at(file, Some(index + 1)),
            );
        }
    }
    findings
}

/// Text that comes from the repository, ready for a terminal.
fn printable(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() && !hidden::is_invisible(*c))
        .collect()
}

/// Compares lines, so a checkout with Windows line endings is not a difference.
fn outdated(current: &str, block: &str) -> Option<Finding> {
    let expected = format!("{}\n{block}{}", output::START, output::END);
    if current.lines().eq(expected.lines()) {
        return None;
    }
    let only_in = |text: &str, other: &str, sign: char| {
        text.lines()
            .filter(|line| !other.lines().any(|known| known == *line))
            .map(|line| format!("{sign} {}", printable(line)))
            .collect::<Vec<_>>()
    };
    let mut details = only_in(current, &expected, '-');
    details.extend(only_in(&expected, current, '+'));
    if details.len() > MAX_CHANGES {
        let more = details.len() - MAX_CHANGES;
        details.truncate(MAX_CHANGES);
        details.push(format!("and {more} more changed lines"));
    }
    let mut finding = Finding::new(
        Level::Error,
        Kind::OutdatedBlock,
        "the generated block is out of date; run `repo-brief` to update it",
    )
    .at(AGENTS, None)
    .costs(Loss::Instructions);
    finding.details = details;
    Some(finding)
}

/// Blanks a part of the text and keeps the line numbers of the rest.
fn without(text: &str, range: Range<usize>) -> String {
    let lines = text[range.clone()].matches('\n').count();
    format!(
        "{}{}{}",
        &text[..range.start],
        "\n".repeat(lines),
        &text[range.end..]
    )
}
