use crate::bridge::read_bounded;

mod transaction;
use anyhow::{Context, Result, bail, ensure};
use fig2slint_assets::digest;
use fig2slint_codegen::{Export, Screen, Symbol};
use fig2slint_core::{FORMAT, Id, MAX_INPUT};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use similar::TextDiff;
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    path::{Component, Path, PathBuf},
};

pub const MANIFEST: &str = "fig2slint.lock.json";
const GUARD: &str = ".fig2slint.sync";
const MANIFEST_LIMIT: u64 = 16 * 1024 * 1024;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub format: u32,
    pub symbols: BTreeMap<Id, Symbol>,
    pub files: BTreeMap<String, Record>,
    pub screens: Vec<Screen>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Record {
    pub node: Id,
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Action {
    Create,
    Update,
    Unchanged,
    KeepStale,
    Remove,
    Conflict,
    KeepHandwritten,
}

#[derive(Debug, Serialize)]
pub struct Change {
    pub path: String,
    pub action: Action,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diff: Option<String>,
}

pub struct Plan {
    pub changes: Vec<Change>,
    steps: Vec<Step>,
    pub manifest: Manifest,
}
struct Step {
    path: String,
    before: Option<Vec<u8>>,
    after: Option<Vec<u8>>,
}

impl Plan {
    pub fn conflicts(&self) -> bool {
        self.changes
            .iter()
            .any(|c| matches!(c.action, Action::Conflict))
    }
}

pub fn read_manifest(root: &Path) -> Result<Manifest> {
    let file = safe_target(root, MANIFEST)?;
    if !file.exists() {
        return Ok(Manifest {
            format: FORMAT,
            ..Manifest::default()
        });
    }
    let manifest: Manifest = serde_json::from_slice(&read_bounded(&file, MANIFEST_LIMIT)?)?;
    ensure!(
        manifest.format == FORMAT,
        "unsupported export manifest format {}",
        manifest.format
    );
    for path in manifest.files.keys() {
        ensure!(
            managed(path),
            "export manifest names an unmanaged file: {path}"
        );
        safe_target(root, path)?;
    }
    Ok(manifest)
}

pub fn lock(root: &Path) -> Result<File> {
    check_dir_tree(root)?;
    fs::create_dir_all(root)?;
    let guard = safe_target(root, GUARD)?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(guard)?;
    file.try_lock_exclusive()
        .context("another Fig2Slint export is active in this directory")?;
    Ok(file)
}

#[derive(Clone, Copy)]
pub struct SyncOptions {
    pub prune: bool,
    pub diff: bool,
}

pub fn plan(
    root: &Path,
    previous: &Manifest,
    export: &Export,
    options: SyncOptions,
) -> Result<Plan> {
    check_dir_tree(root)?;
    let mut planner = Planner {
        root,
        previous,
        options,
        plan: Plan {
            changes: vec![],
            steps: vec![],
            manifest: next_manifest(previous, export, options.prune),
        },
    };
    planner.generated(export)?;
    planner.stale(export)?;
    planner.scaffold(export)?;
    planner.manifest()?;
    Ok(planner.plan)
}

fn next_manifest(previous: &Manifest, export: &Export, prune: bool) -> Manifest {
    let mut symbols = previous.symbols.clone();
    symbols.extend(export.symbols.clone());
    let replaces_screens = prune || export.files.contains_key("ui/app.slint");
    Manifest {
        format: FORMAT,
        symbols,
        files: if prune {
            BTreeMap::new()
        } else {
            previous.files.clone()
        },
        screens: if replaces_screens {
            export.screens.clone()
        } else {
            previous.screens.clone()
        },
    }
}

struct Planner<'a> {
    root: &'a Path,
    previous: &'a Manifest,
    options: SyncOptions,
    plan: Plan,
}

