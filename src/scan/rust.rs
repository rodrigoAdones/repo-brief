use anyhow::{Context, Result};
use toml::Table;

use super::{Command, Found, Purpose, Repo, ancestors, ci, join, version};

pub fn detect(repo: &Repo, dir: &str) -> Result<Option<Found>> {
    let Some(manifest) = manifest(repo, dir)? else {
        return Ok(None);
    };
    // Workspace members are covered by the commands of the workspace.
    for parent in ancestors(dir) {
        if manifest_or_none(repo, parent).is_some_and(|m| m.contains_key("workspace")) {
            return Ok(None);
        }
    }

    let scope = if manifest.contains_key("workspace") {
        " --workspace"
    } else {
        ""
    };
    let mut commands = vec![
        Command::new(Purpose::Build, format!("cargo build{scope}")),
        Command::new(Purpose::Test, format!("cargo test{scope}")),
    ];
    if repo.has(dir, "src/main.rs") {
        commands.push(Command::new(Purpose::Run, "cargo run"));
    }

    let in_ci = |command| dir.is_empty().then(|| repo.ci_command(command)).flatten();
    if let Some(command) = in_ci("cargo clippy") {
        let command = if ci::is_known(repo, &command) {
            command
        } else {
            format!("cargo clippy{scope}")
        };
        commands.push(Command::new(Purpose::Lint, command));
    } else if repo.first(dir, &["clippy.toml", ".clippy.toml"]).is_some() {
        commands.push(Command::new(Purpose::Lint, format!("cargo clippy{scope}")));
    }
    if in_ci("cargo fmt").is_some()
        || repo
            .first(dir, &["rustfmt.toml", ".rustfmt.toml"])
            .is_some()
    {
        commands.push(Command::new(Purpose::Format, "cargo fmt"));
    }

    let package = manifest.get("package");
    let text = |key| Some(package?.get(key)?.as_str()?.to_owned());
    Ok(Some(Found {
        kind: "Rust",
        name: text("name"),
        runtime: toolchain(repo, dir)
            .or_else(|| version(&text("rust-version")?))
            .map(|version| format!("Rust {version}")),
        frameworks: Vec::new(),
        commands,
    }))
}

fn manifest(repo: &Repo, dir: &str) -> Result<Option<Table>> {
    repo.read(dir, "Cargo.toml")
        .map(|text| {
            text.parse()
                .with_context(|| format!("cannot parse {}", join(dir, "Cargo.toml")))
        })
        .transpose()
}

fn manifest_or_none(repo: &Repo, dir: &str) -> Option<Table> {
    manifest(repo, dir).ok().flatten()
}

fn toolchain(repo: &Repo, dir: &str) -> Option<String> {
    let file: Table = repo.read(dir, "rust-toolchain.toml")?.parse().ok()?;
    version(file.get("toolchain")?.get("channel")?.as_str()?)
}
