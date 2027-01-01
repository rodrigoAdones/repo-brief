//! Compares the environment variables that the code reads with `.env.example`.
//!
//! It reads text, not syntax trees, so when in doubt it stays silent.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use super::references::is_ignored;
use super::{Finding, Kind, Level};
use crate::scan::{Brief, Repo, ancestors, is_sample, language};

const EXAMPLE: &str = ".env.example";
/// Variables shown for each `.env.example`.
const MAX_VARIABLES: usize = 10;

/// How each language reads a variable, up to its name. Those that end in `(` or `[` take
/// the name in quotes; without them, it is a constant or a parameter.
const READS: &[&str] = &[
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
    // Laravel, Prisma and django-environ, and plain PHP.
    "env(",
    "getenv(",
];
/// Set by the system, the tools, the host or the CI service, not by the person.
const SYSTEM_VARIABLES: &[&str] = &[
    "APPDATA",
    "BASE_URL",
    "CI",
    "COMSPEC",
    "DEV",
    "EDITOR",
    "HOME",
    "HOSTNAME",
    "HTTPS_PROXY",
    "HTTP_PROXY",
    "LANG",
    "LD_LIBRARY_PATH",
    "LOCALAPPDATA",
    "MODE",
    "NEXT_PHASE",
    "NEXT_RUNTIME",
    "NODE_ENV",
    "NO_COLOR",
    "NO_PROXY",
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
    "VERCEL",
];
const SYSTEM_PREFIXES: &[&str] = &["GITHUB_", "NEXT_PUBLIC_VERCEL_", "VERCEL_", "XDG_"];
/// Optional variables that the `config` directory of a new Laravel project reads and its
/// `.env.example` does not mention, in versions 8 to 13.
const LARAVEL_VARIABLES: &[&str] = &[
    "ABLY_KEY",
    "ASSET_URL",
    "AWS_ENDPOINT",
    "AWS_URL",
    "CACHE_STORAGE_DISK",
    "DATABASE_URL",
    "DB_CACHE_CONNECTION",
    "DB_CACHE_LOCK_CONNECTION",
    "DB_CACHE_LOCK_TABLE",
    "DB_QUEUE_CONNECTION",
    "DB_URL",
    "DYNAMODB_ENDPOINT",
    "LOG_SLACK_WEBHOOK_URL",
    "LOG_STDERR_FORMATTER",
    "MAILGUN_DOMAIN",
    "MAILGUN_SECRET",
    "MAIL_EHLO_DOMAIN",
    "MAIL_LOG_CHANNEL",
    "MAIL_URL",
    "MEMCACHED_PASSWORD",
    "MEMCACHED_PERSISTENT_ID",
    "MEMCACHED_USERNAME",
    "MYSQL_ATTR_SSL_CA",
    "MYSQL_ATTR_SSL_VERIFY_SERVER_CERT",
    "PAPERTRAIL_PORT",
    "PAPERTRAIL_URL",
    "POSTMARK_API_KEY",
    "POSTMARK_MESSAGE_STREAM_ID",
    "POSTMARK_TOKEN",
    "REDIS_URL",
    "REDIS_USERNAME",
    "RESEND_API_KEY",
    "RESEND_KEY",
    "SESSION_CONNECTION",
    "SESSION_DOMAIN",
    "SESSION_SECURE_COOKIE",
    "SESSION_STORE",
    "SLACK_BOT_USER_DEFAULT_CHANNEL",
    "SLACK_BOT_USER_OAUTH_TOKEN",
    "SQS_SUFFIX",
];
/// Extensions of the files in which `READS` finds variables.
const LANGUAGES: &[&str] = &[
    "cjs", "cs", "cts", "go", "java", "js", "jsx", "kt", "mjs", "mts", "php", "prisma", "py", "rs",
    "svelte", "ts", "tsx", "vue",
];

/// Whether variables can be found in the code of a language.
pub fn reads(name: &str) -> bool {
    LANGUAGES
        .iter()
        .any(|extension| language(extension) == Some(name))
}

