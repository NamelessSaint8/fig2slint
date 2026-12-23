use super::{MAX_INPUT, Plan, Step, check_dir_tree, read_if_exists, safe_target};
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::{NamedTempFile, TempPath};

impl Plan {
    pub fn apply(&self, root: &Path) -> Result<()> {
        ensure!(
            !self.conflicts(),
            "resolve generated-file conflicts before applying changes"
        );
        let directory = tempfile::Builder::new()
            .prefix(".fig2slint-stage-")
            .tempdir_in(root)?;
        let staged = self
            .steps
            .iter()
            .map(|step| Staged::new(step, root, directory.path()))
            .collect::<Result<Vec<_>>>()?;
        let mut completed: Vec<Applied<'_>> = Vec::new();
        for entry in staged {
            match entry.install(root) {
                Ok(applied) => completed.push(applied),
                Err(error) => return Err(rollback(root, completed, error)),
            }
        }
        Ok(())
    }
}

struct Staged<'a> {
    step: &'a Step,
    target: PathBuf,
    next: Option<NamedTempFile>,
    backup: Option<NamedTempFile>,
}

impl<'a> Staged<'a> {
    fn new(step: &'a Step, root: &Path, directory: &Path) -> Result<Self> {
        let target = safe_target(root, &step.path)?;
        check_current(root, &step.path, &step.before)?;
        Ok(Self {
            step,
            target,
            next: stage(directory, &step.after)?,
            backup: stage(directory, &step.before)?,
        })
    }

    fn install(self, root: &Path) -> Result<Applied<'a>> {
        check_current(root, &self.step.path, &self.step.before)?;
        let parent = self.target.parent().context("missing output parent")?;
        check_dir_tree(parent)?;
        fs::create_dir_all(parent)?;
        match (self.next, &self.backup) {
            (Some(file), None) => {
                file.persist_noclobber(&self.target)?;
            }
            (Some(file), Some(_)) => {
                file.persist(&self.target)?;
            }
            (None, _) => fs::remove_file(&self.target)?,
        }
        Ok(Applied {
            step: self.step,
            target: self.target,
            backup: self.backup.map(NamedTempFile::into_temp_path),
        })
    }
}

struct Applied<'a> {
    step: &'a Step,
    target: PathBuf,
    backup: Option<TempPath>,
}

impl Applied<'_> {
    fn restore(self, root: &Path) -> Result<()> {
        check_current(root, &self.step.path, &self.step.after)
            .context("file changed after export; retained those edits")?;
        match self.backup {
            Some(backup) => fs::rename(backup, &self.target)?,
            None => fs::remove_file(&self.target)?,
        }
        Ok(())
    }
}

fn rollback(root: &Path, completed: Vec<Applied<'_>>, error: anyhow::Error) -> anyhow::Error {
    let failures: Vec<_> = completed
        .into_iter()
        .rev()
        .filter_map(|entry| entry.restore(root).err())
        .collect();
    if failures.is_empty() {
        error
    } else {
        error.context(format!("rollback errors: {failures:?}"))
    }
}

fn check_current(root: &Path, path: &str, expected: &Option<Vec<u8>>) -> Result<()> {
    ensure!(
        read_if_exists(root, path, MAX_INPUT)? == *expected,
        "{path} changed during export"
    );
    Ok(())
}

fn stage(directory: &Path, bytes: &Option<Vec<u8>>) -> Result<Option<NamedTempFile>> {
    let Some(bytes) = bytes else {
        return Ok(None);
    };
    let mut file = NamedTempFile::new_in(directory)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    Ok(Some(file))
}
