//! How ready the repository is for an agent, from 0 to 100.
//!
//! It starts at 100 and loses points only for what the report already explains, so the
//! way to raise it is always on screen. Each point is lost once, however many findings
//! share it: ten broken links cost the same as one.

use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};

use super::Finding;
use super::unmeasured::{self, Unmeasured};
use crate::scan::{Brief, Repo};

/// Something that costs points, in the order in which the report lists it. The names are the
/// `id` in the JSON report, so renaming one breaks the programs that read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Loss {
    Tests,
    #[serde(rename = "agents-md")]
    Agents,
    Linter,
    Ci,
    Instructions,
    Lockfile,
    #[serde(rename = "language-version")]
    Version,
    EnvExample,
}

impl Loss {
    /// All of them add up to 100. The checks that let an agent verify its own work take 55,
    /// the instructions 30, and an environment that others can reproduce 15.
    pub fn points(self) -> u8 {
        match self {
            Loss::Tests => 25,
            Loss::Agents => 20,
            Loss::Linter | Loss::Ci => 15,
            Loss::Instructions => 10,
            Loss::Lockfile | Loss::Version | Loss::EnvExample => 5,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Loss::Tests => "tests",
            Loss::Agents => "AGENTS.md",
            Loss::Linter => "linter",
            Loss::Ci => "CI",
            Loss::Instructions => "errors in the instructions",
            Loss::Lockfile => "lockfile",
            Loss::Version => "language version",
            Loss::EnvExample => ".env.example",
        }
    }
}

#[derive(Debug)]
pub struct Score {
    lost: BTreeSet<Loss>,
    unmeasured: Vec<Unmeasured>,
}

impl Score {
    /// `None` without a known project: most of the checks did not run, so a number would
    /// only look good.
    pub fn new(repo: &Repo, brief: &Brief, findings: &[Finding]) -> Option<Self> {
        if brief.projects.is_empty() {
            return None;
        }
        let lost: BTreeSet<_> = findings.iter().filter_map(|f| f.loss).collect();
        let unmeasured = unmeasured::find(repo, brief, |loss| lost.contains(&loss));
        Some(Self { lost, unmeasured })
    }

    /// What costs nothing only because it was not looked for.
    pub fn unmeasured(&self) -> &[Unmeasured] {
        &self.unmeasured
    }

    /// Such as `tests (C++), linter (C++)`, or `None` if everything was measured.
    pub fn unmeasured_names(&self) -> Option<String> {
        let names: Vec<_> = self
            .unmeasured
            .iter()
            .map(|item| match item.languages.as_slice() {
                [] => item.loss.label().to_owned(),
                languages => format!("{} ({})", item.loss.label(), languages.join(", ")),
            })
            .collect();
        (!names.is_empty()).then(|| names.join(", "))
    }

    pub fn value(&self) -> u8 {
        100 - self.lost.iter().map(|loss| loss.points()).sum::<u8>()
    }

    /// What was lost, with its points.
    pub fn losses(&self) -> impl Iterator<Item = (Loss, u8)> {
        self.lost.iter().map(|loss| (*loss, loss.points()))
    }
}

/// Such as `60/100 (-25 tests, -15 linter)`.
impl fmt::Display for Score {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}/100", self.value())?;
        if self.lost.is_empty() {
            return Ok(());
        }
        let losses: Vec<_> = self
            .lost
            .iter()
            .map(|loss| format!("-{} {}", loss.points(), loss.label()))
            .collect();
        write!(f, " ({})", losses.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn losing_everything_gives_zero() {
        let all = [
            Loss::Tests,
            Loss::Agents,
            Loss::Linter,
            Loss::Ci,
            Loss::Instructions,
            Loss::Lockfile,
            Loss::Version,
            Loss::EnvExample,
        ];
        let score = Score {
            lost: all.into(),
            unmeasured: Vec::new(),
        };
        assert_eq!(score.value(), 0);
    }
}
