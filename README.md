# repo-brief

[![crates.io](https://img.shields.io/crates/v/repo-brief.svg)](https://crates.io/crates/repo-brief)
[![CI](https://github.com/rodrigoAdones/repo-brief/actions/workflows/ci.yml/badge.svg)](https://github.com/rodrigoAdones/repo-brief/actions/workflows/ci.yml)

Scan a repository and write the `AGENTS.md` that coding agents need. It works offline, uses no AI and never runs anything from the repository, so the same files always give the same result.

## Install

Versions since 0.3.0 include binaries that need nothing else installed. Pick yours:

| | File in the [latest release](https://github.com/rodrigoAdones/repo-brief/releases/latest) |
| --- | --- |
| macOS, Apple silicon | `repo-brief-aarch64-apple-darwin.tar.gz` |
| macOS, Intel | `repo-brief-x86_64-apple-darwin.tar.gz` |
| Linux, x64 | `repo-brief-x86_64-unknown-linux-musl.tar.gz` |
| Linux, ARM64 | `repo-brief-aarch64-unknown-linux-musl.tar.gz` |
| Windows, x64 | `repo-brief-x86_64-pc-windows-msvc.zip` |
| Windows, ARM64 | `repo-brief-aarch64-pc-windows-msvc.zip` |

On macOS and Linux, put the name of your file in the first line:

```sh
file=repo-brief-aarch64-apple-darwin.tar.gz
mkdir -p ~/.local/bin
curl -fsSL "https://github.com/rodrigoAdones/repo-brief/releases/latest/download/$file" | tar -xz -C ~/.local/bin repo-brief
```

On Windows, in PowerShell:

```powershell
$file = "repo-brief-x86_64-pc-windows-msvc.zip"
Invoke-WebRequest "https://github.com/rodrigoAdones/repo-brief/releases/latest/download/$file" -OutFile "$env:TEMP\$file"
Expand-Archive "$env:TEMP\$file" "$HOME\.local\bin" -Force
```

If the terminal does not find `repo-brief`, add that `.local/bin` directory to your `PATH`. The binaries are not signed by Apple or Microsoft, so a file downloaded with the browser may be blocked; the commands above avoid that on macOS. To check that a file was built by this repository, run `gh attestation verify <file> --repo rodrigoAdones/repo-brief`.

With Rust 1.88 or later, you can build it instead:

```sh
cargo install repo-brief --locked
```

Run the same commands to update. Changes are listed in the [changelog](CHANGELOG.md).

## Use

```sh
repo-brief                # scan the current directory and write AGENTS.md
repo-brief path/to/repo   # scan another directory
repo-brief --claude       # also make CLAUDE.md import AGENTS.md
repo-brief --dry-run      # print the result without writing it
```

Run it again whenever the repository changes. Only the text between the `repo-brief:start` and `repo-brief:end` markers is replaced, so write your own notes outside them.

If you already have an `AGENTS.md`, repo-brief leaves it alone and stops. Use `--append` to add the generated block at the end of it.

### Check in CI

```sh
repo-brief check
```

This writes nothing. It prints what it finds and exits with 1 if there are errors:

```text
AGENTS.md: error: the generated block is out of date; run `repo-brief` to update it
    - - Test: `npm run test`
    + - Test: `npm run test:unit`
AGENTS.md:31: error: `src/auth/login.ts` does not exist
suggestion: no linter found; add a `lint` script to `package.json`, for example with ESLint
2 errors, 1 suggestion
score: 75/100 (-15 linter, -10 errors in the instructions)
```

- **Errors** are an `AGENTS.md` that is missing or out of date, and links, paths in code format and scripts, such as `npm run e2e`, that no longer exist. It reads the text you wrote in `AGENTS.md` and `CLAUDE.md`, in any directory, and in `GEMINI.md`, `.github/copilot-instructions.md`, `.cursorrules` and `.cursor/rules/`. Invisible characters that can hide an instruction from the people who review those files are errors too.
- **Suggestions** never fail. They are mentions that may not be paths, commands of another package manager, such as `npm install` in a project that uses pnpm, invisible characters that often arrive by copy and paste, and what the repository lacks: tests, a command to run them, linter, CI, lockfile, language version or `.env.example`. They say when an `AGENTS.md` is longer than what Codex reads, 32 KiB by default, and when CI does not run the tests or the linter on pull requests, and also list the environment variables that the code needs and `.env.example` does not mention.

The **score** says how ready the repository is for an agent. It starts at 100 and loses points when these are missing: tests (25), `AGENTS.md` (20), linter (15), CI (15), lockfile (5), language version (5) and `.env.example` (5). Errors in the instructions cost 10. A test command without any test does not count. [The scope](docs/v1-scope.md#how-the-score-works) explains the details.

When `check` cannot look at something in a language of the repository, it takes no points and says so in a line after the score, such as `not measured: tests (C++), linter (C++)`.

The score alone never fails. To require a minimum, use `--min-score`:

```sh
repo-brief check --min-score 80
```

To fail only when a pull request lowers the score, whatever it is, [compare with the base branch](#compare-with-the-base-branch).

If it reports a path that you mention on purpose, such as a deleted file, write it without code format.

In GitHub Actions, pin the version, because a newer one can generate a different block or score:

```yaml
- name: Check AGENTS.md
  run: |
    curl -fsSL https://github.com/rodrigoAdones/repo-brief/releases/download/v0.6.0/repo-brief-x86_64-unknown-linux-musl.tar.gz | tar -xz -C "$RUNNER_TEMP" repo-brief
    "$RUNNER_TEMP/repo-brief" check
```

Put it after `actions/checkout`. The file is for x64 Linux runners, such as `ubuntu-latest`. On macOS or ARM64 Linux, use the name of that file from [Install](#install).

To see each finding on its line of the pull request, instead of looking for it in the log, use version 0.5.0 or later and add `--format github`:

```sh
repo-brief check --format github
```

It prints [workflow commands](https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-commands), so it needs no app, token or network. Errors are shown as errors and suggestions as notices.

For scripts, dashboards and agents, use version 0.6.0 or later and add `--format json`. It prints one JSON object with the score and the findings, and [its format](docs/json-format.md) is documented:

```sh
repo-brief check --format json
```

The exit code is 2 when the check cannot run, for example because the markers are damaged.

#### Compare with the base branch

Version 0.6.0 and later have `--baseline`, which fails when the score is lower than in an earlier result of `--format json` and says why:

```text
the score fell from 90 to 75: -15 linter
```

In GitHub Actions, check the base branch first and then the pull request, in a workflow that runs on `pull_request`:

```yaml
- uses: actions/checkout@v7
  with:
    fetch-depth: 2 # the pull request and its base
- name: Check AGENTS.md and the score
  run: |
    curl -fsSL https://github.com/rodrigoAdones/repo-brief/releases/download/v0.6.0/repo-brief-x86_64-unknown-linux-musl.tar.gz | tar -xz -C "$RUNNER_TEMP" repo-brief
    git worktree add "$RUNNER_TEMP/base" HEAD^1
    # 1 means that the base has errors, and its score is still valid.
    "$RUNNER_TEMP/repo-brief" check "$RUNNER_TEMP/base" --format json > "$RUNNER_TEMP/base.json" || [ $? -eq 1 ]
    "$RUNNER_TEMP/repo-brief" check --baseline "$RUNNER_TEMP/base.json"
```

Errors still fail, also those that the base already had. Both checks must use the same version of repo-brief. [The scope](docs/v1-scope.md#how---baseline-works) explains the details.

### CLAUDE.md

Claude Code 2.1.277 and later reads `AGENTS.md` when there is no `CLAUDE.md`, so most repositories don't need `--claude`. Use it when you already have a `CLAUDE.md`, which hides `AGENTS.md` by default, or when someone on the team has an older version. It adds one line, `@AGENTS.md`, and keeps the rest of the file.

## What it detects

| | Commands from |
| --- | --- |
| Rust | `Cargo.toml`, workspaces, clippy and rustfmt when CI or a config file uses them |
| Node.js | `package.json` scripts, with npm, pnpm, yarn or bun, and gulp |
| Python | `pyproject.toml`, `requirements.txt`, uv, Poetry, PDM, pytest, ruff, flake8, black, mypy, pyright, and the main script of small projects |
| PHP | `composer.json` scripts, Laravel, Symfony, PHPUnit, Pest, Pint, PHP CS Fixer, PHP_CodeSniffer, PHPStan |
| Go | `go.mod`, golangci-lint |
| Java and Kotlin | Gradle or Maven, with their wrappers |
| C#, F# and Visual Basic | Solutions and projects, `dotnet format`, CSharpier, and MSBuild for .NET Framework |
| Any | `Makefile` and `justfile` targets |
| CI | Tests, linters, formatters and type checkers that GitHub Actions, GitLab CI or CircleCI run and the files above do not declare. This is also how it finds the commands of Ruby, Swift, Elixir, Dart, Scala and Deno |

It also lists languages, frameworks such as Next.js, Laravel or ASP.NET Core, versions, top-level directories, CI files and the main documents. Files in `.gitignore` are skipped.

## Feedback

[Open an issue](https://github.com/rodrigoAdones/repo-brief/issues/new/choose) if a command is wrong or missing, or to suggest a language or tool. repo-brief collects no usage data, so issues are how we learn about problems. Report vulnerabilities [in private](https://github.com/rodrigoAdones/repo-brief/security/advisories/new).

## Development

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt
```

[CONTRIBUTING.md](CONTRIBUTING.md) explains how to propose a change. The scope is in [docs/v1-scope.md](docs/v1-scope.md), and the steps to publish a version are in [docs/releasing.md](docs/releasing.md).

## License

[MIT](LICENSE)
