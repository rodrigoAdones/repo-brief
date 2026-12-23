use anyhow::Result;
use serde_json::Value;

use super::{Command, Found, Framework, Purpose, Repo, ancestors, is_sample, join};

const SOLUTIONS: &[&str] = &[".sln", ".slnx"];
const PROJECTS: &[&str] = &[".csproj", ".fsproj", ".vbproj"];
const ASPIRE_HOST: &[&str] = &[
    "Aspire.AppHost.Sdk",
    "\"Aspire.Hosting.AppHost\"",
    "<IsAspireHost>true",
];
/// With more programs than this there is no obvious one to run.
const MAX_PROGRAMS: usize = 3;

/// A project file. `path` is relative to the root of the repository.
struct Project {
    path: String,
    text: String,
}

pub fn detect(repo: &Repo, dir: &str) -> Result<Option<Found>> {
    let solutions = files(repo, dir, SOLUTIONS);
    let loose = files(repo, dir, PROJECTS);
    let ambiguous = solutions.len() + loose.len() > 1;

    let solution = main_solution(repo, dir, &solutions);
    let paths = match &solution {
        Some((_, members)) => members.clone(),
        None => loose.iter().map(|name| join(dir, name)).collect(),
    };
    let is_new = |path: &String| !is_covered(repo, dir, path, solution.is_some());
    if !paths.iter().any(is_new) {
        return Ok(None);
    }
    let projects: Vec<_> = paths
        .into_iter()
        .filter_map(|path| {
            let text = without_comments(&repo.read("", &path)?);
            Some(Project { path, text })
        })
        .collect();

    let solution = solution.map(|(name, _)| name);
    let legacy = projects.iter().any(Project::is_legacy);
    // Without a solution, every project file in the directory is built on its own.
    let targets: Vec<_> = match solution {
        Some(name) => vec![name],
        None => loose,
    };
    let mut commands = Vec::new();
    for target in targets {
        let Some(quoted) = shell_path(target) else {
            continue;
        };
        if legacy {
            commands.push(Command::new(
                Purpose::Install,
                format!("nuget restore {quoted}"),
            ));
            commands.push(Command::new(Purpose::Build, format!("msbuild {quoted}")));
            continue;
        }
        let suffix = if ambiguous {
            format!(" {quoted}")
        } else {
            String::new()
        };
        for (purpose, verb) in [(Purpose::Install, "restore"), (Purpose::Build, "build")] {
            commands.push(Command::new(purpose, format!("dotnet {verb}{suffix}")));
        }
        let tested = projects
            .iter()
            .filter(|project| solution.is_some() || project.path == join(dir, target))
            .any(|project| project.is_test() || shared_tests(repo, dir, project));
        if tested {
            let option = match (ambiguous && uses_testing_platform(repo, dir), solution) {
                (false, _) => "",
                (true, Some(_)) => " --solution",
                (true, None) => " --project",
            };
            commands.push(Command::new(
                Purpose::Test,
                format!("dotnet test{option}{suffix}"),
            ));
        }
        if formats(repo, dir) {
            commands.push(Command::new(
                Purpose::Format,
                format!("dotnet format{suffix}"),
            ));
        }
    }
    if !legacy {
        commands.extend(tools(repo, dir));
        commands.extend(programs(dir, &projects));
    }

    Ok(Some(Found {
        kind: ".NET",
        name: solution
            .and_then(|name| name.rsplit_once('.'))
            .map(|(stem, _)| stem.to_owned()),
        runtime: runtime(repo, dir, &projects, legacy),
        frameworks: frameworks(&projects),
        commands,
    }))
}

impl Project {
    /// Written for .NET Framework before the `dotnet` command existed, which cannot build it.
    fn is_legacy(&self) -> bool {
        self.text.contains("<TargetFrameworkVersion>")
    }

    fn is_test(&self) -> bool {
        has_test_packages(&self.text)
    }

    fn is_sample(&self) -> bool {
        self.path
            .split('/')
            .any(|part| is_sample(part) || part.to_lowercase().ends_with("benchmarks"))
    }

