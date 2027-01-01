# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.6.0] - 2027-01-01

### Added

- `repo-brief check --baseline base.json` fails when the score is lower than in an earlier result of `--format json`, and says what was lost. The README shows how to compare a pull request with its base branch in GitHub Actions. The JSON has a new key for this, `repo_brief_version`.
- `repo-brief check` says what the score takes for granted because it cannot look at it, such as `not measured: tests (C++), linter (C++)`. The points do not change.
- `repo-brief check` suggests the right package manager when the instructions use another one, such as `npm install` in a project with `pnpm-lock.yaml`. It compares npm, pnpm, Yarn and Bun, and the score does not change.
- `repo-brief check --format json` prints the score and the findings for scripts, dashboards and agents. Each kind of finding has a stable `id`. [The format](docs/json-format.md) says what can change between versions.
- `repo-brief check` suggests shortening an `AGENTS.md` that is longer than what Codex reads, 32 KiB by default or `project_doc_max_bytes` in `.codex/config.toml`. A nested file counts together with those of its parent directories. The score does not change.

## [0.5.0] - 2026-12-30

### Added

- `repo-brief check --format github` shows each finding on its line of the pull request, through the annotations of GitHub Actions. It needs no app, token or network.
- `repo-brief check` suggests running the tests and the linter in CI when no pull request does it, for example when the only workflow deploys. It says nothing if CI runs something that it cannot follow, and the score does not change.
- `repo-brief check` finds invisible characters in the instruction files. The ones that can hide an instruction, such as tag characters and direction overrides, are errors. Zero-width spaces and the like are suggestions. Emoji and languages that need such characters are accepted.

### Changed

- `repo-brief check` also reads the `AGENTS.md` and `CLAUDE.md` of other directories, `GEMINI.md`, `.github/copilot-instructions.md`, `.cursorrules` and `.cursor/rules/*.mdc`. Paths, links and scripts that do not exist are errors there too, so a repository that passes today can start to fail.
- The score says "errors in the instructions" instead of "outdated instructions", because it now includes invisible characters. It still costs 10 points.

### Security

- Directories and files with invisible characters in their name no longer reach `AGENTS.md`, where the name could hide an instruction.

## [0.4.0] - 2026-12-28

### Added

- `repo-brief check` ends with a readiness score from 0 to 100 and says what costs points. With `--min-score`, it also fails when the score is lower than the given one.
- `repo-brief check` suggests the environment variables that the code needs and `.env.example` does not mention. They do not change the score.

### Changed

- `repo-brief check` looks for the tests themselves, and not only for a command that runs them. A Rust, Go or Java project without tests now gets a suggestion.
- The suggestion to add `.env.example` no longer takes a constant, as in `os.getenv(NAME)`, for the name of a variable, and also looks at Prisma schemas.
- `repo-brief check` accepts PHPStan and Psalm as linters for PHP, a linter that is configured but has no script, and libraries that keep their lockfile in `.gitignore`.
- The tools in `vendor-bin/`, from composer-bin-plugin, are no longer listed as projects.

### Fixed

- Projects with more than 12 commands lost the last ones, often the linter and the type checker. Now each purpose keeps at least one. Their `AGENTS.md` needs an update.
- Scripts such as `js-lint`, `css-lint`, `eslint` and `phpcs` are recognized as linters.
- Workflows of Forgejo and Gitea are read, and Travis, AppVeyor and Drone count as CI.
- `repo-brief check` no longer reports a path as missing when the text says that it is gone, as the guidelines of Laravel Boost do.
- `repo-brief check` finds a committed `.env.example` that `.gitignore` also covers.
- Scripts that publish are no longer listed as a build, run or setup command because of their name. For example, `build-docker` is left out if it runs `docker buildx build --push`, directly or through another script. Some `AGENTS.md` files need an update.

## [0.3.0] - 2026-12-25

### Added

- Binaries for Linux, macOS and Windows, on x64 and ARM64, in each GitHub release. Installing no longer requires Rust.
- Test, lint, format and type check commands that only CI declares, read from GitHub Actions, GitLab CI and CircleCI, with the directory where they run. This also gives commands to Ruby, Swift, Elixir, Dart, Scala and Deno projects. Commands from manifests and scripts still win.

### Security

- Names, versions and paths of the repository are listed only when they look like one. Before, a hostile repository could put a sentence in their place.
- The `cargo clippy` command of CI is copied only when all of its options are known. Before, a hostile repository could put its own text after it. Otherwise, `cargo clippy` is listed without them.

## [0.2.0] - 2026-12-25

### Added

- `repo-brief check` compares `AGENTS.md` with the repository without writing anything, and fails in CI when the generated block is out of date or the text around it, or `CLAUDE.md`, mentions paths or scripts that no longer exist. It also suggests what the repository lacks: tests, linter, CI, lockfile, language version or `.env.example`.

### Changed

- To scan a directory called `check` or `help`, write `repo-brief ./check`.

## [0.1.0] - 2026-12-23

First version.

### Added

- Scan a repository offline, without AI and without running anything from it, and write its `AGENTS.md`.
- Commands to install, build, run, test, lint and format for Rust, Node.js, Python, PHP, Go, Java, Kotlin, C#, F# and Visual Basic, plus `Makefile` and `justfile` targets.
- Update only the generated block, keeping the text around it.
- `--append` to add the block to an existing `AGENTS.md`.
- `--claude` to make `CLAUDE.md` import `AGENTS.md`.
- `--dry-run` to print the result without writing it.

[Unreleased]: https://github.com/rodrigoAdones/repo-brief/compare/v0.6.0...HEAD
[0.6.0]: https://github.com/rodrigoAdones/repo-brief/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/rodrigoAdones/repo-brief/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/rodrigoAdones/repo-brief/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/rodrigoAdones/repo-brief/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/rodrigoAdones/repo-brief/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/rodrigoAdones/repo-brief/releases/tag/v0.1.0
