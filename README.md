# repo-brief

[![crates.io](https://img.shields.io/crates/v/repo-brief.svg)](https://crates.io/crates/repo-brief)
[![CI](https://github.com/rodrigoAdones/repo-brief/actions/workflows/ci.yml/badge.svg)](https://github.com/rodrigoAdones/repo-brief/actions/workflows/ci.yml)

Scan a repository and write the `AGENTS.md` that coding agents need. It works offline, uses no AI and never runs anything from the repository, so the same files always give the same result.

## Install

You need Rust 1.88 or later.

```sh
cargo install repo-brief --locked
```

Run the same command to update. Changes are listed in the [changelog](CHANGELOG.md).

## Use

```sh
repo-brief                # scan the current directory and write AGENTS.md
repo-brief path/to/repo   # scan another directory
repo-brief --claude       # also make CLAUDE.md import AGENTS.md
repo-brief --dry-run      # print the result without writing it
```

Run it again whenever the repository changes. Only the text between the `repo-brief:start` and `repo-brief:end` markers is replaced, so write your own notes outside them.

If you already have an `AGENTS.md`, repo-brief leaves it alone and stops. Use `--append` to add the generated block at the end of it.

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

It also lists languages, frameworks such as Next.js, Laravel or ASP.NET Core, versions, top-level directories, CI files and the main documents. Files in `.gitignore` are skipped.

## Feedback

[Open an issue](https://github.com/rodrigoAdones/repo-brief/issues/new/choose) if a command is wrong or missing, or to suggest a language or tool. repo-brief collects no usage data, so issues are how we learn about problems. Report vulnerabilities [in private](https://github.com/rodrigoAdones/repo-brief/security/advisories/new).

## Development

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt
```

[CONTRIBUTING.md](CONTRIBUTING.md) explains how to propose a change. The scope of the first version is in [docs/v1-scope.md](docs/v1-scope.md), and the steps to publish a version are in [docs/releasing.md](docs/releasing.md).

## License

[MIT](LICENSE)
