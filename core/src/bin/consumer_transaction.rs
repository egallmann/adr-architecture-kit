//! Internal native executor for the guarded consumer journal.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Preimages = BTreeMap<String, Option<Vec<u8>>>;
const LOCK: &str = ".adr-kit/guarded-consumer.lock";
const JOURNAL: &str = ".adr-kit/guarded-consumer-journal";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    preimages: Preimages,
    writes: Vec<WriteTarget>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WriteTarget {
    relative_path: String,
    content: Vec<u8>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    relative_path: String,
    operation: String,
    backup: Option<String>,
    staged: String,
    before_sha256: Option<String>,
    applied_sha256: String,
}

fn error(message: impl Into<String>) -> Box<dyn std::error::Error> {
    io::Error::other(message.into()).into()
}

fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err.into()),
    }
}

fn emit(event: &str, path: &Path) -> Result<()> {
    let mut out = io::stdout().lock();
    writeln!(out, "{}", serde_json::json!({"event":event,"path":path}))?;
    out.flush()?;
    Ok(())
}

fn approval(input: &mut impl BufRead, requirement: &str) -> Result<()> {
    let mut line = String::new();
    input.read_line(&mut line)?;
    if line.trim() != requirement {
        return Err(error(format!("{requirement} was not supplied")));
    }
    Ok(())
}

fn checked(root: &Path, relative: &str) -> Result<PathBuf> {
    let mut path = root.to_path_buf();
    for part in relative.split('/') {
        if matches!(part, "" | "." | "..")
            || part.contains(['\\', '\0'])
            || cfg!(windows) && (part.contains(':') || part.ends_with([' ', '.']))
        {
            return Err(error(format!("invalid transaction path: {relative}")));
        }
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(_) if fs::canonicalize(&path)? != path => {
                return Err(error(format!("aliased transaction path: {relative}")));
            }
            Ok(_) => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
    }
    Ok(path)
}

fn target(root: &Path, relative: &str) -> Result<PathBuf> {
    let path = checked(root, relative)?;
    let key = path_key(relative);
    for reserved in [LOCK, JOURNAL] {
        if key == reserved
            || key
                .strip_prefix(reserved)
                .is_some_and(|suffix| suffix.starts_with('/'))
            || reserved
                .strip_prefix(&key)
                .is_some_and(|suffix| suffix.starts_with('/'))
        {
            return Err(error(format!(
                "transaction infrastructure is reserved: {relative}"
            )));
        }
    }
    Ok(path)
}

fn path_key(relative: &str) -> String {
    if cfg!(windows) {
        relative.to_lowercase()
    } else {
        relative.into()
    }
}

fn lease(root: &Path) -> Result<File> {
    let path = checked(root, LOCK)?;
    fs::create_dir_all(path.parent().unwrap())?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => {
            Err(error("another guarded writer or recovery holds the lease"))
        }
        Err(TryLockError::Error(err)) => Err(err.into()),
    }
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn verify(root: &Path, preimages: &Preimages) -> Result<()> {
    for (relative, expected) in preimages {
        if &read(&checked(root, relative)?)? != expected {
            return Err(error(format!("stale transaction preimage: {relative}")));
        }
    }
    Ok(())
}

fn write(path: &Path, content: &[u8]) -> Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(path, content)?;
    Ok(())
}

fn replace(journal: &Path, path: &Path, content: &[u8]) -> Result<()> {
    let pending = checked(journal, ".pending")?;
    write(&pending, content)?;
    fs::rename(&pending, path)?;
    Ok(())
}

fn copy_scope(root: &Path, overlay: &Path, relative: &str) -> Result<()> {
    let path = checked(root, relative)?;
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.is_dir() => {
            fs::create_dir_all(checked(overlay, relative)?)?;
            for member in fs::read_dir(path)? {
                let name = member?
                    .file_name()
                    .into_string()
                    .map_err(|_| error("non-UTF-8 source path"))?;
                copy_scope(root, overlay, &format!("{relative}/{name}"))?;
            }
        }
        Ok(metadata) if metadata.is_file() => {
            write(&checked(overlay, relative)?, &fs::read(path)?)?
        }
        Ok(_) => return Err(error(format!("unsupported scope entry: {relative}"))),
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(err.into()),
    }
    Ok(())
}

fn state(journal: &Path) -> Result<Option<Vec<u8>>> {
    read(&checked(journal, "state")?)
}

fn remove_journal(root: &Path) -> Result<()> {
    let journal = checked(root, JOURNAL)?;
    match fs::remove_dir_all(journal) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err.into()),
    }
}

