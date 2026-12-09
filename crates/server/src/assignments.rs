//! Manual intake for an existing bot. An assignment never starts a session.

use std::collections::HashSet;
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

use pi_rpc::remote::relay::{
    AssignmentState, BOT_ASSIGNMENT_BYTES_LIMIT, BOT_ASSIGNMENT_LIMIT, BotAssignment,
};

use crate::{bots, paths::Paths, saved};

const READ_ERROR: &str = "could not read private bot assignments";
const INVALID: &str = "private bot assignment storage is invalid";
const SAVE_ERROR: &str = "could not save private bot assignment";

pub fn history_path(paths: &Paths, bot_id: &str) -> Result<PathBuf, String> {
    if !paths.dir.is_dir() {
        return Err(READ_ERROR.into());
    }
    // Definitions are append-only and replaced atomically. Checking a
    // snapshot does not need the session lock or the assignment write lock.
    if !bots::list(&paths.bots())?
        .iter()
        .any(|bot| bot.id == bot_id)
    {
        return Err("private bot not found".into());
    }
    Ok(paths.bot_assignments(bot_id))
}

pub fn list(path: &Path, bot_id: &str) -> Result<Vec<BotAssignment>, String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if !metadata.is_file() => return Err(READ_ERROR.into()),
        Ok(_) => {}
        Err(error)
            if error.kind() == ErrorKind::NotFound && path.parent().is_some_and(Path::is_dir) =>
        {
            return Ok(Vec::new());
        }
        Err(_) => return Err(READ_ERROR.into()),
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(|_| READ_ERROR)?
        .take(BOT_ASSIGNMENT_BYTES_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| READ_ERROR)?;
    if bytes.len() > BOT_ASSIGNMENT_BYTES_LIMIT {
        return Err(INVALID.into());
    }
    let assignments: Vec<BotAssignment> = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
    let mut ids = HashSet::new();
    let mut submissions = HashSet::new();
    if assignments.len() > BOT_ASSIGNMENT_LIMIT
        || !assignments.iter().all(|assignment| {
            assignment.valid_for(bot_id)
                && ids.insert(&assignment.id)
                && submissions.insert(&assignment.submission_id)
        })
    {
        return Err(INVALID.into());
    }
    Ok(assignments)
}

/// The host serializes these read-modify-write operations. A replay neither
/// writes the file nor looks at the text to identify the original work.
pub fn submit(
    path: &Path,
    bot_id: String,
    submission_id: String,
    text: String,
) -> Result<BotAssignment, String> {
    let mut assignments = list(path, &bot_id)?;
    if let Some(position) = assignments
        .iter()
        .position(|assignment| assignment.submission_id == submission_id)
    {
        return Ok(assignments.swap_remove(position));
    }
    if assignments.len() == BOT_ASSIGNMENT_LIMIT {
        return Err(format!(
            "at most {BOT_ASSIGNMENT_LIMIT} assignments can be stored per private bot"
        ));
    }
    let mut id = saved::new_id();
    while assignments.iter().any(|assignment| assignment.id == id) {
        id = saved::new_id();
    }
    assignments.push(BotAssignment {
        id,
        bot_id,
        submission_id,
        text,
        state: AssignmentState::Queued,
    });
    let json = serde_json::to_string(&assignments).map_err(|_| SAVE_ERROR)?;
    saved::write_private(path, &json).map_err(|_| SAVE_ERROR)?;
    Ok(assignments
        .pop()
        .expect("the new assignment was just added"))
}
