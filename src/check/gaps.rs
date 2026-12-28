//! What the repository lacks for an agent to work and verify its own changes.
//!
//! These are suggestions: a repository can have good reasons to go without any of them.

use std::collections::BTreeMap;

use serde_json::Value;
use toml::Table;

use super::references::is_ignored;
use super::score::Loss;
use super::testing::has_tests;
use super::{Finding, Level};
use crate::scan::{Brief, Purpose, Repo, ancestors, is_sample, join, project_dirs};

/// Files that pin the version of any language.
const VERSION_MANAGERS: &[&str] = &[".tool-versions", "mise.toml", ".mise.toml"];

const PHP_ANALYZERS: &[&str] = &[
    "phpstan.neon",
    "phpstan.neon.dist",
    "phpstan.dist.neon",
    "psalm.xml",
    "psalm.xml.dist",
];
const NODE_LINTERS: &[&str] = &[
    "eslint.config.js",
    "eslint.config.mjs",
    "eslint.config.cjs",
    "eslint.config.ts",
    ".eslintrc.js",
    ".eslintrc.cjs",
    ".eslintrc.json",
    ".eslintrc.yml",
    ".eslintrc.yaml",
    ".eslintrc",
    "biome.json",
    "biome.jsonc",
    ".oxlintrc.json",
];

/// How each language reads an environment variable, up to its name.
const ENV_READS: &[&str] = &[
    "process.env.",
    "process.env[",
    "import.meta.env.",
    "os.environ[",
    "os.environ.get(",
    "os.getenv(",
    "env::var(",
    "os.Getenv(",
    "System.getenv(",
    "Environment.GetEnvironmentVariable(",
    " env(",
    " getenv(",
];
/// Set by the system, the tools or the CI service, not by the person.
const SYSTEM_VARIABLES: &[&str] = &[
    "APPDATA",
    "BASE_URL",
    "CI",
    "DEV",
    "EDITOR",
    "HOME",
    "LANG",
    "MODE",
    "NODE_ENV",
    "NO_COLOR",
    "PATH",
    "PROD",
    "PWD",
    "SHELL",
    "SSR",
    "TEMP",
    "TERM",
    "TMPDIR",
    "USER",
    "USERPROFILE",
];
const ENV_LANGUAGES: &[&str] = &[
    "cjs", "cs", "go", "java", "js", "jsx", "kt", "mjs", "php", "py", "rs", "svelte", "ts", "tsx",
    "vue",
];

pub fn check(repo: &Repo, brief: &Brief) -> Vec<Finding> {
    // Without a known project there is nothing to compare with.
    if brief.projects.is_empty() {
        return Vec::new();
    }
    let kinds: Vec<_> = brief.projects.iter().map(|project| project.kind).collect();
    let mut messages = Vec::new();
    let command = (!brief.has(Purpose::Test)).then(|| test_advice(&kinds));
    match (has_tests(repo, brief), command) {
        (Some(false), None) => messages.push((
            Some(Loss::Tests),
            "no tests found; write some, so an agent can verify its changes".to_owned(),
        )),
        (Some(false), Some(advice)) => messages.push((
            Some(Loss::Tests),
            format!("no tests found; write some, and {advice}"),
        )),
        // The command is the only evidence when the tests cannot be read.
        (None, Some(advice)) => messages.push((
            Some(Loss::Tests),
            format!("no test command found; {advice}"),
        )),
        (Some(true), Some(advice)) => {
            messages.push((
                None,
                format!("there are tests, but no command for them; {advice}"),
            ));
        }
        (Some(true) | None, None) => {}
    }
    messages.extend(linter(repo, brief));
    if brief.ci.is_empty() {
        messages.push((
            Some(Loss::Ci),
            "no CI found; add a workflow that runs the tests on every pull request, such as \
             `.github/workflows/ci.yml`"
                .to_owned(),
        ));
    }

    let mut unlocked = Gaps::default();
    let mut unpinned = Gaps::default();
    // A C# repository can have a package.json only for its browser tests.
    let minor_node = is_minor(brief, "Node.js");
    let mut minor_unlocked = Gaps::default();
    let mut minor_unpinned = Gaps::default();
    for dir in project_dirs(&repo.files) {
        node(
            repo,
            &dir,
            if minor_node {
                &mut minor_unlocked
            } else {
                &mut unlocked
            },
            if minor_node {
                &mut minor_unpinned
            } else {
                &mut unpinned
            },
        );
        python(repo, &dir, &mut unlocked, &mut unpinned);
        rust(repo, &dir, &mut unlocked, &mut unpinned);
        php(repo, &dir, &mut unlocked, &mut unpinned);
        go(repo, &dir, &mut unlocked);
    }
    for (gaps, loss) in [(unlocked, Some(Loss::Lockfile)), (minor_unlocked, None)] {
        let gaps = gaps.messages("has no lockfile");
        messages.extend(gaps.map(|message| (loss, message)));
    }
    for (gaps, loss) in [(unpinned, Some(Loss::Version)), (minor_unpinned, None)] {
        let gaps = gaps.messages("does not say which version of the language it needs");
        messages.extend(gaps.map(|message| (loss, message)));
    }
    messages.extend(env_example(repo).map(|message| (Some(Loss::EnvExample), message)));
    messages
        .into_iter()
        .map(|(loss, message)| {
            let finding = Finding::new(Level::Suggestion, message);
            match loss {
                Some(loss) => finding.costs(loss),
                None => finding,
            }
        })
        .collect()
}

