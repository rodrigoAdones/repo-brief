# Scope of v1

repo-brief scans a repository and writes its `AGENTS.md`. With `--claude` it also sets up `CLAUDE.md`. Since 0.2.0, `repo-brief check` tells whether those files still match the repository, and gives a readiness score. Nothing else.

## What it scans

It only reads files: no AI, no network, and it never runs anything from the repository.

- **Commands** to install, build, run, test, lint and format, for Rust, Node.js, Python, PHP, Go, Java, Kotlin, C#, F# and Visual Basic, plus those in `Makefile` and `justfile`.
- **Checks from CI**: tests, linters, formatters and type checkers that no manifest declares.
- **Monorepos**: it looks for projects up to three directories deep and lists up to 12.
- **Context**: languages, frameworks, versions, top-level directories, CI and documents.

A command is listed only when there is evidence that the project uses it. For example, clippy appears if CI runs it or it has a config file. Each project lists up to 12 commands; with more, the purpose that has most loses its last ones, so many builds cannot hide the only linter. Deploy and publish scripts are left out, and so are the ones that keep waiting, such as `test:watch`.

### How it leaves out what publishes

An agent runs what `AGENTS.md` calls "Build", so the name of a script is not enough. repo-brief also reads its text in `package.json`, `composer.json`, `Makefile` and `justfile`, and leaves it out if it publishes, deploys or uploads: for example `docker buildx build --push`, `npm publish`, `wrangler deploy` or `aws s3 sync dist s3://site`.

- **It follows calls**: to other scripts of the same file, to `prebuild` and `postbuild`, and to the dependencies of a target.
- **When in doubt, it leaves the script out**, because a missing command costs less than an unexpected release. What stays local is kept, such as `--dry-run`, `dotnet publish` or `prisma db push`.
- **A test, linter, formatter or type checker** is left out only for what its text does, not for a name such as `test:push`.

### How it reads CI

It reads the workflows of GitHub Actions that run on pull requests, with the local ones they call, and those of Forgejo and Gitea, which use the same format. It also reads `.gitlab-ci.yml` and `.circleci/config.yml`.

- **It only fills gaps.** If a project already has a test command, the one from CI is not added, because CI often has options for its own reports. When there is a gap, it lists up to three commands for it.
- **It only accepts what it knows.** Agents run what `AGENTS.md` says, so a hostile repository must not be able to write there through its CI. The tool, its options and their values come from fixed lists, and any other argument must be a number or a path that exists. One unknown part leaves the whole command out. That includes variables, pipes, quoted text such as `pytest -m "not slow"`, and options that load code or install packages.
- **It does not add downloads.** `npx` is accepted only for a tool that `package.json` declares, and `pnpm dlx` never.
- **It follows the directory**, through `working-directory`, `cd` and the like, and leaves out a command when it cannot tell where it runs.
- **Format checks become fixes**: `black --check .` is listed as `black .`. The rest is copied as is.

## What it writes in AGENTS.md

