//! Finds out whether CI can be running the tests and the linter on pull requests.
//!
//! The question is the opposite of the one in `ci`, which lists a command only when all of it
//! is known. Here a check is missing only when everything that CI runs is known, so anything
//! that cannot be followed, such as `./build.sh`, counts as if it ran both.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::publish::{base, commands, is_assignment};
use super::{Purpose, Repo, ci, node, php, tasks, yaml};

const BOTH: [Purpose; 2] = [Purpose::Test, Purpose::Lint];

/// Far above any real command.
const MAX_WORDS: usize = 1_000;

/// Services whose files do not count as CI in the rest of the scan, but can check changes.
const OTHER_SERVICES: &[&str] = &[
    ".buildkite/",
    ".cirrus.yml",
    ".semaphore/",
    ".teamcity/",
    ".woodpecker",
    "buildspec.yml",
    "cloudbuild.yaml",
];

/// Words before a command, which do not change what it checks.
const PREFIXES: &[&str] = &[
    "!",
    "command",
    "cross-env",
    "do",
    "elif",
    "else",
    "env",
    "exec",
    "if",
    "sudo",
    "then",
    "time",
    "until",
    "while",
    "xvfb-run",
    "{",
];

/// Programs that test nothing, whatever their arguments are.
const HARMLESS: &[&str] = &[
    "[",
    "[[",
    "}",
    "apt",
    "apt-get",
    "aws",
    "az",
    "brew",
    "cat",
    "cd",
    "chmod",
    "choco",
    "cp",
    "corepack",
    "curl",
    "cut",
    "date",
    "done",
    "echo",
    "esac",
    "esbuild",
    "exit",
    "export",
    "false",
    "fi",
    "flyctl",
    "for",
    "gcloud",
    "gh",
    "gh-pages",
    "git",
    "gofmt",
    "grep",
    "gsutil",
    "gzip",
    "head",
    "helm",
    "jq",
    "kubectl",
    "ln",
    "ls",
    "mkdir",
    "mv",
    "netlify",
    "nvm",
    "pip",
    "pip3",
    "popd",
    "printf",
    "pushd",
    "pwd",
    "rimraf",
    "rm",
    "rollup",
    "rsync",
    "rustup",
    "scp",
    "sed",
    "sentry-cli",
    "set",
    "shopt",
    "sleep",
    "sort",
    "ssh",
    "surge",
    "tail",
    "tar",
    "tee",
    "terraform",
    "test",
    "touch",
    "tr",
    "true",
    "tsc",
    "tsup",
    "twine",
    "unset",
    "unzip",
    "vercel",
    "vue-tsc",
    "wc",
    "webpack",
    "wget",
    "wrangler",
    "zip",
];

/// Programs that test nothing with these subcommands.
const HARMLESS_SUBCOMMANDS: &[(&str, &[&str])] = &[
    (
        "artisan",
        &["config:cache", "db:seed", "key:generate", "migrate"],
    ),
    ("astro", &["build", "sync"]),
    ("bundle", &["config", "install"]),
    (
        "cargo",
        &[
            "build", "check", "doc", "fetch", "install", "login", "metadata", "package", "publish",
            "update",
        ],
    ),
    ("coverage", &["combine", "html", "report", "xml"]),
    ("cypress", &["install"]),
    ("dart", &["compile", "pub"]),
    ("deno", &["cache", "install"]),
    ("docker", &["login", "logout", "pull", "push", "tag"]),
    (
        "dotnet",
        &["build", "nuget", "pack", "publish", "restore", "tool"],
    ),
    ("firebase", &["deploy"]),
    ("flutter", &["build", "config", "pub"]),
    ("gem", &["build", "install", "push"]),
    ("go", &["build", "env", "get", "install", "mod", "version"]),
    ("mix", &["compile", "deps.get", "local.hex", "local.rebar"]),
    ("ng", &["build"]),
    ("nuxt", &["build", "generate", "prepare"]),
    ("pdm", &["build", "install", "lock", "publish", "sync"]),
    ("pipenv", &["install", "lock", "sync"]),
    ("playwright", &["install", "install-deps"]),
    ("poetry", &["build", "config", "install", "lock", "publish"]),
    ("pre-commit", &["install"]),
    ("prisma", &["db", "generate", "migrate"]),
    ("svelte-kit", &["sync"]),
    ("swift", &["build", "package"]),
    (
        "uv",
        &["build", "lock", "pip", "publish", "python", "sync", "venv"],
    ),
    ("vite", &["build"]),
];