    fn is_program(&self) -> bool {
        let sdk = [
            "Microsoft.NET.Sdk.Web\"",
            "Microsoft.NET.Sdk.Worker\"",
            "Microsoft.NET.Sdk.BlazorWebAssembly\"",
        ];
        let output = value(&self.text, "OutputType").unwrap_or_default();
        !self.is_test()
            && !self.is_sample()
            && (sdk.iter().any(|sdk| self.text.contains(sdk))
                || output.eq_ignore_ascii_case("exe")
                || output.eq_ignore_ascii_case("winexe"))
    }

    fn is_aspire_host(&self) -> bool {
        ASPIRE_HOST.iter().any(|mark| self.text.contains(mark))
    }
}

/// Names of the files directly in `dir` with one of these extensions.
fn files<'a>(repo: &'a Repo, dir: &str, extensions: &[&str]) -> Vec<&'a str> {
    let prefix = join(dir, "");
    repo.files
        .iter()
        .filter_map(|file| file.strip_prefix(&prefix))
        .filter(|name| !name.contains('/') && extensions.iter().any(|end| name.ends_with(end)))
        .collect()
}

/// The solution that CI uses most or, failing that, the one with more projects.
fn main_solution<'a>(
    repo: &Repo,
    dir: &str,
    solutions: &[&'a str],
) -> Option<(&'a str, Vec<String>)> {
    let uses_in_ci = |name: &str| {
        repo.ci_lines
            .iter()
            .filter(|line| {
                line.split([' ', '/', '"', '\''])
                    .any(|word| word.eq_ignore_ascii_case(name))
            })
            .count()
    };
    solutions
        .iter()
        .map(|name| (*name, members(repo, dir, name)))
        .rev() // `max_by_key` keeps the last one, and the first name should win a tie.
        .max_by_key(|(name, members)| (uses_in_ci(name), members.len()))
}

/// Projects of a solution that exist in the repository.
fn members(repo: &Repo, dir: &str, solution: &str) -> Vec<String> {
    let text = without_comments(&repo.read(dir, solution).unwrap_or_default());
    // Both formats write the path between quotes: `"src\App\App.csproj"`.
    let mut members: Vec<_> = text
        .split('"')
        .filter(|part| PROJECTS.iter().any(|end| part.ends_with(end)))
        .filter_map(|path| resolve(dir, path))
        .filter(|path| repo.files.contains(path))
        .collect();
    members.sort();
    members.dedup();
    members
}

/// Whether another solution already builds this project.
fn is_covered(repo: &Repo, dir: &str, project: &str, from_solution: bool) -> bool {
    repo.files
        .iter()
        .filter(|file| SOLUTIONS.iter().any(|end| file.ends_with(end)))
        .map(|file| file.rsplit_once('/').unwrap_or(("", file)))
        // A nested solution is only redundant next to one in a parent directory.
        .filter(|(parent, _)| !from_solution || ancestors(dir).any(|above| above == *parent))
        .any(|(parent, name)| {
            members(repo, parent, name)
                .iter()
                .any(|member| member == project)
        })
}