One block between markers with those facts and a reminder to run the checks before finishing. It has no architecture summary: in a [2026 study](https://arxiv.org/html/2602.11988v1), AI-generated files made results slightly worse and raised cost by 20% or more, and overviews did not help agents reach the relevant files sooner. The authors recommend keeping only the minimum.

| Situation | What it does |
| --- | --- |
| There is no `AGENTS.md` | Creates it |
| It exists and has the block | Replaces only the block |
| It exists without the block | Changes nothing and exits with an error; with `--append` it adds the block at the end |

Names of files and directories with invisible characters are left out. The result has no dates or local paths, so the same repository always gives the same file.

## How `--claude` works

`AGENTS.md` is the only source. `CLAUDE.md` just imports it with the line `@AGENTS.md`.

Since version 2.1.277, [Claude Code reads `AGENTS.md`](https://code.claude.com/docs/en/memory) when there is no `CLAUDE.md`. When there is one, it reads only that file by default. So the option matters most when a `CLAUDE.md` already exists: it adds the line at the top and keeps the rest. Without the option, repo-brief warns about the problem and leaves the file alone.

## What `check` looks at

It follows the same rules as the scan and never writes. An error makes CI fail, so it needs clear evidence; the rest are suggestions, which never fail.

| | Error | Suggestion |
| --- | --- | --- |
| Generated block | `AGENTS.md` is missing, or the block differs from a new scan | `AGENTS.md` has no block |
| Links, and `@` imports of `CLAUDE.md` and `GEMINI.md` | The file does not exist | |
| Paths in code format | It ends in `/` or a known extension, and its first directory exists | Any other text that looks like a path |
| Invisible characters | Tag characters, controls that change the direction of the text, and series of different variation selectors | Zero-width spaces and others that often arrive by copy and paste |
| Scripts in code format or shell blocks | No manifest defines it, for npm, pnpm, Composer, Make and Just | The same for Yarn and Bun, which also run installed programs |
| Package manager in code format or shell blocks | | A command of npm, pnpm, Yarn or Bun, and the project uses another one of them |
| Size of `AGENTS.md` | | It is longer than what Codex reads, alone or together with those of its parent directories |
| Tests, linter, CI, lockfile, language version, `.env.example` | | There is no sign of it |
| What CI runs | | The repository has a command for its tests or its linter, and CI does not run them on pull requests |
| Environment variables | | The code needs one that `.env.example` does not mention |

- Besides the `AGENTS.md` and `CLAUDE.md` of the root, it reads those of any other directory, `GEMINI.md`, `.github/copilot-instructions.md`, `.cursorrules` and the `.mdc` files in `.cursor/rules/`. It only looks for broken mentions and invisible characters there, and the levels are the same as in the root. Symbolic links, files in `.gitignore` and those in directories of samples or templates are skipped.
- In those files, a link can be relative to the file or to the root. An import must be relative to the file, because that is how the agents read it. A link such as `/guides/start` is taken for a page of a site.
- A script passes if a manifest defines it in the directory of the file, in one inside it or in one that contains it. If only another package defines it, that is a suggestion.
- A path passes if it exists relative to any directory, because text about a package often uses paths relative to it. Paths in `.gitignore`, usual output directories and names such as `your-page` are not checked.
- Paths and scripts in code format are not checked in a line that says that something is gone, with words such as "no longer" or "does not exist".
- The package manager comes from the lockfiles and from `packageManager` in `package.json`. Nothing is compared when the repository has signs of several, or when one of its projects has none.
- Only commands that work on the dependencies of the project or run its scripts are compared, such as `npm install`, `npm test` or `yarn lint`. Global installs, installing a package of the repository itself, `npx`, and others such as `npm publish` pass.
- They also pass when the text rejects them, with words such as "never", "not" or "instead of" in the same paragraph, in its heading, in the line that introduces the list or block, or in a comment of the block. So they do when the same paragraph or table row also names the right manager.
- Invisible characters are looked for in the whole of each file, also in comments and in the generated block, because a model reads them. The report gives their code points, such as `U+202E`, and never the characters.
- They pass where normal text needs them: in emoji, in the flags of England, Scotland and Wales, after letters of scripts such as Arabic, Hindi or Thai, in lines with Arabic or Hebrew for the direction marks, and as a byte order mark at the start of the file.
- Codex joins the `AGENTS.md` files from the root down to the directory where it works, and [stops at 32 KiB](https://learn.chatgpt.com/docs/agent-configuration/agents-md) by default, so the rules past that may never reach the model. `check` uses `project_doc_max_bytes` instead if a `.codex/config.toml` of the repository sets it; the closest one wins, and 0 turns the check off. An `AGENTS.override.md` counts in place of the `AGENTS.md` next to it. When a file is too long, the ones below it are not reported.
- PHPStan and Psalm count as linters for PHP. A Node.js project with the configuration of ESLint, Biome or Oxlint has a linter, even without a script for it.
- A library that keeps its lockfile in `.gitignore` does not need one. It is a library if `package.json` has `files` and is not private, or if `composer.json` has no other `type`.
- `.env.example` is suggested only when the code reads a variable and `.gitignore` covers `.env`.
- An example covers the code in its directory and below, so in a monorepo each package can have its own. A variable passes if any example or committed `.env` file mentions it, also in a comment such as `# API_KEY=`.
- Only variables that look necessary are compared. The ones with a default, such as `env('PORT', 3000)`, those that the code only tests, such as `if (process.env.DEBUG)`, those that the system or the host sets, and the optional ones of a new Laravel project are left out. So are tests, scripts and samples.
- Tests count when their code exists, such as a function with `#[test]` or a call to `it(` in `cart.test.ts`. A command is not enough, because `cargo test` or `go test` succeed without any test. Empty files and commented tests do not count.
- CI runs the checks on pull requests if a workflow that they start does it, directly, through a script of a manifest or through a local workflow. A workflow that runs on pushes to any branch also counts, because its result is shown in the pull request.
- A missing check is reported only when everything that CI runs is known. An external workflow, an unknown action or tool, a script such as `./build.sh`, `docker build` or a CI service that is not read could run it, so `check` then says nothing.
- Exit codes: 0 without errors, 1 with errors or a score below `--min-score` or `--baseline`, 2 when the check cannot run.

### How `--format github` works

GitHub Actions turns some lines of the output into annotations on the files of the pull request, such as `::error file=AGENTS.md,line=31::...`. Errors become `error`, suggestions `notice`, and what the scan could not read `warning`.

- **It is never turned on by itself**, not even when `GITHUB_ACTIONS` is set, because the output must depend only on the repository and the options.
- **A finding without a file**, such as a missing linter, is shown only in the summary of the run. One about a whole file has no line.
- **Paths start at the root of the Git repository**, also when `check` runs on a directory inside it. That is the closest directory above with a `.git`; without one, paths start at the checked directory.
- **Text from the repository is escaped**, so a hostile repository cannot write commands of its own.
- **GitHub keeps 10 annotations of each kind per step.** The findings after those say their file and line in the message, because they are only in the log.

### How `--format json` works

It prints the score and the findings as one JSON object, described in [its own document](json-format.md).

- **Each kind of finding has a stable `id`**, because the messages are for people and change between versions.
- **Only the JSON goes to standard output.** Warnings and the reason why the check cannot run are text in the error output.
- **It has nothing that the other formats lack**, and the exit codes are the same.

## How the score works

`check` starts at 100 and subtracts points for what it already reports. The line with the score says what was lost, so there is no hidden rule and the way to raise the score is always on screen.

| What costs points | Points |
| --- | --- |
| No tests | 25 |
| No `AGENTS.md` | 20 |
| No linter | 15 |
| No CI | 15 |
| Errors in the instructions: an outdated block, or a link, path, script or invisible character that is an error in the table above | 10 |
| No lockfile | 5 |
| No language version | 5 |
| No `.env.example` | 5 |

- **The weights are a judgment, not a measurement.** What lets an agent verify its own work takes 55 points, the instructions 30, and an environment that others can reproduce 15.
- **Each row is all or nothing.** Ten broken links cost the same as one, and in a monorepo one package without a lockfile costs the 5 points.
- **What does not apply costs nothing.** For example, a repository that reads no environment variables needs no `.env.example`. The score is not rescaled, so each row is always worth the same.
- **A few files in another language cost nothing.** If JavaScript and TypeScript are under 5% of the source files, what a `package.json` lacks is only a suggestion, as in a C# repository that uses it for its browser tests.
- **The linter costs points only if the main language is one whose linters are known.** Lacking one costs nothing in Java or C#, so some JavaScript next to them does not change that.
- **Doubtful findings cost nothing**, and neither do an `AGENTS.md` that is too long, tests or a linter without a command, checks that CI does not run, an `AGENTS.md` without the generated block or a `CLAUDE.md` that does not import it. Variables missing from an existing `.env.example` are doubtful: the code can treat one as optional in ways that `check` does not see.
- **There is no score without a known project**, because most checks do not run. With `--min-score`, that exits with 2 instead of passing, and so it does with `--baseline` if the earlier result had a score.
- **It only fails when asked.** Without `--min-score` or `--baseline`, the score does not change the exit code.

### What the score does not measure

Without points lost, a row of the table can mean that everything is there or that `check` could not look. In the second case, a line after the score says it, with the languages: `not measured: tests (C++), linter (C++)`. It never changes the points or the exit code.

| Row | Not measured when |
| --- | --- |
| Tests | There is a test command and no test was found, but the repository uses C, C++ or only languages whose tests are not read |
| Linter | None was found, and the main language is one whose linters are not known, or has no manifest that `check` reads |
| Lockfile | There is a `Gemfile`, `mix.exs`, `pubspec.yaml` or `Package.swift`, or a Python project with only `setup.py`, `setup.cfg` or `Pipfile` |
| Language version | There is a `Gemfile`, a Maven or Gradle project, or one of those Python projects |
| `.env.example` | `.gitignore` covers `.env`, there is no example, and the variables of the main language are not read |

- **A row that costs points is not listed**, because its points are already lost.
- **What does not apply is not listed**, such as a lockfile in C++, Java or C#, where projects usually have none.

### How `--baseline` works

`check --baseline base.json` fails when the score is lower than in an earlier result of `--format json`. It says what changed, such as `the score fell from 90 to 75: -15 linter`.

- **The README creates the file in CI, from the base branch.** A file committed to the repository must be updated by hand, or a fall goes unnoticed after the score rises, and a pull request could edit it to pass. It works too, for those who prefer it.
- **`check` does not run Git.** It only reads the file, so the workflow decides what to compare with.
- **Only the total is compared.** A pull request that adds a linter and loses the lockfile passes, because the repository is better than before. The report still says what was lost.
- **Errors fail as always**, also those that the base already had. Any score is fine to start with, but an `AGENTS.md` must exist and be up to date.
- **Another version of repo-brief is not compared**, and exits with 2. The points and what `check` finds can change, and the pull request would get the blame.
- **If the earlier result has no score**, there is nothing to compare, so it passes with a warning, also when there is still no score.
- **If something was measured before and is not now**, a warning says so, because it can hide a loss. It does not fail.

## Left for later

- History of the score beyond one earlier result, and other formats that programs can read, such as SARIF.
- Cursor rules and formats for other agents.
- Refining the text with the user's own AI.
- GitHub app and a version for teams.
- Installing with Homebrew, Scoop or npm.

## Known limits

- Other languages, such as Ruby or Swift, are recognized, but their commands are found only when CI runs them.
- CI files included from elsewhere, such as GitLab `include`, CircleCI orbs and most actions, are not followed. Azure Pipelines, AppVeyor, Bitbucket, Drone, Jenkins and Travis count as CI when their file is in the root, but their commands are not read.
- The environment variables and services that CI sets up for a command are not mentioned.
- Unity projects are recognized only as C#, because their solution is usually not in the repository.
- If a project has both Gradle and Maven, only Gradle is reported.
- The purpose of a script is guessed from its name, except `next start`, which runs the production build.
- A script that publishes is not detected when the command is inside another file with a neutral name, such as `./build.sh`, in another package or in a file that a `Makefile` includes, or when a variable holds it.
- A Python project with several scripts and no clear main one gets no run command.
- `check` does not report file names without a directory, such as `config.ts`, because they are often generic.
- `check` does not look for scripts when a `Makefile` or `justfile` includes other files or has pattern rules.
- `check` does not find the tests of C, C++ and the languages it does not list. There, a test command counts as having tests, and the report says that they were not measured.
- `check` finds environment variables read directly in JavaScript, TypeScript, Vue, Svelte, Python, PHP, Go, Rust, Java, Kotlin, C# and Prisma. It does not find names built by the code, nor those declared through settings classes such as Pydantic's, configuration files such as `appsettings.json`, or Ruby.
- One test is enough for `check`: it does not measure coverage, nor whether every package of a monorepo has tests. Rust examples in documentation are not counted.
- `check` does not see the conditions of a job, such as `if: github.event_name == 'push'`, nor the rules of GitLab, so a check that never runs on pull requests can count as if it did. In a monorepo, running the tests of one package is enough.
- `check` does not suggest a linter for Java, Kotlin, .NET and the languages known only from CI, so lacking one costs no points there, and the report says that it was not measured.
- Invisible characters that a text could need are accepted by the character next to them, so a few of them could still be spread over text in Arabic or Hindi, or over emoji.
- `check` does not compare the generated block of an `AGENTS.md` outside the root with a new scan.
- `check` does not compare the package managers of Python, such as Poetry, uv and PDM. For those of Node.js, it knows when a text rejects a command only in English, and it says nothing about a paragraph such as "Use pnpm. Run `npm install`", because naming both is often right.
- `check` does not count the instructions that each person keeps in `~/.codex`, those above the checked directory, or files with other names set in `project_doc_fallback_filenames`.
- `check` can take a path of another repository for a broken one, if its first directory also exists here.