fn recover(root: &Path, journal: &Path) -> Result<()> {
    match state(journal)?.as_deref() {
        None | Some(b"committed" | b"recovered") => return remove_journal(root),
        Some(b"committing") => {}
        _ => return Err(error("unrecognized guarded journal state")),
    }
    let manifest: Vec<Entry> =
        serde_json::from_slice(&fs::read(checked(journal, "manifest.json")?)?)?;
    if manifest.is_empty() {
        return Err(error("incomplete guarded journal"));
    }
    let mut seen = BTreeSet::new();
    let mut changes = Vec::new();
    for entry in manifest.into_iter().rev() {
        let path = target(root, &entry.relative_path)?;
        if !seen.insert(path_key(&entry.relative_path))
            || entry.staged != format!("staging/{}", entry.relative_path)
        {
            return Err(error("inconsistent guarded journal"));
        }
        let original = match (
            &entry.backup,
            &entry.before_sha256,
            entry.operation.as_str(),
        ) {
            (Some(relative), Some(expected), "update")
                if *relative == format!("backups/{}", entry.relative_path) =>
            {
                let old = fs::read(checked(journal, relative)?)?;
                if digest(&old) != *expected {
                    return Err(error(format!(
                        "recovery backup mismatch: {}",
                        entry.relative_path
                    )));
                }
                Some(old)
            }
            (None, None, "create") => None,
            _ => return Err(error("inconsistent guarded journal")),
        };
        let current = read(&path)?;
        if current == original {
            continue;
        }
        if current.as_deref().map(digest).as_deref() != Some(entry.applied_sha256.as_str()) {
            return Err(error(format!(
                "recovery preimage conflict: {}",
                entry.relative_path
            )));
        }
        changes.push((path, original));
    }
    for (path, original) in changes {
        if let Some(original) = original {
            replace(journal, &path, &original)?;
        } else {
            fs::remove_file(path)?;
        }
    }
    replace(journal, &journal.join("state"), b"recovered")?;
    remove_journal(root)
}

fn execute(root: &Path, journal: &Path, mut plan: Plan, input: &mut impl BufRead) -> Result<()> {
    let overlay = journal.join("post-state");
    fs::create_dir(&overlay)?;
    for relative in ["adrs", "PROJECT.yaml", "ROADMAP.md"] {
        copy_scope(root, &overlay, relative)?;
    }
    for (relative, prior) in &plan.preimages {
        if let Some(prior) = prior {
            write(&checked(&overlay, relative)?, prior)?;
        }
    }
    let mut manifest = Vec::new();
    for item in &plan.writes {
        let relative = &item.relative_path;
        let staged = format!("staging/{relative}");
        write(&checked(journal, &staged)?, &item.content)?;
        write(&checked(&overlay, relative)?, &item.content)?;
        let prior = plan.preimages[relative].as_deref();
        let backup = prior.map(|_| format!("backups/{relative}"));
        if let (Some(backup), Some(prior)) = (&backup, prior) {
            write(&checked(journal, backup)?, prior)?;
        }
        manifest.push(Entry {
            relative_path: relative.clone(),
            operation: if prior.is_some() {
                "update".into()
            } else {
                "create".into()
            },
            backup,
            staged,
            before_sha256: prior.map(digest),
            applied_sha256: digest(&item.content),
        });
    }
    emit("staged", &overlay)?;
    approval(input, "staged-valid")?;
    verify(root, &plan.preimages)?;
    write(
        &journal.join("manifest.json"),
        &serde_json::to_vec(&manifest)?,
    )?;
    replace(journal, &journal.join("state"), b"committing")?;
    for (item, entry) in plan.writes.into_iter().zip(manifest) {
        verify(root, &plan.preimages)?;
        let destination = target(root, &item.relative_path)?;
        fs::create_dir_all(destination.parent().unwrap())?;
        fs::rename(checked(journal, &entry.staged)?, destination)?;
        plan.preimages
            .insert(item.relative_path, Some(item.content));
    }
    verify(root, &plan.preimages)?;
    emit("applied", root)?;
    approval(input, "applied-valid")?;
    verify(root, &plan.preimages)?;
    replace(journal, &journal.join("state"), b"committed")?;
    // A committed write remains successful if a later process must clean up the journal.
    let _ = remove_journal(root);
    Ok(())
}

fn apply(root: &Path, journal: &Path, input: &mut impl BufRead) -> Result<()> {
    let mut line = String::new();
    input.read_line(&mut line)?;
    let plan: Plan = serde_json::from_str(&line)?;
    let mut seen = BTreeSet::new();
    for item in &plan.writes {
        target(root, &item.relative_path)?;
        if !plan.preimages.contains_key(&item.relative_path)
            || !seen.insert(path_key(&item.relative_path))
        {
            return Err(error(format!(
                "invalid guarded write: {}",
                item.relative_path
            )));
        }
    }
    for key in &seen {
        if key
            .match_indices('/')
            .any(|(index, _)| seen.contains(&key[..index]))
        {
            return Err(error(format!("guarded write targets overlap: {key}")));
        }
    }
    if plan.writes.is_empty() {
        return verify(root, &plan.preimages);
    }
    let _lease = lease(root)?;
    verify(root, &plan.preimages)?;
    match fs::create_dir(journal) {
        Ok(()) => {}
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
            return Err(error("guarded transaction requires explicit recovery"));
        }
        Err(err) => return Err(err.into()),
    }
    if let Err(err) = execute(root, journal, plan, input) {
        recover(root, journal)?;
        return Err(err);
    }
    Ok(())
}

fn run() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let operation = args
        .next()
        .ok_or_else(|| error("transaction operation is required"))?;
    let root = fs::canonicalize(
        args.next()
            .ok_or_else(|| error("consumer root is required"))?,
    )?;
    if !root.is_dir() || args.next().is_some() {
        return Err(error("expected one existing consumer root"));
    }
    let journal = checked(&root, JOURNAL)?;
    if operation == "apply" {
        apply(&root, &journal, &mut io::stdin().lock())
    } else if operation == "recover" {
        let _lease = lease(&root)?;
        recover(&root, &journal)
    } else {
        Err(error("unknown consumer transaction operation"))
    }
}

fn main() -> Result<()> {
    run()
}
