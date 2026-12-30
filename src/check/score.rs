//! How ready the repository is for an agent, from 0 to 100.
//!
//! It starts at 100 and loses points only for what the report already explains, so the
//! way to raise it is always on screen. Each point is lost once, however many findings
//! share it: ten broken links cost the same as one.

use std::collections::BTreeSet;
use std::fmt;

use super::Finding;
use crate::scan::Brief;

/// Something that costs points, in the order in which the report lists it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Loss {
    Tests,
    Agents,
    Linter,
    Ci,
    Instructions,
    Lockfile,
    Version,
    EnvExample,
}

impl Loss {
    /// All of them add up to 100. The checks that let an agent verify its own work take 55,
    /// the instructions 30, and an environment that others can reproduce 15.
    fn points(self) -> u8 {
        match self {
            Loss::Tests => 25,
            Loss::Agents => 20,
            Loss::Linter | Loss::Ci => 15,
            Loss::Instructions => 10,
            Loss::Lockfile | Loss::Version | Loss::EnvExample => 5,
        }
    }

    fn label(self) -> &'static str {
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
pub struct Score(BTreeSet<Loss>);

impl Score {
    /// `None` without a known project: most of the checks did not run, so a number would
    /// only look good.
    pub fn new(brief: &Brief, findings: &[Finding]) -> Option<Self> {
        if brief.projects.is_empty() {
            return None;
        }
        Some(Self(findings.iter().filter_map(|f| f.loss).collect()))
    }

    pub fn value(&self) -> u8 {
        100 - self.0.iter().map(|loss| loss.points()).sum::<u8>()
    }
}

/// Such as `60/100 (-25 tests, -15 linter)`.
impl fmt::Display for Score {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}/100", self.value())?;
        if self.0.is_empty() {
            return Ok(());
        }
        let losses: Vec<_> = self
            .0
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
        assert_eq!(Score(all.into()).value(), 0);
    }
}
