//! Task runners that work with any language.

use std::collections::BTreeMap;

use anyhow::Result;

use super::publish::Tasks;
use super::{Command, Found, Repo, is_task_name};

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
    let tasks = Tasks::new(&texts(&text, program), &[program]);
    let commands = text
        .lines()
        .filter_map(target)
        .filter_map(|name| {
            Some(Command::new(
                tasks.purpose(name)?,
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

/// Each target with its recipe, and with its dependencies written as a call to them.
pub fn texts(text: &str, program: &str) -> BTreeMap<String, String> {
    let text = text.replace("\\\r\n", " ").replace("\\\n", " ");
    let mut texts: BTreeMap<String, String> = BTreeMap::new();
    let mut names: Vec<&str> = Vec::new();
    for line in text.lines() {
        let recipe = if line.starts_with([' ', '\t']) {
            // Make and Just take these marks before the command.
            line.trim_start()
                .trim_start_matches(['@', '-', '+'])
                .to_owned()
        } else if let Some((targets, rest)) = line.split_once(':')
            && !line.starts_with('#')
            && !rest.trim_start_matches(':').starts_with('=')
        {
            let targets = targets.trim_start_matches('@').split_whitespace();
            // A recipe of Just has its parameters after the name.
            names = targets
                .take(if program == "just" { 1 } else { usize::MAX })
                .collect();
            let (needs, recipe) = rest.split_once(';').unwrap_or((rest, ""));
            let needs = needs.replace(['&', '|', '(', ')'], " ");
            format!("{program} {needs}\n{recipe}")
        } else {
            continue;
        };
        for name in &names {
            let text = texts.entry((*name).to_owned()).or_default();
            text.push_str(&recipe);
            text.push('\n');
        }
    }
    texts
}

/// The target in `name: dependencies`, ignoring recipes, assignments and pattern rules.
fn target(line: &str) -> Option<&str> {
    let (name, rest) = line.split_once(':')?;
    let assignment = rest.trim_start_matches(':').starts_with('=');
    (!assignment && is_task_name(name)).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::{target, texts};

    #[test]
    fn reads_recipes_and_dependencies() {
        let make = texts(
            ".PHONY: all\nX := a:b\nbuild image: deps | dir ; go build\n\t@docker \\\n\tpush x\n",
            "make",
        );
        assert_eq!(
            make["build"],
            "make  deps   dir \n go build\ndocker  \tpush x\n"
        );
        assert_eq!(make["build"], make["image"]);
        let just = texts("build tag='x': (push tag)\n    -cargo build\n", "just");
        assert_eq!(just["build"], "just   push tag \n\ncargo build\n");
        assert_eq!(just.len(), 1);
    }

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