/// Whether people here create a `.env`, which ignoring it shows, without an example to copy.
/// That alone is not a gap, because many programs read only optional variables.
pub fn lacks_example(repo: &Repo) -> bool {
    is_ignored(repo, ".env")
        && !repo.files.iter().any(|file| is_example(file))
        && !has_unscanned_example(repo)
}

/// Suggests the file when there is none.
pub fn missing_example(repo: &Repo) -> Option<String> {
    if !lacks_example(repo) {
        return None;
    }
    repo.files.iter().find_map(|file| {
        let text = product_code(repo, file)?;
        let variable = uses(&text).into_iter().find(|variable| !variable.is_set)?;
        Some(format!(
            "`{file}` reads the environment variable `{}`, but there is no \
             `.env.example`; add one with the names of the variables and no secrets",
            variable.name
        ))
    })
}

/// Variables that the code needs and the `.env.example` that covers it does not mention.
pub fn undocumented(repo: &Repo, brief: &Brief) -> Vec<Finding> {
    if brief.projects.is_empty() {
        return Vec::new();
    }
    // The nearest one above a file covers it. Those of samples and tests cover nothing else.
    let mut examples: BTreeMap<&str, &str> = BTreeMap::new();
    let mut mentioned = BTreeSet::new();
    let scanned = repo.files.iter().map(String::as_str);
    let unscanned = has_unscanned_example(repo).then_some(EXAMPLE);
    for file in scanned.filter(|file| is_env_file(file)).chain(unscanned) {
        let is_example = is_example(file) && is_product_code(file);
        let text = match unscanned == Some(file) {
            true => fs::read_to_string(repo.root.join(file)).ok(),
            false => repo.read("", file),
        };
        let Some(text) = text else {
            if is_example {
                // Not UTF-8. Without its names, every variable would look new.
                return Vec::new();
            }
            continue;
        };
        // A name in a comment, such as `# API_KEY=`, is documented too.
        mentioned.extend(
            text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .filter(|word| is_name(word))
                .map(str::to_owned),
        );
        if is_example {
            let nearest = examples.entry(parent(file)).or_insert(file);
            // Next to it there can be others, such as `.env.test.example`.
            if file.ends_with(EXAMPLE) {
                *nearest = file;
            }
        }
    }
    if examples.is_empty() {
        return Vec::new();
    }

    let mut optional = BTreeSet::new();
    let mut needed: BTreeMap<&str, BTreeMap<String, String>> = BTreeMap::new();
    for file in &repo.files {
        let Some(example) = ancestors(file).find_map(|dir| examples.get(dir)) else {
            continue;
        };
        let Some(text) = product_code(repo, file) else {
            continue;
        };
        let is_laravel_config = file.ends_with(".php") && parent(file).ends_with("config");
        for variable in uses(&text) {
            if mentioned.contains(variable.name)
                || (is_laravel_config && LARAVEL_VARIABLES.contains(&variable.name))
            {
                continue;
            }
            // One place with a default shows that the program works without the variable.
            if variable.is_optional || variable.is_set {
                optional.insert(variable.name.to_owned());
                continue;
            }
            needed
                .entry(example)
                .or_default()
                .entry(variable.name.to_owned())
                .or_insert_with(|| {
                    let line = text[..variable.at].matches('\n').count() + 1;
                    // The path comes from the repository and ends up in a terminal.
                    let file: String = file.chars().filter(|c| !c.is_control()).collect();
                    format!("{file}:{line}")
                });
        }
    }

    needed
        .into_iter()
        .filter_map(|(example, mut variables)| {
            variables.retain(|name, _| !optional.contains(name));
            let count = variables.len();
            if count == 0 {
                return None;
            }
            let example: String = example.chars().filter(|c| !c.is_control()).collect();
            let mut finding = Finding::new(
                Level::Suggestion,
                Kind::UndocumentedVariables,
                format!(
                    "the code reads {count} environment variable{} that `{example}` does not \
                     mention; add the name{0}, without secrets",
                    if count == 1 { "" } else { "s" },
                ),
            );
            finding.details = variables
                .iter()
                .take(MAX_VARIABLES)
                .map(|(name, place)| format!("{name} in {place}"))
                .collect();
            if count > MAX_VARIABLES {
                let more = count - MAX_VARIABLES;
                finding.details.push(format!("and {more} more"));
            }
            Some(finding)
        })
        .collect()
}

