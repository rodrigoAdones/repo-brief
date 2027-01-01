# JSON format of `check`

`repo-brief check --format json` prints one JSON object to standard output, for scripts, dashboards and agents:

```json
{
  "schema_version": 1,
  "repo_brief_version": "0.6.0",
  "score": 75,
  "losses": [
    { "id": "linter", "points": 15 },
    { "id": "instructions", "points": 10 }
  ],
  "not_measured": [],
  "findings": [
    {
      "severity": "error",
      "id": "missing-path",
      "file": "AGENTS.md",
      "line": 31,
      "message": "`src/auth/login.ts` does not exist",
      "details": []
    },
    {
      "severity": "suggestion",
      "id": "missing-linter",
      "file": null,
      "line": null,
      "message": "no linter found; add a `lint` script to `package.json`, for example with ESLint",
      "details": []
    }
  ]
}
```

| Key | Value |
| --- | --- |
| `schema_version` | The version of this format, a number |
| `repo_brief_version` | The version of repo-brief that made the result |
| `score` | From 0 to 100, or `null` when no project was recognized |
| `losses` | What costs points, each with its `id` and `points`. Empty when nothing was lost, and also when there is no score |
| `not_measured` | What costs nothing only because `check` could not look at it, each with its `id` and `languages`. Empty when everything was measured, and also when there is no score |
| `findings` | What `check` found, or an empty list |

Each finding always has the same keys:

| Key | Value |
| --- | --- |
| `severity` | `error` or `suggestion` |
| `id` | The kind of finding, from the list below |
| `file` | Path with `/`, from the directory that was checked, or `null` when the finding is about the whole repository |
| `line` | Number of the line, starting at 1, or `null` |
| `message` | Explanation for people |
| `details` | More lines for people, such as the changes of an outdated block. Often empty |

The result has no dates or absolute paths, so the same repository gives the same result.

## Errors and exit codes

The exit codes are the same as in the other formats: 0 without errors, 1 with errors or a score below `--min-score` or `--baseline`, and 2 when the check cannot run. Read the code before the output:

- With 2, standard output is usually empty and the reason is in the error output, as text. The exception is a repository without a score, when `--min-score` or `--baseline` needs one, which also prints the object.
- A score below `--min-score` or `--baseline` changes only the exit code.
- Warnings, such as a file that could not be read, are text in the error output. Do not join it with standard output.

## Findings

| `id` | Meaning |
| --- | --- |
| `missing-agents-md` | There is no `AGENTS.md` |
| `missing-block` | `AGENTS.md` has no generated block |
| `outdated-block` | The generated block differs from a new scan |
| `agents-md-not-imported` | `CLAUDE.md` hides `AGENTS.md` and does not import it |
| `invisible-characters` | There are characters that people do not see and a model reads |
| `instructions-too-long` | An `AGENTS.md`, alone or with those of its parent directories, is longer than what Codex reads |
| `missing-path` | A link, an import or a path in the text does not exist |
| `missing-script` | No manifest defines a script that the text mentions |
| `script-in-other-directory` | Only a manifest of another directory defines the script |
| `other-package-manager` | The text mentions a command of a package manager that the project does not use |
| `missing-tests` | No tests found |
| `missing-test-command` | No command found that runs the tests |
| `missing-linter` | No linter found |
| `missing-lint-command` | There is a linter, but no command for it |
| `missing-ci` | No CI found |
| `unchecked-pull-requests` | CI does not run the tests or the linter on pull requests |
| `missing-lockfile` | A project has no lockfile |
| `missing-language-version` | A project does not say which version of its language it needs |
| `missing-env-example` | The code reads environment variables and there is no `.env.example` |
| `undocumented-variables` | The code needs variables that `.env.example` does not mention |

The same `id` can be an error or a suggestion, depending on how clear the evidence is. [The scope](v1-scope.md#what-check-looks-at) says when.

## Losses

The `id` is `tests`, `agents-md`, `linter`, `ci`, `instructions`, `lockfile`, `language-version` or `env-example`. [The scope](v1-scope.md#how-the-score-works) explains each one.

`not_measured` uses the same `id` values, and never one that is in `losses`. A C++ project can have:

```json
"not_measured": [
  { "id": "tests", "languages": ["C++"] },
  { "id": "linter", "languages": ["C++"] }
]
```

`languages` has the names of the languages that `check` cannot read for that, and is empty if it recognized none. [The scope](v1-scope.md#what-the-score-does-not-measure) says when each one is listed.

## Comparing with an earlier result

`check --baseline base.json` reads this format and fails when the score is lower than in the file. The file must come from the same `repo_brief_version`. [The scope](v1-scope.md#how---baseline-works) explains what is compared.

## What can change

These changes do not raise `schema_version`, so a program must accept them:

- New keys in any object, and new values of `id`.
- The text of `message` and `details`. Use `id` to tell findings apart, never the text.
- The order of `findings`, `losses` and `not_measured`, and the spaces and line breaks of the JSON.
- What `check` finds, its severity, and the points of each loss. A newer version can give another result for the same repository, so pin the version where that matters.

These do raise it: removing or renaming a key or an `id`, changing the type or the meaning of a value, and adding a `severity`.
