//! Task runners that work with any language.

use anyhow::Result;

use super::{Command, Found, Purpose, Repo, is_task_name};

pub fn detect_make(repo: &Repo, dir: &str) -> Result<Option<Found>> {
    Ok(detect(repo, dir, &["Makefile", "makefile"], "Make", "make"))
}

pub fn detect_just(repo: &Repo, dir: &str) -> Result<Option<Found>> {
    Ok(detect(repo, dir, &["justfile", "Justfile"], "Just", "just"))
}

fn detect(
    repo: &Repo,
    dir: &str,
    names: &[&'static str],
    kind: &'static str,
    program: &str,
) -> Option<Found> {
    let text = repo.read(dir, repo.first(dir, names)?)?;
    let commands = text
        .lines()
        .filter_map(target)
        .filter_map(|name| {
            Some(Command::new(
                Purpose::from_task(name)?,
                format!("{program} {name}"),
            ))
        })
        .collect();
    Some(Found {
        kind,
        name: None,
        runtime: None,
        frameworks: Vec::new(),
        commands,
    })
}

/// The target in `name: dependencies`, ignoring recipes, assignments and pattern rules.
fn target(line: &str) -> Option<&str> {
    let (name, rest) = line.split_once(':')?;
    let assignment = rest.trim_start_matches(':').starts_with('=');
    (!assignment && is_task_name(name)).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::target;

    #[test]
    fn finds_targets_only() {
        assert_eq!(target("test: build"), Some("test"));
        assert_eq!(target("test := 1"), None);
        assert_eq!(target("test::=1"), None);
        assert_eq!(target("\techo a: b"), None);
        assert_eq!(target("%.o: %.c"), None);
        assert_eq!(target(".PHONY: test"), None);
    }
}