/// The scan leaves out what .gitignore covers, and `.env*`, which Next.js puts there, also
/// covers a committed example.
fn has_unscanned_example(repo: &Repo) -> bool {
    !repo.has("", EXAMPLE) && repo.root.join(EXAMPLE).is_file()
}

fn parent(file: &str) -> &str {
    file.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// Any committed file with variables, such as `.env.development`, which Vite and Next.js load.
fn is_env_file(file: &str) -> bool {
    let name = file.rsplit('/').next().unwrap_or(file).to_lowercase();
    name.starts_with(".env") || is_example(file)
}

fn is_example(file: &str) -> bool {
    let name = file.rsplit('/').next().unwrap_or(file).to_lowercase();
    // Symfony commits `.env` itself, with harmless defaults.
    name == ".env"
        || (name.split('.').any(|part| part == "env")
            && ["example", "sample", "template", "dist"]
                .iter()
                .any(|word| name.contains(word)))
}

/// The text of a source file, without what is there only to test it.
fn product_code(repo: &Repo, file: &str) -> Option<String> {
    let (stem, extension) = file.rsplit_once('.')?;
    if !LANGUAGES.contains(&extension) || !is_product_code(stem) {
        return None;
    }
    let mut text = repo.read("", file)?;
    // Rust keeps unit tests in the same file, after the code.
    if let Some(at) = text.find("#[cfg(test)]") {
        text.truncate(at);
    }
    Some(text)
}

/// Tests, scripts and tool settings read variables that nobody has to set up.
fn is_product_code(path: &str) -> bool {
    let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
    dir.split('/').all(|part| {
        !part.starts_with('.')
            && !is_sample(part)
            && !matches!(
                part,
                "test" | "tests" | "__tests__" | "__mocks__" | "e2e" | "scripts"
            )
    }) && !is_sample(name)
        && !matches!(name, "test" | "tests" | "e2e" | "scripts" | "conftest")
        && !name.starts_with("test_")
        && ![".test", ".spec", ".config", "_test"]
            .iter()
            .any(|suffix| name.ends_with(suffix))
}

#[derive(Debug, PartialEq)]
struct Use<'a> {
    name: &'a str,
    at: usize,
    /// The code has a default, or only compares the value, as in `=== "true"`.
    is_optional: bool,
    /// The code gives it a value instead of reading it.
    is_set: bool,
}

/// The uses of variables that a person may have to set, in order.
fn uses(text: &str) -> Vec<Use<'_>> {
    let mut found: Vec<_> = READS
        .iter()
        .flat_map(|read| {
            text.match_indices(read)
                .filter_map(move |(at, _)| parse_use(text, at, read))
        })
        .chain(destructured(text))
        .filter(|variable| {
            !SYSTEM_VARIABLES.contains(&variable.name)
                && !SYSTEM_PREFIXES
                    .iter()
                    .any(|prefix| variable.name.starts_with(prefix))
                && !is_comment(text, variable.at)
        })
        .collect();
    found.sort_by_key(|variable| variable.at);
    found
}

