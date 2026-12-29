//! Finds the scripts that publish, whatever their name says.
//!
//! An agent runs what `AGENTS.md` calls "Build", so a script that also pushes an image or
//! deploys a site must not be there. The text of the scripts is only read, never run. When it
//! is not clear, the script counts as one that publishes: a missing command costs less than
//! an unexpected release.

use std::collections::{BTreeMap, BTreeSet};

use super::Purpose;

/// Deeper quotes than `sh -c "sh -c '...'"` are not worth reading.
const MAX_DEPTH: usize = 3;

/// Programs that run the script or the tool named after them.
const LAUNCHERS: &[&str] = &[
    "bun",
    "bundle",
    "bunx",
    "command",
    "composer",
    "cross-env",
    "dotenv",
    "dotenvx",
    "env",
    "exec",
    "just",
    "make",
    "npm",
    "npm-run-all",
    "npx",
    "php",
    "pipenv",
    "pnpm",
    "pnpx",
    "poetry",
    "python",
    "python3",
    "run-p",
    "run-s",
    "sudo",
    "time",
    "uv",
    "yarn",
];

/// Programs whose arguments are text, files or test names: `jest push` publishes nothing.
const LOCAL: &[&str] = &[
    "ava", "biome", "black", "cat", "cd", "cp", "cypress", "echo", "eslint", "find", "flake8",
    "grep", "jest", "ls", "mkdir", "mocha", "mv", "mypy", "oxlint", "pest", "phpcs", "phpstan",
    "phpunit", "prettier", "printf", "pytest", "rimraf", "rm", "rspec", "ruff", "test", "touch",
    "tsc", "vitest",
];

/// Options followed by a name or a file, which can be anything.
const NAMING_OPTIONS: &[&str] = &[
    "-C", "-F", "-f", "-o", "-t", "--config", "--file", "--filter", "--mode", "--output", "--tag",
    "--target",
];

/// The scripts of one manifest, and which of them publish.
pub struct Tasks {
    publishing: BTreeSet<String>,
}

impl Tasks {
    /// Takes each script with its text. `runners` are the programs that run these scripts, so
    /// `npm run push` leads to the script `push` in package.json but not in a Makefile.
    pub fn new(texts: &BTreeMap<String, String>, runners: &[&str]) -> Self {
        let mut publishing = BTreeSet::new();
        let mut callers: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (name, text) in texts {
            let mut reader = Reader {
                texts,
                runners,
                calls: BTreeSet::new(),
            };
            if reader.publishes(text, 0) {
                publishing.insert(name.clone());
            }
            for called in reader.calls {
                callers.entry(called).or_default().push(name);
            }
        }
        // Whoever calls a script that publishes, publishes too.
        let mut pending: Vec<_> = publishing.iter().cloned().collect();
        while let Some(name) = pending.pop() {
            for caller in callers.get(name.as_str()).into_iter().flatten() {
                if publishing.insert((*caller).to_owned()) {
                    pending.push((*caller).to_owned());
                }
            }
        }
        Self { publishing }
    }

    pub fn publishes(&self, name: &str) -> bool {
        self.publishing.contains(name)
    }

    /// The purpose of a script, or `None` if there is none or if it publishes.
    pub fn purpose(&self, name: &str) -> Option<Purpose> {
        let purpose = Purpose::from_task(name)?;
        let checks = matches!(
            purpose,
            Purpose::Test | Purpose::Lint | Purpose::Format | Purpose::Typecheck
        );
        // `test:push` tests something called push, but `build:push` builds and pushes.
        let named_so = !checks && (says_publish(name) || name.split(SEPARATORS).any(is_upload));
        (!named_so && !self.publishes(name)).then_some(purpose)
    }
}

/// Reads the text of one script.
struct Reader<'a> {
    texts: &'a BTreeMap<String, String>,
    runners: &'a [&'a str],
    /// The other scripts that it runs.
    calls: BTreeSet<&'a str>,
}

