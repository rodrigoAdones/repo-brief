use anyhow::{Context, Result};
use serde_json::Value;

use super::{Command, Found, Purpose, Repo, ancestors, is_task_name, join};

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

    let mut commands: Vec<_> = package
        .get("scripts")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(name, body)| is_task_name(name) && !is_placeholder(body))
        .filter_map(|(name, _)| {
            let purpose = Purpose::from_task(name)?;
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

    let engine = || Some(package.get("engines")?.get("node")?.as_str()?.to_owned());
    let nvmrc = || Some(repo.read(dir, ".nvmrc")?.trim().to_owned());
    Ok(Some(Found {
        kind: "Node.js",
        name: package
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_owned),
        runtime: nvmrc()
            .or_else(engine)
            .map(|version| format!("Node.js {}", readable(&version))),
        commands,
    }))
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

/// `npm init` writes a test script that always fails.
fn is_placeholder(body: &Value) -> bool {
    body.as_str()
        .is_none_or(|body| body.contains("no test specified"))
}

/// Ranges such as `>=20 <23` use characters that are not quoted in Markdown.
pub fn readable(range: &str) -> String {
    range
        .replace(',', ", ")
        .replace(">=", "≥")
        .replace("<=", "≤")
        .replace('<', "below ")
        .replace('>', "above ")
}
