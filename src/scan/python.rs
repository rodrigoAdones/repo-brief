use std::collections::BTreeSet;

use anyhow::{Context, Result};
use toml::{Table, Value};

use super::{Command, Found, Purpose, Repo, ancestors, is_task_name, join, readable};

const FRAMEWORKS: &[(&str, &str)] = &[
    ("django", "Django"),
    ("flask", "Flask"),
    ("fastapi", "FastAPI"),
    ("streamlit", "Streamlit"),
    ("gradio", "Gradio"),
];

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
        add(Purpose::Develop, "python manage.py runserver");
    } else if let Some((purpose, run)) = entry_point(repo, dir, &dependencies) {
        add(purpose, &run);
    }
    let tests = tests(repo, dir);
    if uses("pytest") || repo.has(dir, "pytest.ini") || tests == Some("pytest") {
        add(Purpose::Test, "pytest");
    } else if repo.has(dir, "manage.py") {
        add(Purpose::Test, "python manage.py test");
    } else if repo.has(dir, "tox.ini") {
        add(Purpose::Test, "tox");
    } else if repo.has(dir, "noxfile.py") {
        add(Purpose::Test, "nox");
    } else if let Some(run) = tests {
        add(Purpose::Test, run);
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
        runtime: runtime.map(|version| format!("Python {}", readable(&version))),
        frameworks: FRAMEWORKS
            .iter()
            .filter(|(package, _)| dependencies.contains(*package))
            .map(|(_, name)| (*name, None))
            .collect(),
        commands,
    }))
}

/// How to run a project that is a few scripts, when there is one clear script to start from.
fn entry_point(
    repo: &Repo,
    dir: &str,
    dependencies: &BTreeSet<String>,
) -> Option<(Purpose, String)> {
    let scripts: Vec<_> = modules(repo, dir)
        .filter(|name| {
            is_task_name(name)
                && !name.starts_with("test_")
                && !matches!(*name, "setup.py" | "conftest.py" | "noxfile.py")
        })
        .filter_map(|name| Some((name, repo.read(dir, name)?)))
        .collect();
    let pick = |matches: &dyn Fn(&str) -> bool| {
        let found: Vec<_> = scripts
            .iter()
            .filter(|(_, text)| matches(text))
            .map(|(name, _)| *name)
            .collect();
        match found.as_slice() {
            [only] => Some(*only),
            _ => [
                "main.py",
                "app.py",
                "streamlit_app.py",
                "run.py",
                "server.py",
            ]
            .into_iter()
            .find(|name| found.contains(name)),
        }
    };
    let is_main = |text: &str| {
        text.lines()
            .any(|line| line.starts_with("if __name__ ==") && line.contains("__main__"))
    };

    if dependencies.contains("streamlit") {
        let is_app = |text: &str| text.contains("import streamlit");
        let script = pick(&|text| is_app(text) && is_main(text)).or_else(|| pick(&is_app))?;
        return Some((Purpose::Develop, format!("streamlit run {script}")));
    }
    if let Some(script) = pick(&is_main) {
        return Some((Purpose::Run, format!("python {script}")));
    }
    if dependencies.contains("flask")
        && let Some(script) = pick(&|text| text.contains("= Flask("))
    {
        let module = script.trim_end_matches(".py");
        return Some((
            Purpose::Develop,
            format!("flask --app {module} run --debug"),
        ));
    }
    if dependencies.contains("uvicorn")
        && let Some(script) = pick(&|text| text.lines().any(|l| l.starts_with("app = FastAPI(")))
    {
        let module = script.trim_end_matches(".py");
        return Some((Purpose::Develop, format!("uvicorn {module}:app --reload")));
    }
    None
}

/// The runner that the test files themselves import.
fn tests(repo: &Repo, dir: &str) -> Option<&'static str> {
    let import = |dir: &str, module: &str| {
        modules(repo, dir)
            .filter(|name| name.starts_with("test_"))
            .filter_map(|name| repo.read(dir, name))
            .any(|text| {
                text.lines().any(|line| {
                    let mut words = line.split_whitespace();
                    matches!(words.next(), Some("import" | "from")) && words.next() == Some(module)
                })
            })
    };
    let folder = join(dir, "tests");
    if import(dir, "pytest") || import(&folder, "pytest") {
        Some("pytest")
    } else if import(&folder, "unittest") {
        Some("python -m unittest discover -s tests")
    } else if import(dir, "unittest") {
        Some("python -m unittest")
    } else {
        None
    }
}

/// Names of the Python files directly in `dir`.
fn modules<'a>(repo: &'a Repo, dir: &str) -> impl Iterator<Item = &'a str> {
    let prefix = join(dir, "");
    repo.files.iter().filter_map(move |file| {
        let name = file.strip_prefix(&prefix)?;
        (name.ends_with(".py") && !name.contains('/')).then_some(name)
    })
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