fn test_advice(kinds: &[&str]) -> &'static str {
    for kind in kinds {
        match *kind {
            "Node.js" => return "add a `test` script to `package.json`",
            "Python" => return "add pytest to the development dependencies",
            "PHP" => return "add `phpunit/phpunit` to `require-dev` in `composer.json`",
            ".NET" => return "add a test project to the solution",
            // Known only by what CI runs.
            "Dart" | "Deno" | "Elixir" | "Ruby" | "Scala" | "Swift" => return "run the tests in CI",
            _ => {}
        }
    }
    "add a `test` target"
}

/// The languages of the kinds of project that have advice about linters.
fn languages_of(kind: &str) -> &'static [&'static str] {
    match kind {
        "Rust" => &["Rust"],
        "Node.js" => &["TypeScript", "JavaScript", "Vue", "Svelte"],
        "Python" => &["Python"],
        "PHP" => &["PHP"],
        "Go" => &["Go"],
        _ => &[],
    }
}

/// The most used language, without the ones that only go along with another.
fn main_language(brief: &Brief) -> Option<&str> {
    brief
        .languages
        .iter()
        .map(String::as_str)
        .find(|name| !matches!(*name, "CSS" | "HTML" | "SQL" | "Shell"))
}

/// Whether the repository is about other languages, and this one is only in a few files.
fn is_minor(brief: &Brief, kind: &str) -> bool {
    main_language(brief).is_some()
        && !languages_of(kind)
            .iter()
            .any(|name| brief.languages.iter().any(|used| used == name))
}

fn linter(repo: &Repo, brief: &Brief) -> Option<(Option<Loss>, String)> {
    if brief.has(Purpose::Lint) {
        return None;
    }
    let mut kinds: Vec<_> = brief
        .projects
        .iter()
        .map(|project| project.kind)
        .filter(|kind| lint_advice(kind).is_some() && !is_minor(brief, kind))
        .collect();
    // PHPStan and Psalm find more than a linter does.
    if kinds.contains(&"PHP") && has_file(repo, PHP_ANALYZERS) {
        return None;
    }
    let is_main =
        |kind: &str| main_language(brief).is_none_or(|main| languages_of(kind).contains(&main));
    kinds.sort_by_key(|kind| !is_main(kind));
    let kind = kinds.first()?;
    let advice = lint_advice(kind)?;
    if kinds.contains(&"Node.js") && has_file(repo, NODE_LINTERS) {
        return Some((
            None,
            "there is a linter, but no command for it; add a `lint` script to `package.json`"
                .to_owned(),
        ));
    }
    // The scan does not know the linters of Java or C#. Lacking one costs nothing there, and
    // some JavaScript next to them does not change that.
    let loss = is_main(kind).then_some(Loss::Linter);
    Some((loss, format!("no linter found; {advice}")))
}