fn parse_use<'a>(text: &'a str, at: usize, read: &str) -> Option<Use<'a>> {
    let before = &text[..at];
    // `config.env(` and `$env(` are something else, and `getenv(` is not `env(`.
    if before.ends_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '$'))
        || (matches!(read, "env(" | "getenv(") && before.ends_with(['.', '>', ':']))
    {
        return None;
    }
    let rest = &text[at + read.len()..];
    let (name, after) = if read.ends_with('.') {
        name(rest)?
    } else {
        let rest = rest.trim_start();
        let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let (name, after) = name(&rest[1..])?;
        (name, after.strip_prefix(quote)?)
    };
    let after = after.trim_start();
    // The second argument is the default, as in `env('PORT', 3000)`.
    let argument = after.strip_prefix(',').map(str::trim_start);
    // Skips what closes the read itself, as in `getenv("A")`.
    let after = match read.ends_with('.') {
        true => after,
        false => after.strip_prefix([')', ']']).unwrap_or(after).trim_start(),
    };
    let is_set = after
        .strip_prefix('=')
        .is_some_and(|value| !value.starts_with(['=', '>']));
    Some(Use {
        name,
        at,
        is_optional: match argument {
            // Here an empty text is on purpose. After `||`, it is often only to please a type
            // checker.
            Some(value) => is_default(value) || value.starts_with(['"', '\'']),
            None => is_optional(before, after),
        },
        is_set,
    })
}

/// `const { API_KEY, PORT = 3000 } = process.env`.
fn destructured(text: &str) -> Vec<Use<'_>> {
    ["process.env", "import.meta.env"]
        .iter()
        .flat_map(|object| text.match_indices(object))
        .filter(|(at, object)| {
            !text[at + object.len()..]
                .starts_with(|c: char| c.is_alphanumeric() || ".[_".contains(c))
        })
        .filter_map(|(at, _)| {
            let before = text[..at].trim_end().strip_suffix('=')?.trim_end();
            let names = before.strip_suffix('}')?;
            let start = names.rfind('{')? + 1;
            Some((start, &names[start..]))
        })
        .flat_map(|(start, names)| {
            names.split_inclusive(',').scan(start, |next, part| {
                let at = *next + part.len() - part.trim_start().len();
                *next += part.len();
                Some((at, part.trim()))
            })
        })
        .filter_map(|(at, part)| {
            let (name, after) = name(part)?;
            Some(Use {
                name,
                at,
                is_optional: after
                    .split_once('=')
                    .is_some_and(|(_, value)| is_default(value)),
                is_set: false,
            })
        })
        .collect()
}

/// Splits a whole name, such as `API_KEY`, from what follows it.
fn name(text: &str) -> Option<(&str, &str)> {
    let end = text
        .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .unwrap_or(text.len());
    let (name, after) = text.split_at(end);
    is_name(name).then_some((name, after))
}

/// A name that ends in `_` is the start of one that the code completes.
fn is_name(word: &str) -> bool {
    word.len() > 1
        && word.starts_with(|c: char| c.is_ascii_uppercase())
        && !word.ends_with('_')
        && !word.contains(|c: char| c.is_ascii_lowercase())
}

/// Whether the program has something to do without the variable.
fn is_optional(before: &str, after: &str) -> bool {
    // `!!process.env.DEBUG` only asks whether it is there.
    if before.ends_with("!!") {
        return true;
    }
    // In `if (!process.env.A || !process.env.B)`, the `||` is not a default.
    if before.ends_with('!') {
        return false;
    }
    if before.ends_with("if let Ok(")
        || before
            .rsplit('\n')
            .next()
            .is_some_and(|line| line.contains("if let Ok("))
    {
        return true;
    }
    // `if (process.env.DEBUG)` and Python's `if os.getenv("DEBUG"):`.
    let line = before.rsplit('\n').next().unwrap_or_default().trim_start();
    if matches!(line, "if (" | "if " | "} else if (" | "elif ") && after.starts_with([')', ':']) {
        return true;
    }
    // Also through a conversion, as in `Number(process.env.PORT) || 3000`.
    let after = after.trim_start_matches(|c: char| matches!(c, ')' | ']') || c.is_whitespace());
    if [".unwrap_or", ".ok()", ".is_ok", ".orElse(", "&&", "!="]
        .iter()
        .any(|text| after.starts_with(text))
    {
        return true;
    }
    if let Some(value) = ["||", "??", "?:", "or ", "===", "=="]
        .iter()
        .find_map(|operator| after.strip_prefix(operator))
    {
        return is_default(value);
    }
    // A condition, as in `process.env.DEBUG ? a : b`, but not `process.env.HOSTS?.split()`
    // nor the `?` of Rust.
    after
        .strip_prefix('?')
        .is_some_and(|rest| rest.starts_with(char::is_whitespace))
}

