//! The files that agents read besides the `AGENTS.md` and `CLAUDE.md` of the root.

use crate::output::{AGENTS, CLAUDE};
use crate::scan::{Repo, is_sample};

pub const GEMINI: &str = "GEMINI.md";

/// Scanned files only, so it leaves out links and what .gitignore covers.
pub fn others<'a>(repo: &'a Repo) -> impl Iterator<Item = &'a str> {
    repo.files
        .iter()
        .map(String::as_str)
        .filter(|file| is_instructions(file))
}

fn is_instructions(file: &str) -> bool {
    match file {
        AGENTS | CLAUDE => return false, // The caller reads these two.
        GEMINI | ".cursorrules" | ".github/copilot-instructions.md" => return true,
        _ => {}
    }
    if file.starts_with(".cursor/rules/") {
        return file.ends_with(".mdc");
    }
    // A template describes the repository that it creates, not this one.
    file.rsplit_once('/').is_some_and(|(dir, name)| {
        matches!(name, AGENTS | CLAUDE) && !dir.split('/').any(is_sample)
    })
}

/// The directory that a file is about: its own, or the one that has its `.github`, `.cursor`
/// or `.claude`.
pub fn scope(file: &str) -> &str {
    let mut start = 0;
    for part in file.split('/') {
        if part.starts_with('.') || start + part.len() == file.len() {
            break;
        }
        start += part.len() + 1;
    }
    file[..start].trim_end_matches('/')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_files_that_agents_read() {
        for file in [
            "packages/x/AGENTS.md",
            ".claude/CLAUDE.md",
            "GEMINI.md",
            ".cursorrules",
            ".cursor/rules/a.mdc",
            ".cursor/rules/web/b.mdc",
            ".github/copilot-instructions.md",
        ] {
            assert!(is_instructions(file), "{file}");
        }
        for file in [
            "AGENTS.md",
            "README.md",
            "templates/app/AGENTS.md",
            ".cursor/rules/notes.md",
            "docs/OLD-AGENTS.md",
        ] {
            assert!(!is_instructions(file), "{file}");
        }
    }

    #[test]
    fn knows_the_directory_that_a_file_is_about() {
        for (file, dir) in [
            ("CLAUDE.md", ""),
            (".cursorrules", ""),
            (".cursor/rules/a.mdc", ""),
            ("packages/x/AGENTS.md", "packages/x"),
            ("packages/x/.claude/CLAUDE.md", "packages/x"),
        ] {
            assert_eq!(scope(file), dir, "{file}");
        }
    }
}