/// Whether a project has a file with one of these names.
fn has_file(repo: &Repo, names: &[&'static str]) -> bool {
    project_dirs(&repo.files)
        .iter()
        .any(|dir| repo.first(dir, names).is_some())
}

fn lint_advice(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "Rust" => "run `cargo clippy` in CI or add `clippy.toml`",
        "Node.js" => "add a `lint` script to `package.json`, for example with ESLint",
        "Python" => "add Ruff to the development dependencies",
        "PHP" => "add a `lint` script to `composer.json`, for example with PHP_CodeSniffer",
        "Go" => "add `.golangci.yml` to use golangci-lint",
        _ => return None,
    })
}

/// Manifests with the same gap, by advice, so a monorepo gets one line and not twenty.
#[derive(Default)]
struct Gaps(BTreeMap<&'static str, Vec<String>>);

impl Gaps {
    fn add(&mut self, manifest: String, advice: &'static str) {
        self.0.entry(advice).or_default().push(manifest);
    }

    fn messages(self, problem: &str) -> impl Iterator<Item = String> {
        self.0.into_iter().map(move |(advice, manifests)| {
            let more = match manifests.len() - 1 {
                0 => String::new(),
                more => format!(" (and {more} more)"),
            };
            format!("`{}`{more} {problem}; {advice}", manifests[0])
        })
    }
}

/// Whether the directory or one above it has any of the files.
fn has_above(repo: &Repo, dir: &str, names: &[&'static str]) -> bool {
    std::iter::once(dir)
        .chain(ancestors(dir))
        .any(|dir| repo.first(dir, names).is_some())
}

fn json(repo: &Repo, dir: &str, name: &str) -> Option<Value> {
    serde_json::from_str(&repo.read(dir, name)?).ok()
}

fn toml(repo: &Repo, dir: &str, name: &str) -> Option<Table> {
    repo.read(dir, name)?.parse().ok()
}

fn has_entries(value: Option<&Value>) -> bool {
    value
        .and_then(Value::as_object)
        .is_some_and(|entries| !entries.is_empty())
}

fn node(repo: &Repo, dir: &str, unlocked: &mut Gaps, unpinned: &mut Gaps) {
    let Some(package) = json(repo, dir, "package.json") else {
        return;
    };
    if !["dependencies", "devDependencies"]
        .iter()
        .any(|section| has_entries(package.get(section)))
    {
        return;
    }
    let locks = [
        "package-lock.json",
        "npm-shrinkwrap.json",
        "pnpm-lock.yaml",
        "yarn.lock",
        "bun.lock",
        "bun.lockb",
    ];
    // Applications install exact versions. A library can leave them out on purpose: `files`
    // says what it publishes, and .gitignore that the lockfile is not forgotten.
    let is_library = package.get("files").is_some()
        && package.get("private").and_then(Value::as_bool) != Some(true)
        && locks.iter().any(|lock| is_ignored(repo, &join(dir, lock)));
    if !is_library && !has_above(repo, dir, &locks) {
        unlocked.add(
            join(dir, "package.json"),
            "commit the one that your package manager creates",
        );
    }
    let declares = |dir: &str| {
        json(repo, dir, "package.json").is_some_and(|package| {
            ["/engines/node", "/volta/node", "/devEngines/runtime"]
                .iter()
                .any(|field| package.pointer(field).is_some())
        })
    };
    if !has_above(repo, dir, &[".nvmrc", ".node-version"])
        && !has_above(repo, dir, VERSION_MANAGERS)
        && !std::iter::once(dir).chain(ancestors(dir)).any(declares)
    {
        unpinned.add(
            join(dir, "package.json"),
            "add `.nvmrc` or `engines.node` for Node.js",
        );
    }
}

fn python(repo: &Repo, dir: &str, unlocked: &mut Gaps, unpinned: &mut Gaps) {
    let pyproject = toml(repo, dir, "pyproject.toml");
    let requirements = repo.read(dir, "requirements.txt");
    let poetry = pyproject
        .as_ref()
        .and_then(|file| file.get("tool")?.get("poetry"));
    let project = pyproject.as_ref().and_then(|file| file.get("project"));
    // A pyproject.toml can also be only the settings of some tools.
    if requirements.is_none() && poetry.is_none() && project.is_none() {
        return;
    }
    let manifest = if project.is_some() || poetry.is_some() {
        "pyproject.toml"
    } else {
        "requirements.txt"
    };

    let locks = [
        "uv.lock",
        "poetry.lock",
        "pdm.lock",
        "pylock.toml",
        "Pipfile.lock",
    ];
    if !has_above(repo, dir, &locks) {
        if let Some(text) = requirements {
            let loose = text.lines().any(|line| {
                line.trim_start()
                    .starts_with(|c: char| c.is_ascii_alphanumeric())
                    && !line.contains("==")
                    && !line.contains('@')
                    && !line.contains("://")
            });
            if loose {
                unlocked.add(
                    join(dir, "requirements.txt"),
                    "pin every version with `==`, or use uv and commit `uv.lock`",
                );
            }
        } else if poetry.is_some()
            || project
                .and_then(|project| project.get("dependencies")?.as_array())
                .is_some_and(|dependencies| !dependencies.is_empty())
        {
            unlocked.add(
                join(dir, manifest),
                "commit the one that uv, Poetry or PDM creates",
            );
        }
    }

    let declared = project.is_some_and(|project| project.get("requires-python").is_some())
        || poetry.is_some_and(|poetry| {
            poetry
                .get("dependencies")
                .is_some_and(|dependencies| dependencies.get("python").is_some())
        });
    if !declared
        && !has_above(repo, dir, &[".python-version", "runtime.txt"])
        && !has_above(repo, dir, VERSION_MANAGERS)
    {
        unpinned.add(
            join(dir, manifest),
            "add `.python-version` or `requires-python` for Python",
        );
    }
}

fn rust(repo: &Repo, dir: &str, unlocked: &mut Gaps, unpinned: &mut Gaps) {
    let Some(manifest) = toml(repo, dir, "Cargo.toml") else {
        return;
    };
    // Members of a workspace follow its root.
    if ancestors(dir).any(|parent| {
        toml(repo, parent, "Cargo.toml").is_some_and(|parent| parent.contains_key("workspace"))
    }) {
        return;
    }
    if !repo.has(dir, "Cargo.lock") {
        unlocked.add(join(dir, "Cargo.toml"), "commit `Cargo.lock`");
    }
    let declared = |table: Option<&toml::Value>| {
        table.is_some_and(|package| package.get("rust-version").is_some())
    };
    if !declared(manifest.get("package"))
        && !declared(manifest.get("workspace").and_then(|w| w.get("package")))
        && !has_above(repo, dir, &["rust-toolchain.toml", "rust-toolchain"])
        && !has_above(repo, dir, VERSION_MANAGERS)
    {
        unpinned.add(
            join(dir, "Cargo.toml"),
            "add `rust-version` or `rust-toolchain.toml` for Rust",
        );
    }
}

fn php(repo: &Repo, dir: &str, unlocked: &mut Gaps, unpinned: &mut Gaps) {
    let Some(composer) = json(repo, dir, "composer.json") else {
        return;
    };
    // Libraries are tested against a range of versions, so they usually have no lockfile.
    // Composer takes a package without a type as a library, but many applications do not set
    // it. Ignoring the lockfile tells them apart.
    let is_library = match composer.get("type").and_then(Value::as_str) {
        Some(kind) => kind == "library",
        None => is_ignored(repo, &join(dir, "composer.lock")),
    };
    let has_packages = ["require", "require-dev"].iter().any(|section| {
        composer
            .get(section)
            .and_then(Value::as_object)
            .is_some_and(|packages| packages.keys().any(|name| name.contains('/')))
    });
    if has_packages && !is_library && !has_above(repo, dir, &["composer.lock"]) {
        unlocked.add(join(dir, "composer.json"), "commit `composer.lock`");
    }
    if composer.pointer("/require/php").is_none()
        && composer.pointer("/config/platform/php").is_none()
        && !has_above(repo, dir, &[".php-version"])
        && !has_above(repo, dir, VERSION_MANAGERS)
    {
        unpinned.add(join(dir, "composer.json"), "add `php` to `require` for PHP");
    }
}

fn go(repo: &Repo, dir: &str, unlocked: &mut Gaps) {
    let Some(text) = repo.read(dir, "go.mod") else {
        return;
    };
    if text.lines().any(|line| line.starts_with("require")) && !repo.has(dir, "go.sum") {
        unlocked.add(join(dir, "go.mod"), "commit `go.sum`");
    }
}

/// Only that the file is missing. Which variables it should have is not compared.
fn env_example(repo: &Repo) -> Option<String> {
    // Many programs read optional variables. Ignoring `.env` shows that people here create one.
    // The scan leaves out what .gitignore covers, and `.env.*` also covers a committed example.
    if !is_ignored(repo, ".env")
        || repo.files.iter().any(|file| is_env_example(file))
        || repo.root.join(".env.example").is_file()
    {
        return None;
    }
    repo.files.iter().find_map(|file| {
        let (stem, extension) = file.rsplit_once('.')?;
        if !ENV_LANGUAGES.contains(&extension) || !is_product_code(stem) {
            return None;
        }
        let text = repo.read("", file)?;
        // Rust keeps unit tests in the same file, after the code.
        let code = text.split("#[cfg(test)]").next()?;
        let variable = env_variable(code)?;
        Some(format!(
            "`{file}` reads the environment variable `{variable}`, but there is no \
             `.env.example`; add one with the names of the variables and no secrets"
        ))
    })
}

fn is_env_example(file: &str) -> bool {
    let name = file.rsplit('/').next().unwrap_or(file).to_lowercase();
    // Symfony commits `.env` itself, with harmless defaults.
    name == ".env"
        || (name.split('.').any(|part| part == "env")
            && ["example", "sample", "template", "dist"]
                .iter()
                .any(|word| name.contains(word)))
}

/// Tests, scripts and tool settings read variables that nobody has to set up.
fn is_product_code(stem: &str) -> bool {
    stem.split('/').all(|part| {
        !part.starts_with('.')
            && !is_sample(part)
            && !matches!(part, "test" | "tests" | "__tests__" | "e2e" | "scripts")
    }) && ![".test", ".spec", ".config", "_test"]
        .iter()
        .any(|suffix| stem.ends_with(suffix))
}

fn env_variable(text: &str) -> Option<&str> {
    text.lines()
        .filter(|line| !line.trim_start().starts_with(['/', '#', '*']))
        .flat_map(|line| {
            ENV_READS.iter().flat_map(move |read| {
                line.match_indices(read)
                    .map(move |(at, _)| line[at + read.len()..].trim_start_matches(['"', '\'']))
            })
        })
        .filter_map(|rest| {
            let end = rest
                .find(|c: char| !c.is_ascii_uppercase() && !c.is_ascii_digit() && c != '_')
                .unwrap_or(rest.len());
            Some(&rest[..end]).filter(|name| name.starts_with(|c: char| c.is_ascii_uppercase()))
        })
        .find(|name| {
            name.len() > 1 && !SYSTEM_VARIABLES.contains(name) && !name.starts_with("GITHUB_")
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_environment_variables() {
        assert_eq!(
            env_variable("const a = process.env.API_KEY!"),
            Some("API_KEY")
        );
        assert_eq!(env_variable("k = os.environ[\"DB_URL\"]"), Some("DB_URL"));
        assert_eq!(env_variable("process.env.NODE_ENV"), None);
        assert_eq!(env_variable("process.env.npm_x"), None);
        assert_eq!(env_variable("// process.env.API_KEY"), None);
    }

    #[test]
    fn recognizes_env_examples() {
        assert!(is_env_example("apps/web/.env.local.example"));
        assert!(is_env_example(".env.dist"));
        assert!(is_env_example("example.env"));
        assert!(!is_env_example(".env.production"));
    }
}
