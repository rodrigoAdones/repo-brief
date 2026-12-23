//! Decides what each output file should contain, keeping hand-written text.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use anyhow::{Context, Result, bail};

pub const START: &str = "<!-- repo-brief:start -->";
pub const END: &str = "<!-- repo-brief:end -->";

const AGENTS: &str = "AGENTS.md";
const CLAUDE: &str = "CLAUDE.md";
const IMPORT: &str = "@AGENTS.md";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Created,
    Updated,
    Unchanged,
}

impl Change {
    pub fn label(self) -> &'static str {
        match self {
            Change::Created => "created",
            Change::Updated => "updated",
            Change::Unchanged => "unchanged",
        }
    }
}

#[derive(Debug)]
pub struct PlannedFile {
    pub name: &'static str,
    pub content: String,
    pub change: Change,
}

impl PlannedFile {
    fn new(name: &'static str, before: Option<&str>, content: String) -> Self {
        let change = match before {
            None => Change::Created,
            Some(before) if before == content => Change::Unchanged,
            Some(_) => Change::Updated,
        };
        Self {
            name,
            content,
            change,
        }
    }
}

/// Plans AGENTS.md. Only the text between the markers belongs to repo-brief.
pub fn plan_agents(root: &Path, block: &str, append: bool) -> Result<PlannedFile> {
    let path = root.join(AGENTS);
    refuse_symlink(&path)?;
    let Some(before) = read_optional(&path)? else {
        let content = format!(
            "# AGENTS.md\n\n{START}\n{block}{END}\n\n\
             <!-- Add below what the code does not show: conventions, decisions, gotchas. -->\n"
        );
        return Ok(PlannedFile::new(AGENTS, None, content));
    };

    let newline = if before.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let section = format!("{START}\n{block}{END}").replace('\n', newline);
    let content = match find_block(&before)? {
        Some((start, end)) => format!("{}{section}{}", &before[..start], &before[end..]),
        None if before.trim().is_empty() => format!("{section}{newline}"),
        None if append => format!("{}{newline}{newline}{section}{newline}", before.trim_end()),
        None => bail!(
            "AGENTS.md already exists and was not created by repo-brief; nothing was changed. \
             Use --append to add the generated block at the end and keep your text"
        ),
    };
    Ok(PlannedFile::new(AGENTS, Some(&before), content))
}

/// Plans a CLAUDE.md that imports AGENTS.md, so there is one source of truth.
pub fn plan_claude(root: &Path) -> Result<PlannedFile> {
    let path = root.join(CLAUDE);
    if links_to_agents(root) {
        // Claude Code already reads AGENTS.md through the link.
        return Ok(PlannedFile {
            name: CLAUDE,
            content: String::new(),
            change: Change::Unchanged,
        });
    }
    refuse_symlink(&path)?;
    let Some(before) = read_optional(&path)? else {
        return Ok(PlannedFile::new(CLAUDE, None, format!("{IMPORT}\n")));
    };
    let content = if imports_agents(&before) {
        before.clone()
    } else {
        let newline = if before.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        format!("{IMPORT}{newline}{newline}{before}")
    };
    Ok(PlannedFile::new(CLAUDE, Some(&before), content))
}

/// True when a CLAUDE.md exists that makes Claude Code skip AGENTS.md.
pub fn claude_hides_agents(root: &Path) -> bool {
    !links_to_agents(root)
        && fs::read_to_string(root.join(CLAUDE)).is_ok_and(|text| !imports_agents(&text))
}

fn imports_agents(text: &str) -> bool {
    text.split_whitespace()
        .any(|word| word == IMPORT || word == "@./AGENTS.md")
}

fn links_to_agents(root: &Path) -> bool {
    fs::read_link(root.join(CLAUDE))
        .is_ok_and(|target| target == Path::new(AGENTS) || target == Path::new("./AGENTS.md"))
}

fn refuse_symlink(path: &Path) -> Result<()> {
    if path.is_symlink() {
        bail!(
            "{} is a symbolic link; repo-brief does not write through links",
            path.display()
        );
    }
    Ok(())
}

fn read_optional(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("cannot read {}", path.display())),
    }
}

/// Byte range of the generated block, markers included.
fn find_block(text: &str) -> Result<Option<(usize, usize)>> {
    let starts: Vec<_> = text.match_indices(START).collect();
    let ends: Vec<_> = text.match_indices(END).collect();
    match (starts.as_slice(), ends.as_slice()) {
        ([], []) => Ok(None),
        ([(start, _)], [(end, _)]) if start < end => Ok(Some((*start, end + END.len()))),
        _ => bail!(
            "AGENTS.md has incomplete or repeated repo-brief markers; keep one {START} followed \
             by one {END}"
        ),
    }
}
