//! Finds paths and scripts mentioned in hand-written text that no longer exist.

use std::collections::{BTreeMap, BTreeSet};

use ignore::gitignore::Gitignore;
use serde_json::Value;

use super::instructions::{GEMINI, scope};
use super::score::Loss;
use super::{Finding, Kind, Level, without};
use crate::output::CLAUDE;
use crate::scan::{Repo, SKIPPED, ancestors, is_safe, is_task_name, join, language};

/// Files that are not source code but are worth mentioning by path.
const EXTENSIONS: &[&str] = &[
    "bat", "cfg", "conf", "csproj", "csv", "env", "gradle", "graphql", "ini", "json", "jsonc",
    "lock", "md", "mdc", "mdx", "mk", "prisma", "proto", "ps1", "rst", "sln", "slnx", "svg", "tf",
    "toml", "txt", "xml", "yaml", "yml",
];
/// Usual output directories. They are normally in .gitignore, but not always.
const GENERATED: &[&str] = &["build", "coverage", "logs", "out", "tmp"];
/// `feat/` or `fix/` is more often the start of a branch name than a directory.
const BRANCH_PREFIXES: &[&str] = &[
    "bugfix", "chore", "ci", "docs", "feat", "feature", "fix", "hotfix", "perf", "refactor",
    "release", "style", "test",
];
const SHELLS: &[&str] = &["bash", "console", "sh", "shell", "shell-session", "zsh"];
const INTERPRETERS: &[&str] = &[
    "bash", "bun", "node", "php", "python", "python3", "ruby", "sh", "tsx", "zsh",
];

pub fn check(repo: &Repo, scripts: &Scripts, file: &str, text: &str) -> Vec<Finding> {
    let (own_dir, name) = file.rsplit_once('/').unwrap_or(("", file));
    let dir = scope(file);
    let mut findings = Vec::new();
    let mut seen = BTreeSet::new();
    let mut fence: Option<Fence> = None;
    for (index, line) in without_comments(text).lines().enumerate() {
        let mut problems = Vec::new();
        if let Some(open) = &fence {
            if open.closes(line) {
                fence = None;
            } else if open.shell {
                problems = commands(repo, scripts, dir, line);
            }
        } else if let Some(open) = Fence::open(line) {
            fence = Some(open);
        } else {
            let (spans, rest) = code_spans(line);
            problems.extend(
                links(&rest)
                    .iter()
                    .filter_map(|link| broken_link(repo, &[own_dir, ""], link)),
            );
            if matches!(name, CLAUDE | GEMINI) {
                problems
                    .extend(imports(&rest).filter_map(|path| broken_link(repo, &[own_dir], path)));
            }
            // "Middleware is no longer in `app/Http/Kernel.php`" is right about a missing file.
            if !says_it_is_gone(line) {
                for span in spans {
                    problems.extend(commands(repo, scripts, dir, span));
                }
            }
        }
        for (level, kind, message) in problems {
            if seen.insert((index, message.clone())) {
                let finding = Finding::new(level, kind, message).at(file, Some(index + 1));
                findings.push(match level {
                    Level::Error => finding.costs(Loss::Instructions),
                    Level::Suggestion => finding,
                });
            }
        }
    }
    findings
}

fn says_it_is_gone(line: &str) -> bool {
    let line = line.to_lowercase();
    [
        "no longer",
        "does not exist",
        "doesn't exist",
        "do not exist",
        "don't exist",
    ]
    .iter()
    .any(|words| line.contains(words))
}

type Problem = (Level, Kind, String);

pub struct Fence {
    marker: char,
    length: usize,
    pub shell: bool,
}

impl Fence {
    pub fn open(line: &str) -> Option<Self> {
        let line = line.trim_start();
        let marker = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
        let info = line.trim_start_matches(marker);
        let length = line.len() - info.len();
        // "```code```" on one line is a code span.
        if length < 3 || (marker == '`' && info.contains('`')) {
            return None;
        }
        let language = info.split_whitespace().next().unwrap_or_default();
        Some(Self {
            marker,
            length,
            shell: SHELLS.contains(&language),
        })
    }

