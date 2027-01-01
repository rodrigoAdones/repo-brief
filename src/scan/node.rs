use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result};
use serde_json::Value;

use super::publish::Tasks;
use super::{Command, Found, Purpose, Repo, ancestors, framework, is_task_name, join, version};

const FRAMEWORKS: &[(&str, &str)] = &[
    ("next", "Next.js"),
    ("nuxt", "Nuxt"),
    ("@angular/core", "Angular"),
    ("@sveltejs/kit", "SvelteKit"),
    ("astro", "Astro"),
    ("expo", "Expo"),
    ("react-native", "React Native"),
    ("react", "React"),
    ("vue", "Vue"),
    ("svelte", "Svelte"),
    ("@nestjs/core", "NestJS"),
    ("express", "Express"),
    ("fastify", "Fastify"),
    ("electron", "Electron"),
];

/// The programs that run the scripts of package.json.
const RUNNERS: &[&str] = &[
    "bun",
    "concurrently",
    "node",
    "npm",
    "npm-run-all",
    "pnpm",
    "run-p",
    "run-s",
    "yarn",
];

const LOCKFILES: &[(&str, &str)] = &[
    ("pnpm-lock.yaml", "pnpm"),
    ("yarn.lock", "yarn"),
    ("bun.lock", "bun"),
    ("bun.lockb", "bun"),
    ("package-lock.json", "npm"),
    ("npm-shrinkwrap.json", "npm"),
];

pub fn detect(repo: &Repo, dir: &str) -> Result<Option<Found>> {
    let Some(text) = repo.read(dir, "package.json") else {
        return Ok(None);
    };
    let package: Value = serde_json::from_str(&text)
        .with_context(|| format!("cannot parse {}", join(dir, "package.json")))?;

    // A package inside a workspace uses the manager, and the install, of its root.
    let own = manager(repo, dir);
    let inherited = ancestors(dir).find_map(|parent| manager(repo, parent));
    let manager = own.or(inherited).unwrap_or("npm");

    let tasks = Tasks::new(&texts(&package), RUNNERS);
    let mut commands: Vec<_> = package
        .get("scripts")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(name, body)| {
            is_task_name(name) && !is_placeholder(body) && !tasks.publishes(name)
        })
        .filter_map(|(name, body)| {
            let serves_build = body
                .as_str()
                .is_some_and(|body| body.starts_with("next start"));
            let purpose = if serves_build {
                Purpose::RunBuild
            } else {
                tasks.purpose(name)?
            };
            Some(Command::new(purpose, format!("{manager} run {name}")))
        })
        .collect();
    if own.is_some() || inherited.is_none() {
        let locked = repo
            .first(dir, &["package-lock.json", "npm-shrinkwrap.json"])
            .is_some();
        let install = if manager == "npm" && locked {
            "npm ci".to_owned()
        } else {
            format!("{manager} install")
        };
        commands.push(Command::new(Purpose::Install, install));
    }

    let constraint = |name: &str| {
        ["dependencies", "devDependencies"]
            .iter()
            .find_map(|section| package.get(section)?.get(name)?.as_str())
    };
    let gulp = constraint("gulp").filter(|_| {
        repo.first(dir, &["gulpfile.js", "gulpfile.babel.js", "gulpfile.ts"])
            .is_some()
    });
    if gulp.is_some() && !commands.iter().any(|c| c.purpose == Purpose::Build) {
        commands.push(Command::new(Purpose::Build, "npx gulp"));
    }
    // gulp 3 crashes on start with Node.js 12 and later.
    let gulp_limit = || {
        gulp?
            .trim_start_matches(['^', '~'])
            .starts_with("3.")
            .then(|| "below 12 (gulp 3 fails on later versions)".to_owned())
    };
    let engine = || version(package.get("engines")?.get("node")?.as_str()?);
    let nvmrc = || version(&repo.read(dir, ".nvmrc")?);
    Ok(Some(Found {
        kind: "Node.js",
        name: package
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_owned),
        runtime: nvmrc()
            .or_else(engine)
            .or_else(gulp_limit)
            .map(|version| format!("Node.js {version}")),
        frameworks: FRAMEWORKS
            .iter()
            .filter_map(|(dependency, name)| Some(framework(name, constraint(dependency)?)))
            .collect(),
        commands,
    }))
}

/// Each script with the ones that npm runs before and after it, such as `postbuild`.
pub fn texts(package: &Value) -> BTreeMap<String, String> {
    let scripts = package.get("scripts").and_then(Value::as_object);
    let text = |name: &str| scripts?.get(name)?.as_str();
    scripts
        .into_iter()
        .flatten()
        .map(|(name, _)| {
            let parts = [format!("pre{name}"), name.clone(), format!("post{name}")];
            let parts: Vec<_> = parts.iter().filter_map(|part| text(part)).collect();
            (name.clone(), parts.join("\n"))
        })
        .collect()
}

fn manager(repo: &Repo, dir: &str) -> Option<&'static str> {
    let declared = || {
        let package: Value = serde_json::from_str(&repo.read(dir, "package.json")?).ok()?;
        let field = package.get("packageManager")?.as_str()?;
        let name = field.split('@').next()?;
        ["npm", "pnpm", "yarn", "bun"]
            .into_iter()
            .find(|known| *known == name)
    };
    declared().or_else(|| {
        LOCKFILES
            .iter()
            .find(|(file, _)| repo.has(dir, file))
            .map(|(_, manager)| *manager)
    })
}

/// The package manager of the whole repository. `None` when its projects use several, or when
/// one of them does not say which.
pub fn only_manager(repo: &Repo) -> Option<&'static str> {
    let mut found = BTreeSet::new();
    for file in &repo.files {
        let (dir, name) = file.rsplit_once('/').unwrap_or(("", file));
        if let Some((_, manager)) = LOCKFILES.iter().find(|(lockfile, _)| *lockfile == name) {
            found.insert(*manager);
        } else if name == "package.json" {
            let own = manager(repo, dir);
            found.insert(own.or_else(|| ancestors(dir).find_map(|dir| manager(repo, dir)))?);
        }
    }
    found.pop_first().filter(|_| found.is_empty())
}

/// `npm init` writes a test script that always fails.
fn is_placeholder(body: &Value) -> bool {
    body.as_str()
        .is_none_or(|body| body.contains("no test specified"))
}
