//! Finds commands of a Node.js package manager that the project does not use. They work, but
//! leave a second lockfile.

use std::collections::BTreeSet;

use serde_json::Value;

use super::references::{Fence, Scripts, code_spans, without_comments};
use super::{Finding, Kind, Level};
use crate::scan::{Repo, is_task_name, only_manager};

const MANAGERS: &[&str] = &["npm", "pnpm", "yarn", "bun"];
/// What works on the dependencies of the project. Others, such as `npm publish` or `npm view`,
/// are also right in a project that uses another manager.
const DEPENDENCIES: &[&str] = &[
    "add",
    "ci",
    "dedupe",
    "i",
    "install",
    "remove",
    "rm",
    "uninstall",
    "up",
    "update",
    "upgrade",
];
/// Options before the command that take a value, as in `pnpm --filter web test`.
const WITH_VALUE: &[&str] = &[
    "--cwd",
    "--dir",
    "--filter",
    "--prefix",
    "--workspace",
    "-C",
    "-F",
    "-w",
];
/// Words of a text that says not to use a command, besides contractions such as "don't".
const REJECTIONS: &[&str] = &[
    "avoid",
    "bad",
    "banned",
    "cannot",
    "deprecated",
    "dont",
    "forbidden",
    "incorrect",
    "instead",
    "never",
    "no",
    "not",
    "prohibited",
    "rather",
    "unlike",
    "without",
    "wrong",
];

/// The only package manager of the repository.
pub struct Manager {
    name: &'static str,
    /// Names of its packages. `npm install <name>` is what their users run.
    packages: BTreeSet<String>,
}

impl Manager {
    pub fn read(repo: &Repo) -> Option<Self> {
        let name = only_manager(repo)?;
        let packages = repo
            .files
            .iter()
            .filter(|file| file.rsplit('/').next() == Some("package.json"))
            .filter_map(|file| {
                let package: Value = serde_json::from_str(&repo.read("", file)?).ok()?;
                Some(package.get("name")?.as_str()?.to_owned())
            })
            .collect();
        Some(Self { name, packages })
    }

    /// One suggestion for each line, because a line often has several commands.
    pub fn check(&self, scripts: &Scripts, file: &str, text: &str) -> Vec<Finding> {
        let text = without_comments(text);
        let lines: Vec<_> = text.lines().collect();
        let mut findings = Vec::new();
        let mut report = |index: usize, commands: Vec<String>| {
            if let Some(message) = self.message(commands) {
                findings.push(
                    Finding::new(Level::Suggestion, Kind::OtherPackageManager, message)
                        .at(file, Some(index + 1)),
                );
            }
        };
        let mut context = Context::default();
        let mut index = 0;
        while index < lines.len() {
            let line = lines[index];
            if let Some(fence) = Fence::open(line) {
                let rejected = context.rejects(indent(line));
                let mut comment_rejects = false;
                index += 1;
                while index < lines.len() && !fence.closes(lines[index]) {
                    let (code, comment) = split_comment(lines[index]);
                    if code.trim().is_empty() {
                        comment_rejects = rejects(comment);
                    }
                    let skip = rejected || comment_rejects || self.is_doubtful(comment, comment);
                    if fence.shell && !skip {
                        report(index, self.others(scripts, code, true));
                    }
                    index += 1;
                }
                index += 1; // The closing line.
                continue;
            }
            // A sentence can continue on the next line.
            let mut end = index + 1;
            while end < lines.len() && continues(line, lines[end]) {
                end += 1;
            }
            let parts: Vec<_> = lines[index..end].iter().map(|l| code_spans(l)).collect();
            let prose: Vec<_> = parts.iter().map(|(_, rest)| rest.as_str()).collect();
            let prose = prose.join("\n");
            let skip = context.enter(line, &prose)
                || self.is_doubtful(&prose, &lines[index..end].join("\n"));
            if !skip {
                for (offset, (spans, _)) in parts.iter().enumerate() {
                    let commands = spans
                        .iter()
                        .flat_map(|span| self.others(scripts, span, false));
                    report(index + offset, commands.collect());
                }
            }
            index = end;
        }
        findings
    }

    /// Whether the text rejects a command, or also names the right manager, as in a table that
    /// gives the command for each one.
    fn is_doubtful(&self, prose: &str, whole: &str) -> bool {
        rejects(prose) || words(whole).any(|word| word == self.name)
    }

    fn message(&self, mut commands: Vec<String>) -> Option<String> {
        let mut seen = BTreeSet::new();
        commands.retain(|command| seen.insert(command.clone()));
        let last = commands.pop()?;
        let (list, verb) = if commands.is_empty() {
            (format!("`{last}`"), "is")
        } else {
            (format!("`{}` and `{last}`", commands.join("`, `")), "are")
        };
        let name = match self.name {
            "yarn" => "Yarn",
            "bun" => "Bun",
            name => name,
        };
        Some(format!(
            "{list} {verb} mentioned, but the project uses {name}"
        ))
    }

    /// Commands of other managers in a shell command line.
    fn others(&self, scripts: &Scripts, line: &str, in_shell: bool) -> Vec<String> {
        line.trim()
            .trim_start_matches("$ ")
            .split([';', '|', '&'])
            .filter_map(|command| self.other(scripts, command, in_shell))
            .collect()
    }

