//! An earlier result of `check --format json`, to fail only when the score goes down.
//!
//! The file can come from the repository, so nothing of its text is printed except the
//! version, and that one is escaped.

use std::collections::BTreeSet;
use std::fmt::Write;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};
use serde::Deserialize;

use super::Score;
use super::json::VERSION;
use super::score::Loss;

#[derive(Debug, Deserialize)]
pub struct Baseline {
    score: Option<u8>,
    losses: Vec<Entry>,
    not_measured: Vec<Entry>,
}

#[derive(Debug, Deserialize)]
struct Entry {
    id: Loss,
}

/// Read before the rest, because another version can have another format.
#[derive(Deserialize)]
struct Header {
    repo_brief_version: Option<String>,
}

impl Baseline {
    /// Fails with a file of another version, because the points and what `check` finds change
    /// between versions, and the pull request would get the blame.
    pub fn read(path: &Path) -> Result<Self> {
        let text = fs::read_to_string(path)
            .with_context(|| format!("cannot read the baseline {}", path.display()))?;
        // Without the cause, because it can quote the file.
        let invalid = || {
            anyhow!(
                "{} is not a result of `repo-brief check --format json`",
                path.display()
            )
        };
        let header: Header = serde_json::from_str(&text).map_err(|_| invalid())?;
        if header.repo_brief_version.as_deref() != Some(VERSION) {
            let other = match header.repo_brief_version {
                Some(version) => format!("repo-brief {version:?}"),
                None => "an unknown version of repo-brief".to_owned(),
            };
            bail!(
                "the baseline {} was made by {other} and this is {VERSION:?}; \
                 create it again with this version",
                path.display()
            );
        }
        serde_json::from_str(&text).map_err(|_| invalid())
    }

    pub fn has_score(&self) -> bool {
        self.score.is_some()
    }

    pub fn is_above(&self, score: &Score) -> bool {
        self.score.is_some_and(|before| score.value() < before)
    }

    /// Such as `the score fell from 90 to 80: -25 tests, +15 linter`. `None` if the baseline
    /// has no score.
    pub fn change(&self, score: &Score) -> Option<String> {
        let before = self.score?;
        let now = score.value();
        let mut out = match now.cmp(&before) {
            std::cmp::Ordering::Less => format!("the score fell from {before} to {now}"),
            std::cmp::Ordering::Equal => format!("the score is still {now}"),
            std::cmp::Ordering::Greater => format!("the score rose from {before} to {now}"),
        };
        let old: BTreeSet<_> = self.losses.iter().map(|entry| entry.id).collect();
        let new: BTreeSet<_> = score.losses().map(|(loss, _)| loss).collect();
        let lost = new.difference(&old).map(|loss| ('-', loss));
        let gained = old.difference(&new).map(|loss| ('+', loss));
        for (index, (sign, loss)) in lost.chain(gained).enumerate() {
            let separator = if index == 0 { ": " } else { ", " };
            let _ = write!(out, "{separator}{sign}{} {}", loss.points(), loss.label());
        }
        Some(out)
    }

    /// Warnings about what the comparison does not say.
    pub fn warnings(&self, score: Option<&Score>) -> Vec<String> {
        if !self.has_score() {
            return vec![
                "the baseline has no score, so there is nothing to compare with".to_owned(),
            ];
        }
        let names: Vec<_> = score
            .map_or(&[][..], Score::unmeasured)
            .iter()
            .filter(|item| self.not_measured.iter().all(|entry| entry.id != item.loss))
            .map(|item| item.loss.label())
            .collect();
        if names.is_empty() {
            return Vec::new();
        }
        vec![format!(
            "not measured now, unlike in the baseline, so it can be worse: {}",
            names.join(", ")
        )]
    }
}
