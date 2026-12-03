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
    Ok(json!({ "text": String::from_utf8_lossy(&bytes), "size": size, "truncated": size > READ_LIMIT }))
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

/// Removes a file, or a folder that is empty: a folder with things in it is refused.
pub fn remove(path: &str) -> io::Result<Value> {
    let target = PathBuf::from(path);
    if fs::symlink_metadata(&target)?.is_dir() {
        fs::remove_dir(&target)?;
    } else {
        fs::remove_file(&target)?;
    }
    Ok(Value::Null)
}