    /// The start of the command, made only of known words and names of scripts.
    fn other(&self, scripts: &Scripts, command: &str, in_shell: bool) -> Option<String> {
        let mut words = command
            .split_whitespace()
            .skip_while(|word| word.contains('=')); // `CI=1 npm test`
        let program = words.next()?;
        if !MANAGERS.contains(&program) || program == self.name {
            return None;
        }
        // What follows `--` is for the script.
        let words: Vec<_> = words.take_while(|word| *word != "--").collect();
        if words.is_empty() {
            // In a sentence, `yarn` is the name of the tool.
            return (in_shell && program == "yarn").then(|| program.to_owned());
        }
        if words
            .iter()
            .any(|word| matches!(*word, "-g" | "--global" | "--location=global" | "global"))
        {
            return None;
        }
        let mut rest = words.iter().copied();
        let first = loop {
            let word = rest.next()?;
            if WITH_VALUE.contains(&word) {
                rest.next();
            } else if !word.starts_with('-') {
                break word;
            }
        };
        if DEPENDENCIES.contains(&first) {
            let own = rest.any(|word| {
                let version = word.rfind('@').filter(|at| *at > 0);
                self.packages
                    .contains(&word[..version.unwrap_or(word.len())])
            });
            return (!own).then(|| format!("{program} {first}"));
        }
        if matches!(first, "run" | "run-script") {
            let name = rest.next()?;
            // `bun run` also takes files, and Bun can be only the runtime.
            let is_script = is_task_name(name) && !(program == "bun" && name.contains('.'));
            return is_script.then(|| format!("{program} {first} {name}"));
        }
        let runs_script = match program {
            "npm" => matches!(first, "start" | "t" | "test"),
            // These two are tools of Bun and not scripts.
            "bun" if matches!(first, "build" | "test") => false,
            _ => scripts.in_node(first),
        };
        (runs_script && is_task_name(first)).then(|| format!("{program} {first}"))
    }
}

/// What the text before a line says about it.
#[derive(Default)]
struct Context {
    /// The heading, as in "## Do not".
    heading: bool,
    /// The paragraph before a list or a block of code, as in "Never run:".
    intro: bool,
    /// Indentation of a list item that rejects the ones inside it.
    item: Option<usize>,
}

impl Context {
    fn rejects(&self, indent: usize) -> bool {
        self.heading || self.intro || self.item.is_some_and(|item| indent > item)
    }

    /// Moves to the paragraph, item or heading that starts in `line`, and tells whether the
    /// text before it rejects it.
    fn enter(&mut self, line: &str, prose: &str) -> bool {
        if line.trim().is_empty() {
            return false;
        }
        let indent = indent(line);
        if is_heading(line) {
            *self = Self {
                heading: rejects(prose),
                ..Self::default()
            };
        } else if is_item(line) {
            if self.item.is_some_and(|item| indent <= item) {
                self.item = None;
            }
            let rejected = self.rejects(indent);
            if self.item.is_none() && rejects(prose) {
                self.item = Some(indent);
            }
            return rejected;
        } else if indent == 0 && !is_row(line) {
            self.item = None;
            let end = prose.trim_end_matches(|c: char| c.is_whitespace() || "*_".contains(c));
            self.intro = end.ends_with(':') && rejects(prose);
        }
        self.rejects(indent)
    }
}

fn continues(first: &str, next: &str) -> bool {
    !first.trim().is_empty()
        && !next.trim().is_empty()
        && ![first, next].iter().any(|l| is_heading(l) || is_row(l))
        && !is_item(next)
        && Fence::open(next).is_none()
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

fn is_heading(line: &str) -> bool {
    line.starts_with('#')
}

/// A row of a table.
fn is_row(line: &str) -> bool {
    line.trim_start().starts_with('|')
}

fn is_item(line: &str) -> bool {
    let line = line.trim_start();
    let rest = line.trim_start_matches(|c: char| c.is_ascii_digit());
    let marker = if rest.len() < line.len() {
        rest.strip_prefix(['.', ')'])
    } else {
        rest.strip_prefix(['-', '*', '+'])
    };
    marker.is_some_and(|rest| rest.starts_with(char::is_whitespace))
}

/// The code and the comment of a line of shell.
fn split_comment(line: &str) -> (&str, &str) {
    let start = line.match_indices('#').map(|(at, _)| at).find(|at| {
        line[..*at]
            .chars()
            .next_back()
            .is_none_or(char::is_whitespace)
    });
    line.split_at(start.unwrap_or(line.len()))
}

fn words(text: &str) -> impl Iterator<Item = String> {
    text.split(|c: char| !c.is_alphanumeric() && !matches!(c, '\'' | '’'))
        .map(|word| word.replace('’', "'").to_lowercase())
}

fn rejects(text: &str) -> bool {
    text.contains(['❌', '🚫', '⛔', '✗', '✘'])
        || words(text).any(|word| word.ends_with("n't") || REJECTIONS.contains(&word.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_when_a_text_rejects_something() {
        for text in ["Never run", "Don’t", "use pnpm, NOT", "❌ x"] {
            assert!(rejects(text), "{text}");
        }
        for text in ["Notes", "Run nothing else", "Install it now"] {
            assert!(!rejects(text), "{text}");
        }
    }

    #[test]
    fn splits_shell_comments() {
        assert_eq!(split_comment("npm i # x"), ("npm i ", "# x"));
        assert_eq!(split_comment("npm i a#b"), ("npm i a#b", ""));
        assert_eq!(split_comment("# x"), ("", "# x"));
    }

    #[test]
    fn knows_list_items() {
        for line in ["- a", "  * a", "1. a", "12) a"] {
            assert!(is_item(line), "{line}");
        }
        for line in ["-a", "**a**", "1.5 a", "a - b"] {
            assert!(!is_item(line), "{line}");
        }
    }
}