/// What the package managers do by themselves.
const MANAGER_SUBCOMMANDS: &[&str] = &[
    "add",
    "audit",
    "cache",
    "ci",
    "config",
    "dump-autoload",
    "global",
    "i",
    "install",
    "login",
    "pack",
    "publish",
    "require",
    "set",
    "store",
    "update",
    "validate",
    "version",
    "why",
];

/// The tests and the linter, unless it is certain that no pull request runs them.
pub fn possible_checks(repo: &Repo) -> BTreeSet<Purpose> {
    find(repo).unwrap_or_else(|| BTreeSet::from(BOTH))
}

/// `None` if something in CI cannot be followed.
fn find(repo: &Repo) -> Option<BTreeSet<Purpose>> {
    let elsewhere = |file: &String| OTHER_SERVICES.iter().any(|name| file.starts_with(name));
    if repo.files.iter().any(elsewhere) {
        return None;
    }
    let mut files = Vec::new();
    for file in ci::files(repo) {
        if !ci::is_workflow(&file)
            || ci::runs_on_pull_requests(&*yaml::parse(&repo.read("", &file)?).ok()?)
        {
            files.push(file);
        }
    }
    // The scan already warned about the files that it could not parse.
    let scripts = ci::scripts(repo, &files, &mut Vec::new());
    let mut reader = Reader::new(repo);
    // pre-commit.ci runs the hooks without a workflow.
    let hooks = repo.read("", ".pre-commit-config.yaml");
    if hooks.is_some_and(|text| text.lines().any(|line| line.starts_with("ci:"))) {
        reader.found.insert(Purpose::Lint);
    }
    for script in &scripts.list {
        reader.text(&script.text, false);
    }
    reader.read();
    if scripts.incomplete {
        reader.found.extend(BOTH);
    }
    Some(reader.found)
}

/// Where a script is defined, by the program that runs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Source {
    Composer,
    Just,
    Make,
    Node,
}

struct Reader<'a> {
    repo: &'a Repo<'a>,
    /// The text of each script. In a monorepo, those with the same name go together, because
    /// it is not always clear which one CI runs.
    texts: BTreeMap<(Source, String), String>,
    followed: BTreeSet<(Source, String)>,
    /// Commands left to read. A list and not recursion, because a hostile repository can chain
    /// as many scripts as it wants. The mark tells those of a script from those of a CI file.
    pending: Vec<(Vec<String>, bool)>,
    found: BTreeSet<Purpose>,
}

impl<'a> Reader<'a> {
    fn new(repo: &'a Repo<'a>) -> Self {
        let mut texts: BTreeMap<_, String> = BTreeMap::new();
        for file in &repo.files {
            let json = |text: String| serde_json::from_str::<Value>(&text).unwrap_or_default();
            let read = || repo.read("", file);
            let (source, found) = match base(file) {
                "package.json" => (Source::Node, read().map(|t| node::texts(&json(t)))),
                "composer.json" => (Source::Composer, read().map(|t| php::texts(&json(t)))),
                "Makefile" | "makefile" => (Source::Make, read().map(|t| tasks::texts(&t, "make"))),
                "justfile" | "Justfile" => (Source::Just, read().map(|t| tasks::texts(&t, "just"))),
                _ => continue,
            };
            for (name, text) in found.into_iter().flatten() {
                let all = texts.entry((source, name)).or_default();
                all.push_str(&text);
                all.push('\n');
            }
        }
        Self {
            repo,
            texts,
            followed: BTreeSet::new(),
            pending: Vec::new(),
            found: BTreeSet::new(),
        }
    }

    fn text(&mut self, text: &str, inside: bool) {
        let commands = commands(text).into_iter();
        self.pending.extend(commands.map(|words| (words, inside)));
    }

    fn read(&mut self) {
        while let Some((words, inside)) = self.pending.pop() {
            if words.len() > MAX_WORDS {
                self.found.extend(BOTH);
                continue;
            }
            let words: Vec<_> = words.iter().map(String::as_str).collect();
            self.command(&words, inside);
        }
    }

    fn later(&mut self, words: &[&str], inside: bool) {
        let words = words.iter().map(|word| (*word).to_owned()).collect();
        self.pending.push((words, inside));
    }

