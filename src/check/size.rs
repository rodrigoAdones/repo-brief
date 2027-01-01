//! Whether an agent reads the whole of each `AGENTS.md`.
//!
//! Codex joins the files from the root down to the directory where it works, and stops at a
//! number of bytes. Only Codex documents a limit like this, and anyone can change theirs, so
//! going over it is a suggestion.

use std::collections::BTreeSet;
use std::fs;

use toml::Table;

use super::{Finding, Kind, Level};
use crate::output::AGENTS;
use crate::scan::{Repo, ancestors, is_sample, join};

/// Codex reads it instead of the `AGENTS.md` in the same directory.
const OVERRIDE: &str = "AGENTS.override.md";
const CONFIG: &str = ".codex/config.toml";
/// What Codex reads unless `project_doc_max_bytes` says otherwise.
const DEFAULT_LIMIT: u64 = 32 * 1024;

pub fn check(repo: &Repo) -> Vec<Finding> {
    // The root always counts, because the other checks read its file even if it is ignored.
    let mut dirs = BTreeSet::from([""]);
    dirs.extend(repo.files.iter().filter_map(|file| {
        let (dir, name) = file.rsplit_once('/')?;
        (matches!(name, AGENTS | OVERRIDE) && !dir.split('/').any(is_sample)).then_some(dir)
    }));

    let mut findings = Vec::new();
    let mut reported = BTreeSet::new();
    // A directory sorts before the ones inside it.
    for dir in dirs {
        // Below a file that is already too long, every other one would repeat the problem.
        if ancestors(dir).any(|parent| reported.contains(parent)) {
            continue;
        }
        let (file, own) = instructions(repo, dir);
        let above: u64 = ancestors(dir)
            .map(|parent| instructions(repo, parent).1)
            .sum();
        let total = own + above;
        let (limit, source) = limit(repo, dir);
        // With 0, Codex reads none of them on purpose.
        if own == 0 || limit == 0 || total <= limit {
            continue;
        }
        reported.insert(dir);
        let (size, advice) = if above == 0 {
            (format!("it has {total} bytes"), "shorten it")
        } else {
            (
                format!("it has {total} bytes together with those of its parent directories"),
                "shorten them",
            )
        };
        let message = format!(
            "{size}, and Codex stops reading at {limit} ({source}); {advice} or move details to \
             files that the text mentions"
        );
        findings.push(
            Finding::new(Level::Suggestion, Kind::InstructionsTooLong, message)
                .at(&join(dir, file), None),
        );
    }
    findings
}

/// The file that Codex reads in a directory, and its bytes. Empty files do not count.
fn instructions(repo: &Repo, dir: &str) -> (&'static str, u64) {
    let file = repo.first(dir, &[OVERRIDE]).unwrap_or(AGENTS);
    if !dir.is_empty() && !repo.has(dir, file) {
        return (file, 0);
    }
    let bytes = fs::read(repo.root.join(join(dir, file))).unwrap_or_default();
    if bytes.trim_ascii().is_empty() {
        return (file, 0);
    }
    (file, bytes.len() as u64)
}

/// The limit for an agent that works in the directory, and where it comes from. The closest
/// configuration wins.
fn limit(repo: &Repo, dir: &str) -> (u64, String) {
    std::iter::once(dir)
        .chain(ancestors(dir))
        .find_map(|dir| {
            let config: Table = repo.read(dir, CONFIG)?.parse().ok()?;
            let limit = config.get("project_doc_max_bytes")?.as_integer()?;
            Some((
                u64::try_from(limit).ok()?,
                format!("set in `{}`", join(dir, CONFIG)),
            ))
        })
        .unwrap_or_else(|| (DEFAULT_LIMIT, "its default".to_owned()))
}