    pub fn closes(&self, line: &str) -> bool {
        let line = line.trim();
        line.len() >= self.length && line.chars().all(|c| c == self.marker)
    }
}

pub fn without_comments(text: &str) -> String {
    let mut text = text.to_owned();
    while let Some(start) = text.find("<!--")
        && let Some(length) = text[start..].find("-->")
    {
        text = without(&text, start..start + length + 3);
    }
    text
}

/// The code spans of a line, and the line without them.
pub fn code_spans(line: &str) -> (Vec<&str>, String) {
    let mut spans = Vec::new();
    let mut rest = String::new();
    let mut left = line;
    while let Some(start) = left.find('`') {
        let after = left[start..].trim_start_matches('`');
        let ticks = &left[start..left.len() - after.len()];
        rest.push_str(&left[..start]);
        // The closing run must have the same length, so `` a`b `` is one span.
        let end = after
            .match_indices(ticks)
            .map(|(at, _)| at)
            .find(|at| !after[..*at].ends_with('`') && !after[at + ticks.len()..].starts_with('`'));
        left = match end {
            Some(end) => {
                spans.push(after[..end].trim());
                &after[end + ticks.len()..]
            }
            None => after,
        };
    }
    rest.push_str(left);
    (spans, rest)
}

/// Targets of `[text](target "title")` and `[label]: target`.
fn links(line: &str) -> Vec<String> {
    let mut targets = Vec::new();
    for (at, _) in line.match_indices("](") {
        let after = &line[at + 2..];
        let mut depth = 0;
        let end = after.find(|c| {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            depth < 0
        });
        if let Some(end) = end {
            targets.push(&after[..end]);
        }
    }
    if let Some(label) = line.trim_start().strip_prefix('[')
        && !label.starts_with('^')
        && let Some((name, target)) = label.split_once("]:")
        && !name.contains(']')
    {
        targets.push(target);
    }
    targets
        .into_iter()
        .filter_map(|target| {
            let target = target.trim();
            match target.strip_prefix('<') {
                Some(quoted) => quoted.split('>').next(),
                None => target.split_whitespace().next(),
            }
        })
        .map(str::to_owned)
        .collect()
}

/// Files that CLAUDE.md or GEMINI.md includes with `@docs/style.md`.
fn imports(line: &str) -> impl Iterator<Item = &str> {
    line.split_whitespace().filter_map(|word| {
        let path = word
            .strip_prefix('@')?
            .trim_end_matches(['.', ',', ';', ':', ')']);
        (!path.contains(['@', '~']) && !path.starts_with('/') && has_known_extension(path))
            .then_some(path)
    })
}

/// A link is relative to the directory of its file, but agents also follow one that is relative
/// to the root, so it only has to exist in one of `dirs`.
fn broken_link(repo: &Repo, dirs: &[&str], target: impl AsRef<str>) -> Option<Problem> {
    let target = target.as_ref();
    // Cursor writes links from the root, as in `mdc:src/main.rs`.
    let (dirs, target) = match target.strip_prefix("mdc:") {
        Some(path) => (&[""][..], path),
        None => (dirs, target),
    };
    let path = target.split(['#', '?']).next()?;
    // A colon means a scheme, such as `https:` or `mailto:`.
    if path.is_empty() || path.contains(':') || path.starts_with("//") {
        return None;
    }
    let path = decode(path)?;
    // In the instructions of a documentation site, `/guides/start` is a page of the site.
    let nested = dirs.iter().any(|dir| !dir.is_empty());
    if nested && path.starts_with('/') && !has_known_extension(&path) {
        return None;
    }
    // One that leaves the repository cannot be checked.
    let paths = dirs.iter().map(|dir| normalize(&join(dir, &path)));
    let paths = paths.collect::<Option<Vec<_>>>()?;
    if paths
        .iter()
        .any(|path| !is_safe(path) || exists(repo, path) || is_ignored(repo, path))
    {
        return None;
    }
    let path = paths.first()?;
    Some((
        Level::Error,
        Kind::MissingPath,
        format!("`{path}` does not exist"),
    ))
}