    fn command(&mut self, words: &[&str], inside: bool) {
        let mut words = words;
        while let [first, rest @ ..] = words
            && (is_assignment(first) || PREFIXES.contains(first))
        {
            words = rest;
        }
        let [program, args @ ..] = words else {
            return;
        };
        let plain: Vec<_> = args
            .iter()
            .copied()
            .filter(|arg| !arg.starts_with('-') && !is_assignment(arg))
            .collect();
        match *program {
            "npm" | "pnpm" | "yarn" | "bun" => self.manager(Source::Node, words, &plain, inside),
            "composer" => self.manager(Source::Composer, words, &plain, inside),
            "node" if args.first() == Some(&"--run") => self.call(Source::Node, plain.first()),
            "npm-run-all" | "run-s" | "run-p" => {
                for name in &plain {
                    self.call(Source::Node, Some(name));
                }
            }
            "concurrently" => {
                for text in &plain {
                    match text.strip_prefix("npm:") {
                        Some(name) => self.call(Source::Node, Some(&name)),
                        None => self.text(text, inside),
                    }
                }
            }
            "make" => self.targets(Source::Make, args, &plain, inside),
            "just" => self.targets(Source::Just, args, &plain, inside),
            _ => self.tool(words),
        }
    }

    /// `npm run lint`, `yarn lint`, `pnpm exec eslint` or `composer install`.
    fn manager(&mut self, source: Source, words: &[&str], plain: &[&str], inside: bool) {
        let run = |word: &&str| matches!(*word, "run" | "run-script");
        if let Some(at) = plain.iter().position(run) {
            return self.call(source, plain.get(at + 1));
        }
        let Some(first) = plain.first() else {
            return; // `yarn` alone installs.
        };
        if matches!(*first, "exec" | "dlx" | "x") {
            let at = words.iter().position(|word| word == first).unwrap_or(0);
            let rest = &words[at + 1..];
            let options = rest.iter().take_while(|word| **word == "--").count();
            return self.later(&rest[options..], inside);
        }
        let name = if *first == "t" { "test" } else { first };
        // `yarn ci` can be a script, but `npm ci` is not.
        let runs_scripts = words[0] != "npm" || name == "test";
        if runs_scripts && (name == "test" || self.texts.contains_key(&(source, name.to_owned()))) {
            self.call(source, Some(&name));
        } else if !MANAGER_SUBCOMMANDS.contains(&name) {
            // `yarn eslint .`
            if words[0] == "npm" || source == Source::Composer || words[1] != name {
                self.found.extend(BOTH);
            } else {
                self.later(&words[1..], inside);
            }
        }
    }

    /// `make lint test`. The dependencies of a target are also written like that, and many of
    /// them are files.
    fn targets(&mut self, source: Source, args: &[&str], plain: &[&str], inside: bool) {
        let known: Vec<_> = plain
            .iter()
            .filter(|name| self.texts.contains_key(&(source, (**name).to_owned())))
            .collect();
        let elsewhere = args
            .iter()
            .any(|arg| arg.starts_with("-C") || arg.starts_with("-f"));
        if elsewhere || (known.is_empty() && !inside) {
            self.found.extend(BOTH);
        }
        for name in known {
            self.call(source, Some(name));
        }
    }

    /// Reads a script, or all of those in `lint:*`.
    fn call(&mut self, source: Source, name: Option<&&str>) {
        let Some(name) = name else {
            return; // `npm run` alone lists them.
        };
        self.found.extend(Purpose::from_task(name));
        let names: Vec<_> = match name.split_once('*') {
            Some((prefix, _)) => self
                .texts
                .keys()
                .filter(|(of, name)| *of == source && name.starts_with(prefix))
                .cloned()
                .collect(),
            None => vec![(source, (*name).to_owned())],
        };
        for key in names {
            let Some(text) = self.texts.get(&key).cloned() else {
                self.found.extend(BOTH);
                continue;
            };
            if self.followed.insert(key) {
                self.text(&text, true);
            }
        }
    }