/// Joins a path written in a solution, such as `..\tests\Api.Tests.csproj`, to its directory.
fn resolve(dir: &str, path: &str) -> Option<String> {
    let mut parts: Vec<_> = dir.split('/').filter(|part| !part.is_empty()).collect();
    for part in path.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

fn has_test_packages(text: &str) -> bool {
    [
        "\"Microsoft.NET.Test.Sdk\"",
        "\"TUnit\"",
        "\"MSTest\"",
        "\"MSTest.Sdk",
        "<IsTestProject>true",
    ]
    .iter()
    .any(|mark| text.contains(mark))
}

/// Test packages can also be declared once for a whole directory of test projects.
fn shared_tests(repo: &Repo, dir: &str, project: &Project) -> bool {
    let folder = project.path.rsplit_once('/').map_or("", |(dir, _)| dir);
    ancestors(folder)
        .take_while(|parent| *parent != dir && !parent.is_empty())
        .filter_map(|parent| repo.read(parent, "Directory.Build.props"))
        .any(|text| has_test_packages(&without_comments(&text)))
}

/// The nearest global.json, which fixes the SDK and how tests run.
fn global_json(repo: &Repo, dir: &str) -> Option<Value> {
    let text = std::iter::once(dir)
        .chain(ancestors(dir))
        .find_map(|dir| repo.read(dir, "global.json"))?;
    serde_json::from_str(&text).ok()
}

/// In this mode `dotnet test` wants an option before the name of a solution or project.
fn uses_testing_platform(repo: &Repo, dir: &str) -> bool {
    global_json(repo, dir).is_some_and(|global| {
        global.pointer("/test/runner").and_then(Value::as_str) == Some("Microsoft.Testing.Platform")
    })
}

/// `dotnet format` applies .editorconfig, so it needs one with rules for .NET.
fn formats(repo: &Repo, dir: &str) -> bool {
    tool_version(repo, dir, "csharpier").is_none()
        && repo
            .read(dir, ".editorconfig")
            .is_some_and(|text| text.contains("csharp_") || text.contains("dotnet_"))
}

fn tools(repo: &Repo, dir: &str) -> Vec<Command> {
    let mut commands = Vec::new();
    if tool_manifest(repo, dir).is_some() {
        commands.push(Command::new(Purpose::Setup, "dotnet tool restore"));
    }
    if let Some(version) = tool_version(repo, dir, "csharpier") {
        // Version 1 moved formatting to its own subcommand.
        let run = if version.starts_with("0.") {
            "dotnet csharpier ."
        } else {
            "dotnet csharpier format ."
        };
        commands.push(Command::new(Purpose::Format, run));
    }
    commands
}

fn tool_manifest(repo: &Repo, dir: &str) -> Option<Value> {
    let name = repo.first(dir, &[".config/dotnet-tools.json", "dotnet-tools.json"])?;
    serde_json::from_str(&repo.read(dir, name)?).ok()
}

fn tool_version(repo: &Repo, dir: &str, tool: &str) -> Option<String> {
    let manifest = tool_manifest(repo, dir)?;
    let version = manifest.get("tools")?.get(tool)?.get("version")?.as_str()?;
    Some(version.to_owned())
}

fn programs(dir: &str, projects: &[Project]) -> Vec<Command> {
    let mut programs: Vec<_> = projects.iter().filter(|p| p.is_program()).collect();
    // An Aspire host starts the other programs.
    if programs.iter().any(|program| program.is_aspire_host()) {
        programs.retain(|program| program.is_aspire_host());
    }
    if programs.len() > MAX_PROGRAMS {
        return Vec::new();
    }
    let prefix = join(dir, "");
    programs
        .into_iter()
        .filter_map(|program| {
            // A project outside this directory cannot be named from it without `..`.
            let path = program.path.strip_prefix(&prefix)?;
            let run = format!("dotnet run --project {}", shell_path(path)?);
            Some(Command::new(Purpose::Run, run))
        })
        .collect()
}

fn frameworks(projects: &[Project]) -> Vec<Framework> {
    let marks: &[(&'static str, &[&str])] = &[
        ("ASP.NET Core", &["Microsoft.NET.Sdk.Web\""]),
        ("ASP.NET MVC", &["System.Web.Mvc"]),
        (
            "Blazor",
            &[
                "Microsoft.NET.Sdk.BlazorWebAssembly\"",
                "\"Microsoft.AspNetCore.Components.WebAssembly",
            ],
        ),
        ("Aspire", ASPIRE_HOST),
        (".NET MAUI", &["<UseMaui>true"]),
        ("WPF", &["<UseWPF>true"]),
        ("Windows Forms", &["<UseWindowsForms>true"]),
    ];
    marks
        .iter()
        .filter(|(_, marks)| {
            projects
                .iter()
                .filter(|project| !project.is_test() && !project.is_sample())
                .any(|project| marks.iter().any(|mark| project.text.contains(mark)))
        })
        .map(|(name, _)| (*name, None))
        .collect()
}

fn runtime(repo: &Repo, dir: &str, projects: &[Project], legacy: bool) -> Option<String> {
    if legacy {
        let version = projects
            .iter()
            .filter_map(|project| value(&project.text, "TargetFrameworkVersion"))
            .filter_map(|version| numbers(version.trim_start_matches('v')))
            .max()?;
        let version: Vec<_> = version.iter().map(u32::to_string).collect();
        return Some(format!(
            ".NET Framework {} (needs Windows or Mono)",
            version.join(".")
        ));
    }
    let shared = std::iter::once(dir)
        .chain(ancestors(dir))
        .find_map(|dir| repo.read(dir, "Directory.Build.props"))
        .map(|text| without_comments(&text));
    let target = projects
        .iter()
        .map(|project| project.text.as_str())
        .chain(shared.as_deref())
        .flat_map(|text| {
            ["TargetFramework", "TargetFrameworks"]
                .into_iter()
                .filter_map(|tag| value(text, tag))
        })
        .flat_map(|targets| targets.split(';'))
        .filter_map(target_version)
        .max()
        .map(|(major, minor)| format!("{major}.{minor}"));
    let global = global_json(repo, dir);
    let sdk = global
        .as_ref()
        .and_then(|global| global.pointer("/sdk/version")?.as_str());
    match (target, sdk) {
        (Some(target), Some(sdk)) => Some(format!(".NET {target} (SDK {sdk})")),
        (Some(target), None) => Some(format!(".NET {target}")),
        (None, Some(sdk)) => Some(format!(".NET SDK {sdk}")),
        (None, None) => None,
    }
}

/// `net8.0-windows` is 8.0. Old names without a dot, such as `net472`, are .NET Framework.
fn target_version(name: &str) -> Option<(u32, u32)> {
    let name = name.trim();
    let version = name
        .strip_prefix("netcoreapp")
        .or_else(|| name.strip_prefix("net"))?;
    let (major, minor) = version.split('-').next()?.split_once('.')?;
    Some((major.parse().ok()?, minor.parse().ok()?))
}

fn numbers(version: &str) -> Option<Vec<u32>> {
    version.split('.').map(|part| part.parse().ok()).collect()
}

/// Text of the first `<tag>` without attributes, the way project files write properties.
fn value<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    let (_, rest) = text.split_once(&format!("<{tag}>"))?;
    Some(rest.split_once('<')?.0.trim())
}

fn without_comments(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, comment)) = rest.split_once("<!--") {
        out.push_str(before);
        rest = comment.split_once("-->").map_or("", |(_, after)| after);
    }
    out.push_str(rest);
    out
}