impl Reader<'_> {
    fn publishes(&mut self, text: &str, depth: usize) -> bool {
        // Every command is read, even after finding one, to collect all the calls.
        let mut found = false;
        for words in commands(text) {
            found |= self.command(words, depth);
        }
        found
    }

    fn command(&mut self, mut words: Vec<String>, depth: usize) -> bool {
        if words.iter().any(|word| word == "--dry-run") {
            return false;
        }
        let mut runs_names = false;
        while let Some(word) = words.first() {
            let program = base(word).to_owned();
            if is_assignment(word) {
                words.remove(0);
                continue;
            }
            let runs_scripts = self.runners.contains(&program.as_str());
            if !runs_scripts && !LAUNCHERS.contains(&program.as_str()) {
                break;
            }
            runs_names |= matches!(program.as_str(), "just" | "make" | "npm-run-all");
            if program == "node" {
                // Only `node --run name` runs a script; the rest are files.
                let Some(at) = words.iter().position(|word| word == "--run") else {
                    break;
                };
                words.drain(..=at);
            } else {
                words.remove(0);
            }
            let start = words.iter().position(|word| {
                !word.starts_with('-') && !matches!(word.as_str(), "run" | "run-script" | "exec")
            });
            // `npm publish` is not the script `publish`, but `npm run publish` is.
            let own = start == Some(0)
                && matches!(program.as_str(), "bun" | "npm" | "pnpm" | "yarn")
                && words[0] == "publish";
            if own {
                return true;
            }
            words.drain(..start.unwrap_or(words.len()));
            if matches!(
                words.first().map(String::as_str),
                Some("add" | "ci" | "i" | "install")
            ) {
                return false;
            }
            if runs_scripts {
                words.retain(|word| !self.call(word));
            }
        }

        let Some(program) = words.first().map(|word| base(word)) else {
            return false;
        };
        if LOCAL.contains(&program) {
            return false;
        }
        let quoted: Vec<_> = words
            .iter()
            .filter(|word| depth < MAX_DEPTH && word.contains(char::is_whitespace))
            .cloned()
            .collect();
        let mut found = says_publish(program)
            || (runs_names && words.iter().any(|word| says_publish(word)))
            || is_publishing_tool(program, &words[1..])
            || has_publishing_word(&words);
        for text in quoted {
            found |= self.publishes(&text, depth + 1);
        }
        found
    }

    /// Notes a call to another script, as in `npm run name` or `run-s build:*`.
    fn call(&mut self, word: &str) -> bool {
        let word = word.strip_prefix("npm:").unwrap_or(word);
        if let Some((name, _)) = self.texts.get_key_value(word) {
            self.calls.insert(name);
            return true;
        }
        let Some((prefix, _)) = word.split_once('*') else {
            return false;
        };
        let names = self.texts.keys().filter(|name| name.starts_with(prefix));
        let before = self.calls.len();
        self.calls.extend(names.map(String::as_str));
        self.calls.len() > before
    }
}

/// Tools that publish without a word such as `push` or `deploy`.
fn is_publishing_tool(program: &str, args: &[String]) -> bool {
    let has = |arg: &str| args.iter().any(|word| word == arg);
    let mut plain = args
        .iter()
        .map(String::as_str)
        .filter(|word| !word.starts_with('-'));
    let first = plain.next();
    let second = plain.next();
    match program {
        "gh-pages" | "np" | "release-it" | "semantic-release" | "ssh" | "surge" => true,
        "vercel" => first.is_none(),
        "goreleaser" => first == Some("release") && !has("--snapshot"),
        "cargo" | "nx" => first == Some("release"),
        "eas" => matches!(first, Some("submit" | "update")),
        "gh" => first == Some("release") && matches!(second, Some("create" | "edit")),
        "gcloud" => first == Some("builds") && second == Some("submit"),
        "helm" => matches!(first, Some("install" | "upgrade")),
        "kubectl" | "terraform" | "tofu" => first == Some("apply"),
        "pulumi" => first == Some("up"),
        // Without the option they do not publish, or only do it in CI.
        "electron-builder" => args.iter().enumerate().any(|(at, word)| {
            let value = match word.split_once('=') {
                Some(("--publish" | "-p", value)) => Some(value),
                None if matches!(word.as_str(), "--publish" | "-p") => {
                    args.get(at + 1).map(String::as_str)
                }
                _ => return false,
            };
            value != Some("never")
        }),
        "aws" | "gsutil" | "rsync" | "scp" => {
            let is_remote = |word: &str| word.contains(':');
            let mut paths = args
                .iter()
                .map(String::as_str)
                .filter(|word| !word.starts_with('-'))
                .skip_while(|word| matches!(*word, "s3" | "cp" | "mv" | "rsync" | "sync"));
            // From here to there. The other way around it is a download.
            paths.next().is_some_and(|from| !is_remote(from)) && paths.any(is_remote)
        }
        _ => false,
    }
}