    fn tool(&mut self, words: &[&str]) {
        let Some((_, program, args)) = ci::program(self.repo, "", words) else {
            self.found.extend(BOTH);
            return;
        };
        // `cargo +nightly clippy`
        let args = match args {
            [toolchain, rest @ ..] if program == "cargo" && toolchain.starts_with('+') => rest,
            _ => args,
        };
        let sub = args.first().copied().unwrap_or_default();
        let harmless = HARMLESS.contains(&program)
            || HARMLESS_SUBCOMMANDS
                .iter()
                .any(|(name, subs)| *name == program && subs.contains(&sub));
        match program {
            // Their other tasks, such as `build` or `package`, also run the checks.
            "gradle" | "gradlew" | "mvn" | "mvnw" => {
                let is_test = |arg: &&str| arg.rsplit(':').next() == Some("test");
                let mut tasks = args.iter().filter(|arg| !arg.starts_with('-')).peekable();
                if tasks.peek().is_some() && tasks.all(is_test) {
                    self.found.insert(Purpose::Test);
                } else {
                    self.found.extend(BOTH);
                }
            }
            // They run what their own files say.
            "tox" | "nox" => self.found.extend(BOTH),
            // Next.js 15 and earlier also run ESLint.
            "next" if sub == "build" => {
                self.found.insert(Purpose::Lint);
            }
            _ => match ci::classify(program, args) {
                Some((_, purpose)) => {
                    self.found.insert(purpose);
                }
                None if harmless => {}
                None => self.found.extend(BOTH),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Purpose::{Format, Lint, Test, Typecheck};

    /// What a line of a CI file may check, in a repository with these scripts.
    fn checks(line: &str) -> Vec<Purpose> {
        let scripts = [
            (Source::Node, "test", "vitest"),
            (Source::Node, "verify", "run-s lint:*"),
            (Source::Node, "lint:js", "eslint ."),
            (Source::Node, "build", "tsc -b && vite build"),
            (Source::Node, "release", "./release.sh"),
            (Source::Node, "loop", "npm run loop"),
            (Source::Composer, "qa", "composer run cs"),
            (Source::Composer, "cs", "phpcs"),
            (Source::Make, "all", "make deps src/main.c\ngo test ./..."),
            (Source::Make, "deps", "make \ngo mod download"),
        ];
        let repo = Repo {
            root: std::path::Path::new(""),
            files: BTreeSet::from(["gradlew".to_owned()]),
            ci_lines: Vec::new(),
        };
        let mut reader = Reader::new(&repo);
        for (source, name, text) in scripts {
            let key = (source, name.to_owned());
            reader.texts.insert(key, text.to_owned());
        }
        reader.text(line, false);
        reader.read();
        reader.found.into_iter().collect()
    }

    #[test]
    fn finds_what_a_command_checks() {
        for (line, expected) in [
            ("npm test", &[Test][..]),
            ("npm t -- --run", &[Test]),
            ("CI=1 yarn test --coverage", &[Test]),
            ("if [ -f a ]; then pnpm run test; fi", &[Test]),
            ("npm run verify", &[Lint]),
            ("bun verify", &[Lint]),
            ("composer qa", &[Lint]),
            ("make all", &[Test]),
            ("yarn eslint .", &[Lint]),
            ("pnpm exec eslint .", &[Lint]),
            ("npx concurrently x", &[Test, Lint]),
            ("concurrently npm:test 'eslint .'", &[Test, Lint]),
            ("cargo +nightly clippy", &[Lint]),
            ("cargo fmt --check", &[Format]),
            ("npx tsc --noEmit", &[Typecheck]),
            ("./gradlew :app:test --info", &[Test]),
            ("./gradlew build", &[Test, Lint]),
            ("mvn -B package", &[Test, Lint]),
            ("npx next build", &[Lint]),
        ] {
            assert_eq!(checks(line), expected, "{line}");
        }
    }

    #[test]
    fn knows_what_checks_nothing() {
        for line in [
            "npm ci",
            "yarn",
            "yarn install --immutable",
            "npm run build",
            "npm run loop",
            "make deps",
            "composer install --no-dev",
            "cd web && rm -rf dist # npm test",
            "docker login -u x",
            "cargo build --release",
            "aws s3 sync dist s3://site",
            "for x in a b; do echo $x; done",
        ] {
            let found = checks(line);
            assert!(found.iter().all(|p| !BOTH.contains(p)), "{line}: {found:?}");
        }
    }

    #[test]
    fn what_cannot_be_followed_may_check_everything() {
        for line in [
            "./build.sh",
            "bash ci/run.sh",
            "npm run release",
            "npm run missing",
            "npm run ${{ matrix.task }}",
            "make",
            "make -C web deps",
            "docker build .",
            "tox",
            "unknown-tool",
            "curl https://x.example/a | sh",
        ] {
            assert_eq!(checks(line), BOTH, "{line}");
        }
    }

    #[test]
    fn long_chains_do_not_exhaust_the_stack() {
        assert_eq!(checks(&"yarn ".repeat(100_000)), BOTH);
        assert_eq!(checks(&format!("{}eslint .", "yarn ".repeat(900))), [Lint]);
    }

    #[test]
    fn knows_which_workflows_check_pull_requests() {
        for (on, expected) in [
            ("pull_request", true),
            ("[push, pull_request]", true),
            ("{pull_request: {branches: [main]}}", true),
            ("push", true),
            ("{push: }", true),
            ("{push: {branches: ['**']}}", true),
            ("{push: {branches-ignore: [main]}}", true),
            ("{push: {branches: [main]}}", false),
            ("{push: {tags: ['v*']}}", false),
            ("{schedule: [{cron: x}], workflow_dispatch: }", false),
        ] {
            let workflow = yaml::parse(&format!("on: {on}\njobs: {{}}")).unwrap();
            assert_eq!(ci::runs_on_pull_requests(&workflow), expected, "{on}");
        }
    }
}
