use std::collections::BTreeSet;

use anyhow::{Context, Result};
use toml::{Table, Value};

use super::{Command, Found, Purpose, Repo, ancestors, join};

/// Lock file, install command and the prefix that runs a tool inside the environment.
const MANAGERS: &[(&str, &str, &str)] = &[
    ("uv.lock", "uv sync", "uv run "),
    ("poetry.lock", "poetry install", "poetry run "),
    ("pdm.lock", "pdm install", "pdm run "),
];

pub fn detect(repo: &Repo, dir: &str) -> Result<Option<Found>> {
    let manifests = [
        "pyproject.toml",
        "requirements.txt",
        "setup.py",
        "setup.cfg",
    ];
    if repo.first(dir, &manifests).is_none() {
        return Ok(None);
    }
    let pyproject: Table = match repo.read(dir, "pyproject.toml") {
        Some(text) => text
            .parse()
            .with_context(|| format!("cannot parse {}", join(dir, "pyproject.toml")))?,
        None => Table::new(),
    };
    let tool = |name: &str| pyproject.get("tool").and_then(|tools| tools.get(name));
    let dependencies = dependencies(repo, dir, &pyproject);
    let uses = |name: &str| tool(name).is_some() || dependencies.contains(name);

    let manager = |dir: &str| MANAGERS.iter().find(|(lock, ..)| repo.has(dir, lock));
    let (install, runner) = if let Some((_, install, runner)) = manager(dir) {
        (Some(*install), *runner)
    } else if let Some((.., runner)) = ancestors(dir)
        .find_map(manager)
        .filter(|(lock, ..)| *lock == "uv.lock")
    {
        // Only uv shares one lock file, and one environment, between workspace members.
        (Some("uv sync"), *runner)
    } else if repo.has(dir, "requirements.txt") {
        (Some("python -m pip install -r requirements.txt"), "")
    } else if pyproject.contains_key("build-system") || repo.has(dir, "setup.py") {
        (Some("python -m pip install -e ."), "")
    } else {
        (None, "")
    };

    let mut commands: Vec<_> = install
        .map(|install| Command::new(Purpose::Install, install))
        .into_iter()
        .collect();
    let mut add = |purpose, run: &str| {
        commands.push(Command::new(purpose, format!("{runner}{run}")));
    };
    if repo.has(dir, "manage.py") {
        add(Purpose::Run, "python manage.py runserver");
    }
    if uses("pytest") || repo.has(dir, "pytest.ini") {
        add(Purpose::Test, "pytest");
    } else if repo.has(dir, "manage.py") {
        add(Purpose::Test, "python manage.py test");
    } else if repo.has(dir, "tox.ini") {
        add(Purpose::Test, "tox");
    } else if repo.has(dir, "noxfile.py") {
        add(Purpose::Test, "nox");
    }
    if uses("ruff") || repo.first(dir, &["ruff.toml", ".ruff.toml"]).is_some() {
        add(Purpose::Lint, "ruff check .");
    } else if uses("flake8") || repo.has(dir, ".flake8") {
        add(Purpose::Lint, "flake8");
    }
    if tool("ruff").is_some_and(|ruff| ruff.get("format").is_some()) {
        add(Purpose::Format, "ruff format .");
    } else if uses("black") {
        add(Purpose::Format, "black .");
    }
    if uses("mypy") || repo.has(dir, "mypy.ini") {
        // With `files` configured, a path on the command line would override it.
        let configured = tool("mypy").is_some_and(|mypy| mypy.get("files").is_some());
        add(
            Purpose::Typecheck,
            if configured { "mypy" } else { "mypy ." },
        );
    } else if uses("pyright") || repo.has(dir, "pyrightconfig.json") {
        add(Purpose::Typecheck, "pyright");
    }

    let project = |key| Some(pyproject.get("project")?.get(key)?.as_str()?.to_owned());
    let pinned = || Some(repo.read(dir, ".python-version")?.trim().to_owned());
    let runtime = pinned().or_else(|| project("requires-python"));
    Ok(Some(Found {
        kind: "Python",
        name: project("name").or_else(|| Some(tool("poetry")?.get("name")?.as_str()?.to_owned())),
        runtime: runtime.map(|version| format!("Python {}", super::node::readable(&version))),
        commands,
    }))
}

/// Names of every declared dependency, development ones included.
fn dependencies(repo: &Repo, dir: &str, pyproject: &Table) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut list = |value: Option<&Value>| {
        let entries = value.and_then(Value::as_array).into_iter().flatten();
        names.extend(entries.filter_map(Value::as_str).filter_map(requirement));
    };
    let project = pyproject.get("project");
    list(project.and_then(|p| p.get("dependencies")));
    for groups in [
        project.and_then(|p| p.get("optional-dependencies")),
        pyproject.get("dependency-groups"),
    ] {
        for (_, group) in groups.and_then(Value::as_table).into_iter().flatten() {
            list(Some(group));
        }
    }

    let poetry = pyproject.get("tool").and_then(|tools| tools.get("poetry"));
    let mut keys = |value: Option<&Value>| {
        let table = value.and_then(Value::as_table).into_iter().flatten();
        names.extend(table.map(|(name, _)| name.to_lowercase()));
    };
    keys(poetry.and_then(|p| p.get("dependencies")));
    keys(poetry.and_then(|p| p.get("dev-dependencies")));
    let groups = poetry
        .and_then(|p| p.get("group"))
        .and_then(Value::as_table);
    for (_, group) in groups.into_iter().flatten() {
        keys(group.get("dependencies"));
    }

    for file in [
        "requirements.txt",
        "requirements-dev.txt",
        "dev-requirements.txt",
    ] {
        let text = repo.read(dir, file).unwrap_or_default();
        names.extend(text.lines().filter_map(requirement));
    }
    names
}

/// The package name in a requirement such as `Black[jupyter]>=24 ; python_version > "3.9"`.
fn requirement(line: &str) -> Option<String> {
    let name: String = line
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || "-_.".contains(*c))
        .collect();
    name.starts_with(|c: char| c.is_ascii_alphanumeric())
        .then(|| name.to_lowercase())
}