/// Undoes `%20` and the like.
fn decode(path: &str) -> Option<String> {
    let mut bytes = Vec::new();
    let mut parts = path.split('%');
    bytes.extend(parts.next()?.bytes());
    for part in parts {
        bytes.push(u8::from_str_radix(part.get(..2)?, 16).ok()?);
        bytes.extend(part[2..].bytes());
    }
    String::from_utf8(bytes).ok()
}

/// Resolves `.` and `..`. A path that leaves the repository cannot be checked.
fn normalize(path: &str) -> Option<String> {
    let mut parts = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// Looks at the disk too, because the scan leaves out links.
fn exists(repo: &Repo, path: &str) -> bool {
    repo.files.contains(path) || repo.root.join(path).symlink_metadata().is_ok()
}

/// Whether .gitignore covers the path: it exists for some people and not for others.
pub fn is_ignored(repo: &Repo, path: &str) -> bool {
    for dir in ancestors(path) {
        if !repo.has(dir, ".gitignore") {
            continue;
        }
        let (rules, _) = Gitignore::new(repo.root.join(join(dir, ".gitignore")));
        let inside = path[dir.len()..].trim_start_matches('/');
        // Rules such as `cache/` only match directories, and a missing path can be either.
        for is_dir in [true, false] {
            let found = rules.matched_path_or_any_parents(inside, is_dir);
            if found.is_ignore() {
                return true;
            }
            if found.is_whitelist() {
                return false;
            }
        }
    }
    false
}

/// Problems in a path or a shell command line.
fn commands(repo: &Repo, scripts: &Scripts, dir: &str, line: &str) -> Vec<Problem> {
    let line = line.trim().trim_start_matches("$ ");
    if !line.contains(char::is_whitespace) {
        return broken_path(repo, dir, line).into_iter().collect();
    }
    line.split([';', '|', '&'])
        .filter_map(|command| {
            let mut words = command
                .split_whitespace()
                .skip_while(|word| word.contains('=')); // `CI=1 npm run test`
            let program = words.next()?;
            let argument = words.next()?;
            if INTERPRETERS.contains(&program) && argument.contains('/') {
                return broken_path(repo, dir, argument);
            }
            if program.contains('/') {
                return broken_path(repo, dir, program);
            }
            scripts.problem(dir, program, argument, words.next())
        })
        .collect()
}

fn has_known_extension(path: &str) -> bool {
    path.rsplit('/')
        .next()
        .and_then(|name| name.rsplit_once('.'))
        .is_some_and(|(_, extension)| {
            language(extension).is_some() || EXTENSIONS.contains(&extension)
        })
}

/// A path in code is only a guess: it can also be a branch, a package, a route or an example.
fn broken_path(repo: &Repo, dir: &str, text: &str) -> Option<Problem> {
    let text = without_line_number(text);
    let allowed = |c: char| c.is_alphanumeric() || "._-/+()[]@".contains(c);
    if !text.contains('/')
        || !text.chars().all(allowed)
        || text.starts_with(['/', '@'])
        || text.ends_with(')')
        || text.contains("...")
    {
        return None;
    }
    let path = if text.starts_with("../") {
        normalize(&join(dir, text))?
    } else {
        normalize(text)?
    };
    let parts: Vec<_> = path.split('/').collect();
    let first = parts[0];
    let nested = parts.len() > 1;
    if GENERATED.contains(&first)
        || parts
            .iter()
            .any(|part| SKIPPED.contains(part) || part.contains(".local") || is_placeholder(part))
        || resolves(repo, &path)
        || exists(repo, &join(dir, &path))
        || is_ignored(repo, &path)
        || is_ignored(repo, &join(dir, &path))
    {
        return None;
    }

    let in_known_directory = nested && (exists(repo, first) || exists(repo, &join(dir, first)));
    // `example.com/page.html`
    if nested && !in_known_directory && first.trim_start_matches('.').contains('.') {
        return None;
    }
    let is_directory = text.ends_with('/');
    if is_directory && !nested && BRANCH_PREFIXES.contains(&first) {
        return None;
    }
    let looks_like_path = is_directory || has_known_extension(&path);
    let level = match (looks_like_path, in_known_directory) {
        (true, true) => Level::Error,
        (false, false) if !text.starts_with("./") => return None,
        _ => Level::Suggestion,
    };
    let slash = if is_directory { "/" } else { "" };
    let verb = if level == Level::Error {
        "does not exist"
    } else {
        "looks like a path that does not exist"
    };
    Some((level, Kind::MissingPath, format!("`{path}{slash}` {verb}")))
}

/// `src/main.rs:42`, `src/main.rs:4-9` and `src/main.rs#L42` are `src/main.rs`.
fn without_line_number(text: &str) -> &str {
    let text = text.split('#').next().unwrap_or(text);
    match text.split_once(':') {
        Some((path, line))
            if line
                .chars()
                .all(|c| c.is_ascii_digit() || matches!(c, ':' | '-')) =>
        {
            path
        }
        _ => text,
    }
}

/// Names that stand for any other, as in `src/components/MyComponent.tsx`.
fn is_placeholder(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or(part).to_lowercase();
    matches!(
        stem.as_str(),
        "foo" | "bar" | "baz" | "example" | "name" | "xxx"
    ) || stem.contains("yyyy")
        || ["my-", "my_", "mycomponent", "your", "nnn"]
            .iter()
            .any(|prefix| stem.starts_with(prefix))
}

/// Text about one package of a monorepo often gives paths relative to that package.
fn resolves(repo: &Repo, path: &str) -> bool {
    exists(repo, path)
        || repo.files.iter().any(|file| {
            file.match_indices(path).any(|(at, _)| {
                let end = at + path.len();
                (at == 0 || file[..at].ends_with('/'))
                    && (end == file.len() || file[end..].starts_with('/'))
            })
        })
}

/// The names that can be run, by the directory that defines them. `None` when a file has parts
/// that only the tool itself can resolve, so a name cannot be called missing.
type Names = Option<BTreeMap<String, BTreeSet<String>>>;

pub struct Scripts {
    node: Names,
    composer: Names,
    make: Names,
    just: Names,
}

impl Scripts {
    pub fn read(repo: &Repo) -> Self {
        let collect = |names: &[&str], parse: fn(&str) -> Option<BTreeSet<String>>| {
            let mut all: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
            for file in &repo.files {
                let (dir, name) = file.rsplit_once('/').unwrap_or(("", file));
                if names.contains(&name) {
                    let found = parse(&repo.read("", file)?)?;
                    all.entry(dir.to_owned()).or_default().extend(found);
                }
            }
            Some(all)
        };
        Self {
            node: collect(&["package.json"], json_scripts),
            composer: collect(&["composer.json"], json_scripts),
            make: collect(&["Makefile", "makefile", "GNUmakefile"], make_targets),
            just: collect(&["justfile", "Justfile", ".justfile"], just_recipes),
        }
    }

    /// Whether any package.json has the script.
    pub fn in_node(&self, name: &str) -> bool {
        self.node
            .iter()
            .flat_map(BTreeMap::values)
            .any(|names| names.contains(name))
    }

    /// `dir` is the directory that the text is about.
    fn problem(
        &self,
        dir: &str,
        program: &str,
        first: &str,
        second: Option<&str>,
    ) -> Option<Problem> {
        let runs = matches!(first, "run" | "run-script");
        let (known, name, place) = match program {
            "npm" | "pnpm" if first == "test" => (&self.node, first, "package.json"),
            "npm" | "pnpm" | "yarn" | "bun" if runs => (&self.node, second?, "package.json"),
            "composer" if runs => (&self.composer, second?, "composer.json"),
            "make" => (&self.make, first, "Makefile"),
            "just" => (&self.just, first, "justfile"),
            _ => return None,
        };
        let known = known.as_ref()?;
        // `npm run env` is built in, and `bun run` also takes files.
        if !is_task_name(name)
            || (program == "npm" && name == "env")
            || (program == "bun" && name.contains('.'))
        {
            return None;
        }
        let mut places = known
            .iter()
            .filter(|(_, names)| names.contains(name))
            .map(|(place, _)| place)
            .peekable();
        if places.peek().is_some() {
            // The text can be about the directory, one inside it or one that contains it.
            let near = places.any(|place| is_inside(place, dir) || is_inside(dir, place));
            return (!near).then(|| {
                let message = format!("only the {place} of another directory defines `{name}`");
                (Level::Suggestion, Kind::ScriptInOtherDirectory, message)
            });
        }
        // These two also run the programs that dependencies install.
        let level = if matches!(program, "yarn" | "bun") {
            Level::Suggestion
        } else {
            Level::Error
        };
        Some((
            level,
            Kind::MissingScript,
            format!("no {place} defines `{name}`"),
        ))
    }
}

fn is_inside(path: &str, dir: &str) -> bool {
    dir.is_empty()
        || path
            .strip_prefix(dir)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn json_scripts(text: &str) -> Option<BTreeSet<String>> {
    let manifest: Value = serde_json::from_str(text).ok()?;
    let scripts = manifest.get("scripts").and_then(Value::as_object);
    Some(
        scripts
            .into_iter()
            .flatten()
            .map(|(name, _)| name.to_owned())
            .collect(),
    )
}

fn make_targets(text: &str) -> Option<BTreeSet<String>> {
    let mut targets = BTreeSet::new();
    for line in text.lines().filter(|line| !line.starts_with(['\t', '#'])) {
        let line = line.trim_start();
        let word = line.split_whitespace().next();
        if matches!(word, Some("include" | "-include" | "sinclude")) || line.contains("$(eval") {
            return None;
        }
        let Some((names, rest)) = line.split_once(':') else {
            continue;
        };
        if names.contains('=') || rest.trim_start_matches(':').starts_with('=') {
            continue;
        }
        if names.contains(['$', '%']) {
            return None;
        }
        targets.extend(names.split_whitespace().map(str::to_owned));
    }
    Some(targets)
}

fn just_recipes(text: &str) -> Option<BTreeSet<String>> {
    let mut recipes = BTreeSet::new();
    for line in text.lines() {
        if line.starts_with(|c: char| c.is_whitespace() || c == '#') {
            continue;
        }
        let mut words = line.trim_start_matches('@').split_whitespace();
        let Some(word) = words.next() else {
            continue;
        };
        match word {
            "import" | "import?" | "mod" | "mod?" => return None,
            "alias" => recipes.extend(words.next().map(str::to_owned)),
            _ if line.contains(':') => {
                recipes.insert(word.split(':').next().unwrap_or(word).to_owned());
            }
            _ => {}
        }
    }
    Some(recipes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_code_from_text() {
        let (spans, rest) = code_spans("run `a b` or ``c`d`` in [`x`](y) and ` alone");
        assert_eq!(spans, ["a b", "c`d", "x"]);
        assert_eq!(rest, "run  or  in [](y) and  alone");
    }

    #[test]
    fn finds_link_targets() {
        assert_eq!(links("[a](b.md) ![c](<d e.md> \"t\")"), ["b.md", "d e.md"]);
        assert_eq!(links("[a](b(1).md \"title\")"), ["b(1).md"]);
        assert_eq!(links("[a]: b.md"), ["b.md"]);
        assert!(links("[^1]: a note").is_empty());
    }

    #[test]
    fn normalizes_paths() {
        assert_eq!(normalize("./a/../b/").as_deref(), Some("b"));
        assert_eq!(normalize("../a"), None);
        assert_eq!(decode("a%20b").as_deref(), Some("a b"));
        assert_eq!(decode("a%zz"), None);
        assert_eq!(decode("a%é"), None);
    }

    #[test]
    fn reads_make_targets() {
        let targets = make_targets("A := 1\nB = x:y\n.PHONY: test\ntest lint: build\n\tx: y\n");
        let names: Vec<_> = targets.unwrap().into_iter().collect();
        assert_eq!(names, [".PHONY", "lint", "test"]);
        assert!(make_targets("include common.mk\n").is_none());
        assert!(make_targets("%.o: %.c\n").is_none());
    }

    #[test]
    fn reads_just_recipes() {
        let recipes = just_recipes("v := '1'\nalias t := test\n@test *args:\n  x\nlint: test\n");
        let recipes = recipes.unwrap();
        assert!(
            ["t", "test", "lint"]
                .iter()
                .all(|name| recipes.contains(*name))
        );
        assert!(just_recipes("mod infra\n").is_none());
    }
}
