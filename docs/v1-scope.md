# Scope of v1

repo-brief scans a repository and writes its `AGENTS.md`. With `--claude` it also sets up `CLAUDE.md`. Nothing else.

## What it scans

It only reads files: no AI, no network, and it never runs anything from the repository.

- **Commands** to install, build, run, test, lint and format, for Rust, Node.js, Python, PHP, Go, Java, Kotlin, C#, F# and Visual Basic, plus those in `Makefile` and `justfile`.
- **Monorepos**: it looks for projects up to three directories deep and lists up to 12.
- **Context**: languages, frameworks, versions, top-level directories, CI and documents.

A command is listed only when there is evidence that the project uses it. For example, clippy appears if CI runs it or it has a config file. Deploy and publish scripts are left out, and so are the ones that keep waiting, such as `test:watch`.

## What it writes in AGENTS.md

One block between markers with those facts and a reminder to run the checks before finishing. It has no architecture summary: in a [2026 study](https://arxiv.org/html/2602.11988v1), AI-generated files made results slightly worse and raised cost by 20% or more, and overviews did not help agents reach the relevant files sooner. The authors recommend keeping only the minimum.

| Situation | What it does |
| --- | --- |
| There is no `AGENTS.md` | Creates it |
| It exists and has the block | Replaces only the block |
| It exists without the block | Changes nothing and exits with an error; with `--append` it adds the block at the end |

The result has no dates or local paths, so the same repository always gives the same file.

## How `--claude` works

`AGENTS.md` is the only source. `CLAUDE.md` just imports it with the line `@AGENTS.md`.

Since version 2.1.277, [Claude Code reads `AGENTS.md`](https://code.claude.com/docs/en/memory) when there is no `CLAUDE.md`. When there is one, it reads only that file by default. So the option matters most when a `CLAUDE.md` already exists: it adds the line at the top and keeps the rest. Without the option, repo-brief warns about the problem and leaves the file alone.

## Left for later

- Readiness score, with a minimum that CI can enforce.
- Warning in CI when the files are out of date.
- Cursor rules and formats for other agents.
- Refining the text with the user's own AI.
- GitHub app and a version for teams.
- Publishing to crates.io, npm or Homebrew.

## Known limits

- Other languages, such as Ruby or Swift, are recognized but their commands are not.
- Unity projects are recognized only as C#, because their solution is usually not in the repository.
- If a project has both Gradle and Maven, only Gradle is reported.
- The purpose of a script is guessed from its name, except `next start`, which runs the production build.
- A Python project with several scripts and no clear main one gets no run command.
