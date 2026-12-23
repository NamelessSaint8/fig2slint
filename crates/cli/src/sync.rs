use crate::bridge::read_bounded;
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
    io::Write,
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

pub fn plan(
    root: &Path,
    previous: &Manifest,
    export: &Export,
    prune: bool,
    diff: bool,
) -> Result<Plan> {
    check_dir_tree(root)?;
    let mut plan = Plan {
        changes: vec![],
        steps: vec![],
        manifest: Manifest {
            format: FORMAT,
            symbols: previous.symbols.clone(),
            files: if prune {
                BTreeMap::new()
            } else {
                previous.files.clone()
            },
            screens: if export.files.contains_key("ui/app.slint") || prune {
                export.screens.clone()
            } else {
                previous.screens.clone()
            },
        },
    };
    plan.manifest.symbols.extend(export.symbols.clone());
    for (path, bytes) in &export.files {
        ensure!(managed(path), "refusing to manage {path}");
        let old = read_if_exists(root, path, MAX_INPUT)?;
        let hash = digest(bytes);
        let same = old.as_ref().is_some_and(|v| v == bytes);
        let action = match (&old, previous.files.get(path)) {
            _ if same => Action::Unchanged,
            (None, _) => Action::Create,
            (Some(old), Some(record)) if digest(old) == record.sha256 => Action::Update,
            _ => Action::Conflict,
        };
        plan.change(path, action, old, Some(bytes.clone()), diff);
        let node = export
            .owners
            .get(path)
            .cloned()
            .unwrap_or_else(|| "asset".into());
        plan.manifest
            .files
            .insert(path.clone(), Record { node, sha256: hash });
    }
    for (path, record) in &previous.files {
        if export.files.contains_key(path) {
            continue;
        }
        if !prune {
            plan.change(path, Action::KeepStale, None, None, false);
            continue;
        }
        let old = read_if_exists(root, path, MAX_INPUT)?;
        if let Some(old) = old {
            let action = if digest(&old) == record.sha256 {
                Action::Remove
            } else {
                Action::Conflict
            };
            plan.change(path, action, Some(old), None, diff);
        }
    }
    for (path, bytes) in &export.scaffold {
        let old = read_if_exists(root, path, MAX_INPUT)?;
        let action = if old.is_some() {
            Action::KeepHandwritten
        } else {
            Action::Create
        };
        plan.change(path, action, old, Some(bytes.clone()), diff);
    }
    let mut json = serde_json::to_vec_pretty(&plan.manifest)?;
    json.push(b'\n');
    ensure!(
        json.len() as u64 <= MANIFEST_LIMIT,
        "export manifest exceeds size limit"
    );
    let before = read_if_exists(root, MANIFEST, MANIFEST_LIMIT)?;
    if before.as_ref() != Some(&json) {
        let action = if before.is_none() {
            Action::Create
        } else {
            Action::Update
        };
        plan.change(MANIFEST, action, before, Some(json), diff);
    }
    Ok(plan)
}

impl Plan {
    fn change(
        &mut self,
        path: &str,
        action: Action,
        before: Option<Vec<u8>>,
        after: Option<Vec<u8>>,
        diff: bool,
    ) {
        let mutate = matches!(action, Action::Create | Action::Update | Action::Remove);
        let show = diff && (mutate || matches!(action, Action::Conflict));
        let diff = show.then(|| unified(path, before.as_deref(), after.as_deref()));
        self.changes.push(Change {
            path: path.into(),
            action,
            diff,
        });
        if mutate {
            self.steps.push(Step {
                path: path.into(),
                before,
                after,
            });
        }
    }

    pub fn apply(&self, root: &Path) -> Result<()> {
        ensure!(
            !self.conflicts(),
            "resolve generated-file conflicts before applying changes"
        );
        let staging = tempfile::Builder::new()
            .prefix(".fig2slint-stage-")
            .tempdir_in(root)?;
        let staged: Vec<_> = self
            .steps
            .iter()
            .map(|step| {
                let target = safe_target(root, &step.path)?;
                ensure!(
                    read_if_exists(root, &step.path, MAX_INPUT)? == step.before,
                    "{} changed while the export was being prepared",
                    step.path
                );
                let after = step
                    .after
                    .as_ref()
                    .map(|bytes| prepare(staging.path(), bytes))
                    .transpose()?;
                let before = step
                    .before
                    .as_ref()
                    .map(|bytes| prepare(staging.path(), bytes))
                    .transpose()?;
                Ok((step, target, after, before))
            })
            .collect::<Result<_>>()?;
        let mut completed = vec![];
        for (step, target, after, before) in staged {
            let result = (|| {
                ensure!(
                    read_if_exists(root, &step.path, MAX_INPUT)? == step.before,
                    "{} changed before it could be applied",
                    step.path
                );
                if let Some(file) = after {
                    fs::create_dir_all(target.parent().unwrap())?;
                    check_dir_tree(target.parent().unwrap())?;
                    if before.is_none() {
                        file.persist_noclobber(&target)?;
                    } else {
                        file.persist(&target)?;
                    }
                } else {
                    fs::remove_file(&target)?;
                }
                Ok(())
            })();
            if let Err(error) = result {
                let mut restore_errors = vec![];
                for (step, path, backup) in completed.into_iter().rev() {
                    let step: &Step = step;
                    let restore = (|| -> Result<()> {
                        ensure!(
                            read_if_exists(root, &step.path, MAX_INPUT)? == step.after,
                            "file changed after export; retained those edits"
                        );
                        match backup {
                            Some(backup) => fs::rename(backup, &path)?,
                            None => fs::remove_file(&path)?,
                        }
                        Ok(())
                    })();
                    if let Err(error) = restore {
                        restore_errors.push(format!("{path:?}: {error}"));
                    }
                }
                ensure!(
                    restore_errors.is_empty(),
                    "export failed at {target:?}: {error}; rollback errors: {restore_errors:?}"
                );
                return Err(error);
            }
            completed.push((
                step,
                target,
                before.map(tempfile::NamedTempFile::into_temp_path),
            ));
        }
        Ok(())
    }
}

fn prepare(root: &Path, bytes: &[u8]) -> Result<tempfile::NamedTempFile> {
    let mut file = tempfile::NamedTempFile::new_in(root)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    Ok(file)
}

fn unified(path: &str, before: Option<&[u8]>, after: Option<&[u8]>) -> String {
    let old = before.unwrap_or_default();
    let new = after.unwrap_or_default();
    if old.len().max(new.len()) <= 256 * 1024
        && (path.ends_with(".slint")
            || path.ends_with(".json")
            || path.ends_with(".rs")
            || path.ends_with(".toml"))
        && let Ok(old) = std::str::from_utf8(old)
        && let Ok(new) = std::str::from_utf8(new)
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

fn managed(path: &str) -> bool {
    if path == "ui/app.slint" {
        return true;
    }
    if let Some(name) = path.strip_prefix("assets/") {
        let Some((hash, ext)) = name.rsplit_once('.') else {
            return false;
        };
        return hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
            && matches!(ext, "svg" | "png" | "jpg" | "webp" | "ttf" | "otf");
    }
    ["components", "screens", "themes"].iter().any(|prefix| {
        path.strip_prefix(&format!("ui/generated/{prefix}/"))
            .and_then(|name| name.strip_suffix(".slint"))
            .is_some_and(|stem| {
                !stem.is_empty()
                    && stem
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            })
    })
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