impl Planner<'_> {
    fn generated(&mut self, export: &Export) -> Result<()> {
        for (path, bytes) in &export.files {
            ensure!(managed(path), "refusing to manage {path}");
            let before = read_if_exists(self.root, path, MAX_INPUT)?;
            let node = export
                .owners
                .get(path)
                .cloned()
                .unwrap_or_else(|| "asset".into());
            let record = Record {
                node,
                sha256: digest(bytes),
            };
            let action = generated_action(before.as_deref(), bytes, self.previous.files.get(path));
            self.plan.manifest.files.insert(path.clone(), record);
            self.change(
                action,
                Step {
                    path: path.clone(),
                    before,
                    after: Some(bytes.clone()),
                },
            );
        }
        Ok(())
    }

    fn stale(&mut self, export: &Export) -> Result<()> {
        for (path, record) in self
            .previous
            .files
            .iter()
            .filter(|(path, _)| !export.files.contains_key(*path))
        {
            self.stale_file(path, record)?;
        }
        Ok(())
    }

    fn stale_file(&mut self, path: &str, record: &Record) -> Result<()> {
        let mut step = Step {
            path: path.into(),
            before: None,
            after: None,
        };
        if !self.options.prune {
            self.change(Action::KeepStale, step);
            return Ok(());
        }
        let Some(bytes) = read_if_exists(self.root, path, MAX_INPUT)? else {
            return Ok(());
        };
        let action = if digest(&bytes) == record.sha256 {
            Action::Remove
        } else {
            Action::Conflict
        };
        step.before = Some(bytes);
        self.change(action, step);
        Ok(())
    }

    fn scaffold(&mut self, export: &Export) -> Result<()> {
        for (path, bytes) in &export.scaffold {
            let before = read_if_exists(self.root, path, MAX_INPUT)?;
            let action = if before.is_some() {
                Action::KeepHandwritten
            } else {
                Action::Create
            };
            self.change(
                action,
                Step {
                    path: path.clone(),
                    before,
                    after: Some(bytes.clone()),
                },
            );
        }
        Ok(())
    }

    fn manifest(&mut self) -> Result<()> {
        let mut json = serde_json::to_vec_pretty(&self.plan.manifest)?;
        json.push(b'\n');
        ensure!(
            json.len() as u64 <= MANIFEST_LIMIT,
            "export manifest exceeds size limit"
        );
        let before = read_if_exists(self.root, MANIFEST, MANIFEST_LIMIT)?;
        if before.as_ref() != Some(&json) {
            let action = if before.is_none() {
                Action::Create
            } else {
                Action::Update
            };
            self.change(
                action,
                Step {
                    path: MANIFEST.into(),
                    before,
                    after: Some(json),
                },
            );
        }
        Ok(())
    }

    fn change(&mut self, action: Action, step: Step) {
        let mutate = matches!(action, Action::Create | Action::Update | Action::Remove);
        let show = self.options.diff && (mutate || matches!(action, Action::Conflict));
        let diff = show.then(|| unified(&step.path, step.before.as_deref(), step.after.as_deref()));
        self.plan.changes.push(Change {
            path: step.path.clone(),
            action,
            diff,
        });
        if mutate {
            self.plan.steps.push(step);
        }
    }
}

fn generated_action(before: Option<&[u8]>, desired: &[u8], previous: Option<&Record>) -> Action {
    match (before, previous) {
        (None, _) => Action::Create,
        (Some(current), _) if current == desired => Action::Unchanged,
        (Some(current), Some(record)) if digest(current) == record.sha256 => Action::Update,
        _ => Action::Conflict,
    }
}

fn unified(path: &str, before: Option<&[u8]>, after: Option<&[u8]>) -> String {
    let old = before.unwrap_or_default();
    let new = after.unwrap_or_default();
    if can_diff(path, old.len().max(new.len()))
        && let (Ok(old), Ok(new)) = (std::str::from_utf8(old), std::str::from_utf8(new))
    {
        let prior = if before.is_none() {
            "/dev/null".into()
        } else {
            format!("a/{path}")
        };
        let next = if after.is_none() {
            "/dev/null".into()
        } else {
            format!("b/{path}")
        };
        return TextDiff::from_lines(old, new)
            .unified_diff()
            .header(&prior, &next)
            .to_string();
    }
    format!("{path}: {} → {} bytes", old.len(), new.len())
}

fn can_diff(path: &str, size: usize) -> bool {
    let extension = Path::new(path)
        .extension()
        .and_then(|suffix| suffix.to_str());
    size <= 256 * 1024 && matches!(extension, Some("slint" | "json" | "rs" | "toml"))
}

fn managed(path: &str) -> bool {
    if path == "ui/app.slint" {
        return true;
    }
    if let Some(name) = path.strip_prefix("assets/") {
        return content_addressed_asset(name);
    }
    ["components", "screens", "themes"].iter().any(|prefix| {
        path.strip_prefix(&format!("ui/generated/{prefix}/"))
            .and_then(|name| name.strip_suffix(".slint"))
            .is_some_and(valid_stem)
    })
}

fn content_addressed_asset(name: &str) -> bool {
    let Some((hash, ext)) = name.rsplit_once('.') else {
        return false;
    };
    let format = matches!(ext, "svg" | "png" | "jpg" | "webp" | "ttf" | "otf");
    let hash_bytes = hash.bytes().all(|b| b.is_ascii_hexdigit());
    format && hash.len() == 64 && hash_bytes
}

fn valid_stem(stem: &str) -> bool {
    !stem.is_empty()
        && stem
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

pub fn safe_target(root: &Path, relative: &str) -> Result<PathBuf> {
    ensure!(
        !relative.contains(['\\', ':']),
        "unsafe export path {relative:?}"
    );
    let path = Path::new(relative);
    for component in path.components() {
        ensure!(
            matches!(component, Component::Normal(_)),
            "unsafe export path {relative:?}"
        );
    }
    let path = root.join(path);
    check_dir_tree(path.parent().context("missing output parent")?)?;
    match fs::symlink_metadata(&path) {
        Ok(meta) => ensure!(
            meta.is_file() && !meta.file_type().is_symlink(),
            "output is not a regular file: {}",
            path.display()
        ),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    Ok(path)
}

fn read_if_exists(root: &Path, relative: &str, limit: u64) -> Result<Option<Vec<u8>>> {
    let file = safe_target(root, relative)?;
    if file.exists() {
        Ok(Some(read_bounded(&file, limit)?))
    } else {
        Ok(None)
    }
}

fn check_dir_tree(path: &Path) -> Result<()> {
    for ancestor in path.ancestors().filter(|p| !p.as_os_str().is_empty()) {
        match fs::symlink_metadata(ancestor) {
            Ok(meta) if !meta.file_type().is_symlink() && meta.is_dir() => {}
            Ok(_) => bail!(
                "output parent is a symlink or is not a directory: {}",
                ancestor.display()
            ),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}