fn has_publishing_word(words: &[String]) -> bool {
    let has = |name: &str| words.iter().any(|word| base(word) == name);
    // These write files in the project.
    let publishes_locally = has("artisan") || (has("dotnet") && !has("nuget"));
    // These update the schema of the development database.
    let pushes_schema = has("drizzle-kit") || has("prisma");
    // `go build push.go` only compiles, and `deploy.ts check` only looks.
    let runs_files = !words
        .iter()
        .any(|word| matches!(word.as_str(), "check" | "--check"))
        && (!has("go") || has("run"));
    words.iter().enumerate().any(|(at, word)| {
        if word.starts_with('-') {
            return matches!(word.as_str(), "--deploy" | "--push" | "--push=true");
        }
        if word.contains("push=true") || (word.contains("type=registry") && !word.contains("ref="))
        {
            return true; // An output of `docker buildx build`.
        }
        let previous = at.checked_sub(1).map(|at| words[at].as_str());
        if previous.is_some_and(|word| word == "stash" || NAMING_OPTIONS.contains(&word)) {
            return false;
        }
        // `web:deploy` in Nx or `:lib:publish` in Gradle.
        let named = word.split(':').any(|part| match part {
            "publish" => !publishes_locally,
            "push" => !pushes_schema,
            "deploy" => true,
            part => is_upload(part),
        });
        named || (runs_files && is_publishing_file(word))
    })
}

/// A program of the repository such as `scripts/docker-push.sh` or `./cmd/deploy`.
fn is_publishing_file(word: &str) -> bool {
    let name = base(word);
    let extension = name.rsplit_once('.').map(|(_, extension)| extension);
    let is_script = matches!(
        extension,
        Some("cjs" | "js" | "mjs" | "mts" | "php" | "ps1" | "py" | "rb" | "sh" | "ts")
    );
    let is_program = extension.is_none() && name.len() < word.len();
    let is_test = name.split(SEPARATORS).any(|p| matches!(p, "spec" | "test"));
    (is_script || is_program) && !is_test && says_publish(name)
}

const SEPARATORS: [char; 4] = [':', '-', '_', '.'];

/// Whether one part of a name is a word such as `push`. `release` is not one of them, because
/// it is also a kind of build.
fn says_publish(name: &str) -> bool {
    name.split(SEPARATORS)
        .any(|part| matches!(part, "deploy" | "publish" | "push"))
}

/// Weaker than the others: `upload-server.js` can be a server.
fn is_upload(part: &str) -> bool {
    part == "upload"
}

pub fn base(word: &str) -> &str {
    word.rsplit(['/', '\\']).next().unwrap_or(word)
}

pub fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

/// The words of each simple command. This is not a shell: a variable such as `$(DOCKER)`
/// becomes its name in lowercase, which is usually the program that it holds.
pub fn commands(text: &str) -> Vec<Vec<String>> {
    let mut commands = vec![Vec::new()];
    let mut word: Option<String> = None;
    let mut quote = None;
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let after = &rest[c.len_utf8()..];
        if c == '$'
            && let Some((name, after)) = variable(after)
        {
            word.get_or_insert_default().push_str(&name);
            rest = after;
            continue;
        }
        rest = after;
        match c {
            '\\' if rest.starts_with(['\n', '\r']) => {
                rest = rest.trim_start_matches('\r');
                rest = rest.strip_prefix('\n').unwrap_or(rest);
            }
            '\\' if rest.starts_with(['"', '\'']) => {
                word.get_or_insert_default().push_str(&rest[..1]);
                rest = &rest[1..];
            }
            _ if quote == Some(c) => quote = None,
            _ if quote.is_some() => word.get_or_insert_default().push(c),
            '"' | '\'' => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            '#' if word.is_none() => {
                rest = rest.find('\n').map_or("", |end| &rest[end..]);
            }
            _ if c.is_whitespace() || ";&|()`".contains(c) => {
                let last = commands.last_mut().expect("never empty");
                last.extend(word.take());
                if !last.is_empty() && (c == '\n' || !c.is_whitespace()) {
                    commands.push(Vec::new());
                }
            }
            _ => word.get_or_insert_default().push(c),
        }
    }
    commands.last_mut().expect("never empty").extend(word);
    commands.retain(|words| !words.is_empty());
    commands
}

