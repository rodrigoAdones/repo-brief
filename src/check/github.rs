//! The report as workflow commands of GitHub Actions, which it shows as annotations.
//!
//! The runner also obeys commands inside the output of a program, so everything that can hold
//! text from the repository goes through `command`.

use std::fmt::Write;
use std::path::Path;

use super::{Finding, Level, Score, summary};

/// Annotations of each kind that GitHub keeps for one step. The rest are only in its log.
const MAX_ANNOTATIONS: usize = 10;

pub fn report(
    root: &Path,
    findings: &[Finding],
    score: Option<&Score>,
    minimum: Option<u8>,
) -> String {
    let prefix = prefix(root);
    let mut out = String::new();
    for level in [Level::Error, Level::Suggestion] {
        let name = match level {
            Level::Error => "error",
            Level::Suggestion => "notice",
        };
        for (index, finding) in findings.iter().filter(|f| f.level == level).enumerate() {
            let place = finding
                .place
                .as_ref()
                .map(|(file, line)| (format!("{prefix}{file}"), *line));
            let mut message = finding.message.clone();
            // The log shows only the message, so without an annotation the place would be lost.
            if index >= MAX_ANNOTATIONS
                && let Some((file, line)) = &place
            {
                let line = line.map(|line| format!(":{line}")).unwrap_or_default();
                message = format!("{file}{line}: {message}");
            }
            for detail in &finding.details {
                let _ = write!(message, "\n{detail}");
            }
            let place = place.as_ref().map(|(file, line)| (file.as_str(), *line));
            let _ = writeln!(out, "{}", command(name, place, &message));
        }
    }
    let (summary, too_low) = summary(findings, score, minimum);
    out.push_str(&summary);
    if let Some(too_low) = too_low {
        let _ = writeln!(out, "{}", command("error", None, &too_low));
    }
    out
}

/// One line, whatever the text has inside.
pub fn command(name: &str, place: Option<(&str, Option<usize>)>, message: &str) -> String {
    let mut out = format!("::{name}");
    if let Some((file, line)) = place {
        let _ = write!(out, " file={}", escape_property(file));
        if let Some(line) = line {
            let _ = write!(out, ",line={line}");
        }
    }
    let _ = write!(out, "::{}", escape(message));
    out
}

/// `%` goes first, so the escapes themselves are not escaped.
fn escape(text: &str) -> String {
    text.replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

fn escape_property(text: &str) -> String {
    escape(text).replace(':', "%3A").replace(',', "%2C")
}

/// GitHub needs paths from the root of the Git repository, and `check` can run on a directory
/// inside it.
fn prefix(root: &Path) -> String {
    let inside = root
        .ancestors()
        .find(|dir| dir.join(".git").exists())
        .and_then(|top| root.strip_prefix(top).ok());
    inside
        .into_iter()
        .flat_map(Path::components)
        .map(|part| format!("{}/", part.as_os_str().to_string_lossy()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_cannot_leave_its_command() {
        assert_eq!(
            command(
                "error",
                Some(("a,line=9::b%0A.md", Some(3))),
                "100%\r\n::stop-commands::x\n##[add-mask]y %0A"
            ),
            "::error file=a%2Cline=9%3A%3Ab%250A.md,line=3::\
             100%25%0D%0A::stop-commands::x%0A##[add-mask]y %250A"
        );
        assert_eq!(command("notice", None, "no CI"), "::notice::no CI");
    }
}
