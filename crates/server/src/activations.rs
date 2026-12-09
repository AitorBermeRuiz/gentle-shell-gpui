//! Owner-configured daily intake and owner-admitted events. They only queue
//! work; the host then starts it once through the owner's start path.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use pi_rpc::remote::relay::{BotAssignment, BotDailyActivation};
use serde_json::{Value, json};

use crate::{assignments, paths::Paths, saved};

const READ_ERROR: &str = "could not read private bot daily activation";
const INVALID: &str = "private bot daily activation storage is invalid";
const SAVE_ERROR: &str = "could not save private bot daily activation";

pub fn utc_day() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        / 86_400
}

fn read_daily(path: &Path) -> Result<Option<(BotDailyActivation, u64)>, String> {
    // The existing assignment limit allows up to 6 bytes per escaped text byte.
    let Some(bytes) = assignments::read_history(path, 64 * 1024, READ_ERROR, INVALID)? else {
        return Ok(None);
    };
    let record: Value = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
    if record.is_null() {
        return Ok(None);
    }
    let daily = BotDailyActivation::parse(&record["daily"]).map_err(|_| INVALID)?;
    let next_day = record["nextDay"].as_u64().ok_or(INVALID)?;
    Ok(Some((daily, next_day)))
}

fn save_daily(path: &Path, daily: Option<(&BotDailyActivation, u64)>) -> Result<(), String> {
    let json = daily.map_or(
        Value::Null,
        |(daily, next_day)| json!({"daily": daily, "nextDay": next_day}),
    );
    saved::write_private(path, &json.to_string())
        .and_then(|()| saved::sync_parent(path))
        .map_err(|_| SAVE_ERROR.into())
}

// The host holds the assignment lock for the entry points below.
pub fn current(paths: &Paths, bot_id: &str) -> Result<Option<BotDailyActivation>, String> {
    assignments::definition(paths, bot_id)?;
    Ok(read_daily(&paths.bot_daily(bot_id))?.map(|(daily, _)| daily))
}

pub fn configure(
    paths: &Paths,
    bot_id: &str,
    daily: Option<&BotDailyActivation>,
    today: u64,
) -> Result<(), String> {
    assignments::definition(paths, bot_id)?;
    let path = paths.bot_daily(bot_id);
    let stored = read_daily(&path)?;
    let record = daily.map(|daily| {
        // Editing text for the same work doesn't reset the checkpoint.
        let next_day = stored
            .filter(|(old, _)| old.work_key == daily.work_key)
            .map_or(today + 1, |(_, next_day)| next_day);
        (daily, next_day)
    });
    save_daily(&path, record)
}

fn queue(
    history: &Path,
    bot_id: &str,
    work_key: &str,
    occurrence_id: &str,
    text: String,
    running: &dyn Fn(&str, Option<&str>) -> bool,
) -> Result<BotAssignment, String> {
    // The occurrence and assignment are one atomic record. This submission
    // key is shared by the daily pass and event intake, not derived from text.
    let assignment = assignments::submit(
        history,
        bot_id.to_owned(),
        format!("activation:{work_key}:{occurrence_id}"),
        text,
        running,
    )?;
    // In particular, sync a replay as well: the previous process may have
    // stopped after rename and before syncing the directory.
    saved::sync_parent(history).map_err(|_| "could not sync private bot activation assignment")?;
    Ok(assignment)
}

pub fn admit_event(
    paths: &Paths,
    bot_id: &str,
    work_key: &str,
    occurrence_id: &str,
    text: String,
    running: &dyn Fn(&str, Option<&str>) -> bool,
) -> Result<BotAssignment, String> {
    let history = assignments::history_path(paths, bot_id)?;
    queue(&history, bot_id, work_key, occurrence_id, text, running)
}

/// Reconcile a configured bot oldest first, adding each day's work to
/// `queued`. On error, leave the first unfinished day's checkpoint in place.
/// A crash between the history save and checkpoint save replays the same
/// submission key, not another job.
pub fn reconcile(
    paths: &Paths,
    bot_id: &str,
    today: u64,
    queued: &mut Vec<BotAssignment>,
    running: &dyn Fn(&str, Option<&str>) -> bool,
) -> Result<(), String> {
    let path = paths.bot_daily(bot_id);
    let Some((daily, next_day)) = read_daily(&path)? else {
        return Ok(());
    };
    let history = paths.bot_assignments(bot_id);
    for day in next_day..=today {
        queued.push(queue(
            &history,
            bot_id,
            &daily.work_key,
            &format!("utc-{day}"),
            daily.text.clone(),
            running,
        )?);
        save_daily(&path, Some((&daily, day + 1)))?;
    }
    Ok(())
}