/// The name in `(NAME)` or `{NAME}`, and what follows.
fn variable(text: &str) -> Option<(String, &str)> {
    let close = match text.chars().next()? {
        '(' => ')',
        '{' => '}',
        _ => return None,
    };
    let (name, after) = text[1..].split_once(close)?;
    let is_name = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    is_name.then(|| (name.to_ascii_lowercase(), after))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn publishing(scripts: &[(&str, &str)]) -> Vec<String> {
        let texts = scripts
            .iter()
            .map(|(name, text)| ((*name).to_owned(), (*text).to_owned()))
            .collect();
        let runners = ["npm", "yarn", "pnpm", "node", "run-s", "concurrently"];
        Tasks::new(&texts, &runners)
            .publishing
            .into_iter()
            .collect()
    }

    #[test]
    fn finds_what_publishes() {
        for text in [
            "docker buildx build -t me/app:1 . --push",
            "docker buildx build --output type=registry .",
            "docker build -t app . && docker push app",
            "docker build -t app . \\\n  && docker --context x push app",
            "$(DOCKER) push $(IMAGE)",
            "npm publish",
            "yarn npm publish",
            "pnpm -r publish --access public",
            "npm run deploy",
            "cross-env CI=1 npx -y wrangler pages deploy dist",
            "vite build && vercel --prod",
            "pnpm exec gh-pages -d dist",
            "electron-builder --publish always",
            "electron-builder -p=onTag",
            "goreleaser release --clean",
            "poetry publish --build",
            "uv publish",
            "python -m twine upload dist/*",
            "dotnet nuget push app.nupkg",
            "mvn clean deploy",
            "./gradlew :lib:publish",
            "nx run web:deploy",
            "aws s3 sync dist s3://site --delete",
            "rsync -az dist/ me@host:/srv",
            "terraform apply -auto-approve",
            "bash scripts/docker-push.sh",
            "./deploy.sh",
            "go run ./cmd/deploy",
            "make push-image",
            "sh -c \"docker push app\"",
            "concurrently \"vite build\" \"docker push app\"",
            "git push --tags",
        ] {
            assert_eq!(publishing(&[("build", text)]), ["build"], "{text}");
        }
    }

    #[test]
    fn keeps_what_stays_local() {
        for text in [
            "vite build --mode deploy",
            "docker build -f docker/deploy.dockerfile -t deploy .",
            "docker buildx build --cache-from type=registry,ref=me/app .",
            "docker run --publish 80:80 app",
            "wrangler deploy --dry-run",
            "electron-builder --publish never",
            "goreleaser release --snapshot",
            "dotnet publish -c Release",
            "php artisan vendor:publish",
            "prisma generate && prisma db push && next build",
            "vercel build",
            "aws s3 cp s3://data/sample.json fixtures/",
            "cargo build --release",
            "jest push",
            "python -m pytest -k \"push or deploy\"",
            "node --test test/push.test.js",
            "echo \"now run npm publish\"",
            "npm install gh-pages",
            "tsc # then docker push",
            "node server/upload-server.js",
            "cross-env GOOS=linux go build -o ./build/kuma-push kuma-push.go",
            "node tools/deploy-packages.ts check",
            "",
        ] {
            assert!(publishing(&[("build", text)]).is_empty(), "{text}");
        }
    }

    #[test]
    fn follows_the_calls_between_scripts() {
        let image = ("image", "docker push app");
        for text in [
            "vite build && npm run image",
            "yarn image",
            "node --run image",
            "run-s compile im*",
            "concurrently npm:image",
            "concurrently \"npm run image\"",
        ] {
            assert_eq!(
                publishing(&[("build", text), image]),
                ["build", "image"],
                "{text}"
            );
        }
        // The name is not enough when the script is there to be read.
        let push = ("push", "drizzle-kit push");
        assert!(publishing(&[("setup", "npm run push"), push]).is_empty());
        assert!(publishing(&[("a", "npm run b"), ("b", "npm run a")]).is_empty());
    }

    #[test]
    fn the_name_counts_except_in_checks() {
        let tasks = Tasks::new(&BTreeMap::new(), &[]);
        assert_eq!(tasks.purpose("build"), Some(Purpose::Build));
        assert_eq!(tasks.purpose("build-release"), Some(Purpose::Build));
        assert_eq!(tasks.purpose("build_and_push"), None);
        assert_eq!(tasks.purpose("build:deploy"), None);
        assert_eq!(tasks.purpose("test:push"), Some(Purpose::Test));
    }
}
