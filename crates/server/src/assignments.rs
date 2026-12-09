//! Manual intake and replies for an existing bot. Neither starts a session.

use std::collections::HashSet;
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

use pi_rpc::remote::relay::{
    AssignmentState, BOT_ASSIGNMENT_BYTES_LIMIT, BOT_ASSIGNMENT_LIMIT,
    BOT_ASSIGNMENT_REPLY_BYTES_LIMIT, BOT_ASSIGNMENT_REPLY_LIMIT, BotAssignment,
    BotAssignmentReply,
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

fn read_history(
    path: &Path,
    limit: usize,
    read_error: &str,
    invalid: &str,
) -> Result<Option<Vec<u8>>, String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if !metadata.is_file() => return Err(read_error.into()),
        Ok(_) => {}
        Err(error)
            if error.kind() == ErrorKind::NotFound && path.parent().is_some_and(Path::is_dir) =>
        {
            return Ok(None);
        }
        Err(_) => return Err(read_error.into()),
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(|_| read_error)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| read_error)?;
    if bytes.len() > limit {
        return Err(invalid.into());
    }
    Ok(Some(bytes))
}

pub fn list(path: &Path, bot_id: &str) -> Result<Vec<BotAssignment>, String> {
    let Some(bytes) = read_history(path, BOT_ASSIGNMENT_BYTES_LIMIT, READ_ERROR, INVALID)? else {
        return Ok(Vec::new());
    };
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

const REPLY_READ_ERROR: &str = "could not read private bot assignment replies";
const REPLY_INVALID: &str = "private bot assignment reply storage is invalid";
const REPLY_SAVE_ERROR: &str = "could not save private bot assignment reply";

fn reply_path(history: &Path) -> PathBuf {
    history.with_extension("replies.json")
}

// Call under the assignment lock: both snapshots must agree on which
// assignments exist, including when another client submits and then replies.
fn read_replies(
    history: &Path,
    bot_id: &str,
    assignment_id: &str,
) -> Result<Vec<BotAssignmentReply>, String> {
    let assignments = list(history, bot_id)?;
    let ids: HashSet<_> = assignments
        .iter()
        .map(|assignment| assignment.id.as_str())
        .collect();
    if !ids.contains(assignment_id) {
        return Err("private bot assignment not found".into());
    }
    let Some(bytes) = read_history(
        &reply_path(history),
        BOT_ASSIGNMENT_REPLY_BYTES_LIMIT,
        REPLY_READ_ERROR,
        REPLY_INVALID,
    )?
    else {
        return Ok(Vec::new());
    };
    let replies: Vec<BotAssignmentReply> =
        serde_json::from_slice(&bytes).map_err(|_| REPLY_INVALID)?;
    let mut keys = HashSet::new();
    if replies.len() > BOT_ASSIGNMENT_REPLY_LIMIT
        || !replies.iter().all(|reply| {
            reply.valid_for(bot_id)
                && ids.contains(reply.assignment_id.as_str())
                && keys.insert((&reply.assignment_id, &reply.reply_id))
        })
    {
        return Err(REPLY_INVALID.into());
    }
    Ok(replies)
}

pub fn list_replies(
    history: &Path,
    bot_id: &str,
    assignment_id: &str,
) -> Result<Vec<BotAssignmentReply>, String> {
    let mut replies = read_replies(history, bot_id, assignment_id)?;
    replies.retain(|reply| reply.assignment_id == assignment_id);
    Ok(replies)
}

pub fn append_reply(
    history: &Path,
    reply: BotAssignmentReply,
) -> Result<BotAssignmentReply, String> {
    let mut replies = read_replies(history, &reply.bot_id, &reply.assignment_id)?;
    if let Some(position) = replies.iter().position(|saved| {
        saved.assignment_id == reply.assignment_id && saved.reply_id == reply.reply_id
    }) {
        return Ok(replies.swap_remove(position));
    }
    if replies.len() == BOT_ASSIGNMENT_REPLY_LIMIT {
        return Err(format!(
            "at most {BOT_ASSIGNMENT_REPLY_LIMIT} assignment replies can be stored per private bot"
        ));
    }
    replies.push(reply);
    let json = serde_json::to_string(&replies).map_err(|_| REPLY_SAVE_ERROR)?;
    saved::write_private(&reply_path(history), &json).map_err(|_| REPLY_SAVE_ERROR)?;
    Ok(replies.pop().expect("the new reply was just added"))
}
