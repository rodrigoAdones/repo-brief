//! The report as JSON, for programs.
//!
//! `docs/json-format.md` describes it and says which changes need a new `SCHEMA_VERSION`.

use anyhow::Result;
use serde::Serialize;

use super::score::Loss;
use super::unmeasured::Unmeasured;
use super::{Finding, Kind, Level, Score};

const SCHEMA_VERSION: u8 = 1;
/// The version of this program.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Serialize)]
struct Report<'a> {
    schema_version: u8,
    repo_brief_version: &'static str,
    score: Option<u8>,
    losses: Vec<LossEntry>,
    not_measured: &'a [Unmeasured],
    findings: Vec<FindingEntry<'a>>,
}

#[derive(Serialize)]
struct LossEntry {
    id: Loss,
    points: u8,
}

#[derive(Serialize)]
struct FindingEntry<'a> {
    severity: Level,
    id: Kind,
    file: Option<&'a str>,
    line: Option<usize>,
    message: &'a str,
    details: &'a [String],
}

pub fn report(findings: &[Finding], score: Option<&Score>) -> Result<String> {
    let report = Report {
        schema_version: SCHEMA_VERSION,
        repo_brief_version: VERSION,
        score: score.map(Score::value),
        losses: score
            .into_iter()
            .flat_map(Score::losses)
            .map(|(id, points)| LossEntry { id, points })
            .collect(),
        not_measured: score.map_or(&[], Score::unmeasured),
        findings: findings.iter().map(entry).collect(),
    };
    Ok(serde_json::to_string_pretty(&report)? + "\n")
}

fn entry(finding: &Finding) -> FindingEntry<'_> {
    let (file, line) = match &finding.place {
        Some((file, line)) => (Some(file.as_str()), *line),
        None => (None, None),
    };
    FindingEntry {
        severity: finding.level,
        id: finding.kind,
        file,
        line,
        message: &finding.message,
        details: &finding.details,
    }
}
