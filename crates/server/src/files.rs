//! `fs_list` and `fs_read`: a remote tab's Files reads this machine's
//! folders and files for its owner, and only reads them. A folder lists as
//! the app's tree lists its own (`pi_rpc::remote::relay::listing`), and a
//! file reads its first bytes up to the limit asked; nothing here writes,
//! creates, renames or deletes. Blocking I/O: the caller runs each on a
//! thread of its own.

use std::io::Read as _;
use std::path::Path;
use std::time::UNIX_EPOCH;

use pi_rpc::remote::relay::{FOLDER_LIMIT, FsEntry, FsFile, listing};

/// The folder `path`'s entries, at most [`FOLDER_LIMIT`]: ignored ones only
/// with `show_ignored`, marked; why not when it isn't a folder here.
pub fn list(path: &str, show_ignored: bool) -> Result<Vec<FsEntry>, String> {
    let meta = std::fs::metadata(path).map_err(|error| format!("{path}: {error}"))?;
    if !meta.is_dir() {
        return Err(format!("{path} is not a folder"));
    }
    Ok(listing::list_dir(Path::new(path), show_ignored)
        .into_iter()
        .take(FOLDER_LIMIT)
        .map(|entry| FsEntry {
            name: entry.name,
            is_dir: entry.is_dir,
            hidden: entry.hidden,
            ignored: entry.ignored,
        })
        .collect())
}

/// The file `path`'s size, when it was last written and its first `limit`
/// bytes; why not when it isn't a file here (a folder is refused).
pub fn read(path: &str, limit: u64) -> Result<FsFile, String> {
    let failed = |error: std::io::Error| format!("{path}: {error}");
    let file = std::fs::File::open(path).map_err(failed)?;
    let meta = file.metadata().map_err(failed)?;
    if meta.is_dir() {
        return Err(format!("{path} is a folder, not a file"));
    }
    let mut data = Vec::new();
    file.take(limit).read_to_end(&mut data).map_err(failed)?;
    Ok(FsFile {
        len: meta.len(),
        modified: meta
            .modified()
            .ok()
            .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
            .map(|since| since.as_millis() as u64),
        truncated: (data.len() as u64) < meta.len(),
        data,
    })
}