/// An empty value or an error is what happens when the variable is missing, not a default.
fn is_default(value: &str) -> bool {
    let value = value.trim_start();
    let value = value.strip_prefix("default=").unwrap_or(value);
    !value.is_empty()
        && ![
            "\"\"",
            "''",
            "``",
            ")",
            "None",
            "nil",
            "null",
            "undefined",
            "throw",
            "error(",
        ]
        .iter()
        .any(|empty| value.starts_with(empty))
}

fn is_comment(text: &str, at: usize) -> bool {
    let line = text[..at].rsplit('\n').next().unwrap_or_default();
    line.trim_start().starts_with(['/', '#', '*'])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn needed(text: &str) -> Vec<&str> {
        uses(text)
            .into_iter()
            .filter(|variable| !variable.is_optional && !variable.is_set)
            .map(|variable| variable.name)
            .collect()
    }

    #[test]
    fn finds_variables_in_each_language() {
        for text in [
            "const a = process.env.API_KEY!",
            "process.env['API_KEY']",
            "import.meta.env.API_KEY",
            "k = os.environ[\"API_KEY\"]",
            "os.environ.get(\n    \"API_KEY\"\n)",
            "os.getenv('API_KEY')",
            "std::env::var(\"API_KEY\")?",
            "key := os.Getenv(\"API_KEY\")",
            "System.getenv(\"API_KEY\")",
            "Environment.GetEnvironmentVariable(\"API_KEY\")",
            "'key' => env('API_KEY'), 'port' => 1",
            "[env('API_KEY')]",
            "url = env(\"API_KEY\")",
            "const { API_KEY } = process.env;",
            "const { API_KEY: key, PORT = 3000 } = process.env;",
        ] {
            assert_eq!(needed(text), ["API_KEY"], "{text}");
        }
    }

    #[test]
    fn ignores_what_is_not_a_variable_to_set() {
        for text in [
            "process.env.NODE_ENV",
            "process.env.npm_x",
            "process.env.VERCEL_URL",
            "// process.env.API_KEY",
            "os.getenv(API_KEY)",
            "process.env[API_KEY]",
            "os.getenv(\"API_\" + name)",
            "config.env('API_KEY')",
            "process.env.API_KEY = 'x'",
            "os.environ[\"API_KEY\"] = key",
        ] {
            assert_eq!(needed(text), [""; 0], "{text}");
        }
    }

    #[test]
    fn a_default_makes_a_variable_optional() {
        for text in [
            "env('A_B', 'x')",
            "env('A_B', '')",
            "if (process.env.A_B) {",
            "if os.getenv(\"A_B\"):",
            "process.env.A_B !== undefined",
            "!!process.env.A_B",
            "os.getenv(\"A_B\", \"x\")",
            "process.env.A_B || 'x'",
            "process.env.A_B\n  ?? 'x'",
            "Number(process.env.A_B) || 3000",
            "process.env.A_B === 'true'",
            "process.env.A_B ? 1 : 2",
            "env::var(\"A_B\").unwrap_or_default()",
            "if let Ok(value) = env::var(\"A_B\") {",
            "Environment.GetEnvironmentVariable(\"A_B\") ?? \"x\"",
        ] {
            assert_eq!(needed(text), [""; 0], "{text}");
        }
        for text in [
            "env('A_B', null)",
            "os.getenv(\"A_B\", default=None)",
            "process.env.A_B || ''",
            "process.env.A_B ?? throw new Error()",
            "if (!process.env.A_B || x) throw new Error()",
            "if os.Getenv(\"A_B\") == \"\" {",
            "process.env.A_B?.split(',')",
        ] {
            assert_eq!(needed(text), ["A_B"], "{text}");
        }
    }

    #[test]
    fn recognizes_env_examples() {
        assert!(is_example("apps/web/.env.local.example"));
        assert!(is_example(".env.dist"));
        assert!(is_example("example.env"));
        assert!(!is_example(".env.production"));
    }
}
