use anyhow::Result;

use super::{Command, Found, Purpose, Repo, version};

pub fn detect(repo: &Repo, dir: &str) -> Result<Option<Found>> {
    let Some(text) = repo.read(dir, "go.mod") else {
        return Ok(None);
    };
    let directive = |key: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(key)?.split_whitespace().next())
            .map(str::to_owned)
    };
    let mut commands = vec![
        Command::new(Purpose::Build, "go build ./..."),
        Command::new(Purpose::Test, "go test ./..."),
    ];
    let linter = [
        ".golangci.yml",
        ".golangci.yaml",
        ".golangci.toml",
        ".golangci.json",
    ];
    if repo.first(dir, &linter).is_some() {
        commands.push(Command::new(Purpose::Lint, "golangci-lint run"));
    }
    Ok(Some(Found {
        kind: "Go",
        name: directive("module "),
        runtime: directive("go ")
            .and_then(|declared| version(&declared))
            .map(|version| format!("Go {version}")),
        frameworks: Vec::new(),
        commands,
    }))
}
