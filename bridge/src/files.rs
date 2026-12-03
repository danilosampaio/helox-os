//! What the desktop may ask about files and folders.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::Serialize;
use serde_json::{json, Value};

/// A text file is read up to this size; a bigger one comes cut, and says so.
const READ_LIMIT: u64 = 1024 * 1024;

#[derive(Serialize)]
struct Entry {
    name: String,
    /// "dir", "file" or "other".
    kind: &'static str,
    size: u64,
    /// Seconds since 1970, when the file system tells.
    modified: Option<u64>,
}

pub fn list(path: &str) -> io::Result<Value> {
    let path = fs::canonicalize(path)?;
    let mut entries = Vec::new();
    for entry in fs::read_dir(&path)? {
        let entry = entry?;
        // Followed, so that a link to a folder opens as a folder; a broken link is listed as "other".
        let meta = fs::metadata(entry.path()).or_else(|_| entry.metadata());
        let (kind, size, modified) = match &meta {
            Ok(meta) => (
                if meta.is_dir() { "dir" } else if meta.is_file() { "file" } else { "other" },
                meta.len(),
                meta.modified().ok().and_then(|at| at.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()),
            ),
            Err(_) => ("other", 0, None),
        };
        entries.push(Entry { name: entry.file_name().to_string_lossy().into_owned(), kind, size, modified });
    }
    // Folders first, then by name, capitals and small letters together.
    entries.sort_by(|a, b| (a.kind != "dir", a.name.to_lowercase()).cmp(&(b.kind != "dir", b.name.to_lowercase())));
    Ok(json!({ "path": path, "parent": path.parent(), "entries": entries }))
}

pub fn read(path: &str) -> io::Result<Value> {
    let file = fs::File::open(path)?;
    let size = file.metadata()?.len();
    let mut bytes = Vec::new();
    file.take(READ_LIMIT).read_to_end(&mut bytes)?;
    // Not text when it holds a zero byte or is not UTF-8: an editor must not write such a file back.
    // (A file cut at the limit may end inside a letter, which is no sign of anything.)
    let text = std::str::from_utf8(&bytes);
    let binary = bytes.contains(&0) || text.as_ref().is_err_and(|error| error.error_len().is_some());
    Ok(json!({ "text": String::from_utf8_lossy(&bytes), "size": size, "truncated": size > READ_LIMIT, "binary": binary }))
}

/// A file as it is, whatever is in it: for what is shown and not edited, a picture for one. As the text of
/// its bytes in base64, and only up to a size that a page can hold.
pub fn bytes(path: &str) -> io::Result<Value> {
    const LIMIT: u64 = 32 * 1024 * 1024;
    if fs::metadata(path)?.len() > LIMIT {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "the file is too big to be shown"));
    }
    Ok(json!({ "base64": crate::connection::base64(&fs::read(path)?) }))
}

pub fn write(path: &str, text: &str) -> io::Result<Value> {
    fs::write(path, text)?;
    Ok(Value::Null)
}

pub fn make_dir(path: &str) -> io::Result<Value> {
    fs::create_dir(path)?;
    Ok(Value::Null)
}

pub fn rename(from: &str, to: &str) -> io::Result<Value> {
    // Never over something that is already there.
    if Path::new(to).exists() {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, "the destination already exists"));
    }
    fs::rename(from, to)?;
    Ok(Value::Null)
}

/// A copy of a file, or of a folder with all that is in it, under a name that is not taken.
pub fn copy(from: &str, to: &str) -> io::Result<Value> {
    let (from, to) = (Path::new(from), Path::new(to));
    if to.exists() {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, "the destination already exists"));
    }
    // A folder copied into itself would never end.
    if fs::canonicalize(to.parent().unwrap_or(Path::new("/")))?.starts_with(fs::canonicalize(from)?) && from.is_dir() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "a folder cannot be copied into itself"));
    }
    copy_all(from, to)?;
    Ok(Value::Null)
}

fn copy_all(from: &Path, to: &Path) -> io::Result<()> {
    // A link is followed: the copy holds what it pointed to.
    if !fs::metadata(from)?.is_dir() {
        return fs::copy(from, to).map(|_| ());
    }
    fs::create_dir(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        copy_all(&entry.path(), &to.join(entry.file_name()))?;
    }
    Ok(())
}

/// Removes a file, or a folder: one with things in it only when `all` says so.
pub fn remove(path: &str, all: bool) -> io::Result<Value> {
    let target = PathBuf::from(path);
    if fs::symlink_metadata(&target)?.is_dir() {
        if all {
            fs::remove_dir_all(&target)?;
        } else {
            fs::remove_dir(&target)?;
        }
    } else {
        fs::remove_file(&target)?;
    }
    Ok(Value::Null)
}