/// The path as one word of a shell command, or `None` when quotes would not be enough.
fn shell_path(path: &str) -> Option<String> {
    let plain = |c: char| c.is_ascii_alphanumeric() || "._-/".contains(c);
    if path.starts_with('-') {
        None
    } else if path.chars().all(plain) {
        Some(path.to_owned())
    } else if path
        .chars()
        .all(|c| c.is_alphanumeric() || "._-/ ()+&#,".contains(c))
    {
        Some(format!("\"{path}\""))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_solution_paths() {
        assert_eq!(
            resolve("src", r"..\tests\A.csproj").unwrap(),
            "tests/A.csproj"
        );
        assert_eq!(resolve("", "src/A/A.csproj").unwrap(), "src/A/A.csproj");
        assert_eq!(resolve("", r"..\outside.csproj"), None);
    }

    #[test]
    fn reads_target_versions() {
        assert_eq!(target_version("net10.0"), Some((10, 0)));
        assert_eq!(target_version("net8.0-windows"), Some((8, 0)));
        assert_eq!(target_version("netcoreapp3.1"), Some((3, 1)));
        assert_eq!(target_version("net472"), None);
        assert_eq!(target_version("netstandard2.0"), None);
    }

    #[test]
    fn quotes_paths_only_when_it_is_safe() {
        assert_eq!(shell_path("src/App.sln").unwrap(), "src/App.sln");
        assert_eq!(shell_path("My App.sln").unwrap(), "\"My App.sln\"");
        assert_eq!(shell_path("$(rm).sln"), None);
        assert_eq!(shell_path("-x.sln"), None);
    }
}
