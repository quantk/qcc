//! The repositories qcc cloned for reviews and what cleaning up does with them. Reviews
//! themselves are read in the app.

use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use clap::Subcommand;
use qcc_client::Client;
use qcc_client::protocol::methods::{
    CleanupFate, Empty, ReviewCleanup, ReviewCleanupParams, ReviewCleanupResult, ReviewClones,
    ReviewClonesResult,
};
use qcc_domain::ReviewState;

use crate::{out, print_json};

const DAY_MS: u64 = 24 * 60 * 60 * 1000;

#[derive(Subcommand)]
pub(crate) enum ReviewCommand {
    /// The repositories qcc cloned for reviews and the reviews whose change is merged or
    /// closed: what each takes on the disk and what becomes of it.
    Clones,
    /// Delete now what the daemon deletes by itself every few hours: the directories of
    /// reviews whose change is merged or closed (their threads are archived), and clones
    /// not used for as long as the settings say (`qcc settings reviews`). What has
    /// uncommitted work or commits of its own stays.
    Cleanup {
        /// Only say what would be deleted. The servers are not asked how changes stand.
        #[arg(long)]
        dry_run: bool,
        /// Leave the reviews whose change was seen merged or closed less than a day ago,
        /// as the daemon does.
        #[arg(long, conflicts_with = "dry_run")]
        due: bool,
    },
}

pub(crate) async fn run(
    client: &Client,
    command: ReviewCommand,
    json: bool,
) -> anyhow::Result<ExitCode> {
    match command {
        ReviewCommand::Clones => {
            let result = client.call::<ReviewClones>(Empty {}).await?;
            if json {
                print_json(&result)?;
            } else {
                print_clones(&result, now_ms());
            }
        }
        ReviewCommand::Cleanup { dry_run: true, .. } => {
            let result = client.call::<ReviewClones>(Empty {}).await?;
            if json {
                print_json(&result)?;
            } else {
                print_due(&result, now_ms());
            }
        }
        ReviewCommand::Cleanup { due, .. } => {
            let result =
                client.call::<ReviewCleanup>(ReviewCleanupParams { only_due: due }).await?;
            if json {
                print_json(&result)?;
            } else {
                print_cleaned(&result);
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn now_ms() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(now.as_millis()).unwrap_or(u64::MAX)
}

fn size(bytes: u64) -> String {
    let mut amount = bytes as f64;
    for unit in ["B", "KB", "MB"] {
        if amount < 1000.0 {
            return format!("{amount:.0} {unit}");
        }
        amount /= 1000.0;
    }
    format!("{amount:.1} GB")
}

fn count(count: u32, what: &str) -> String {
    match count {
        0 => format!("no {what}s"),
        1 => format!("1 {what}"),
        _ => format!("{count} {what}s"),
    }
}

fn fate(fate: &CleanupFate, now: u64) -> String {
    match fate {
        CleanupFate::Kept { reason } => format!("kept: {reason}"),
        CleanupFate::Due { at } if *at <= now => "will be deleted".to_owned(),
        CleanupFate::Due { at } => {
            let days = u32::try_from((at - now).div_ceil(DAY_MS)).unwrap_or(u32::MAX);
            format!("deleted in {} unless used", count(days, "day"))
        }
        CleanupFate::Cloning => "being cloned".to_owned(),
    }
}

fn print_clones(result: &ReviewClonesResult, now: u64) {
    if result.clones.is_empty() && result.ended.is_empty() {
        out("Nothing is cloned for reviews.");
    }
    for clone in &result.clones {
        let used = match u32::try_from(now.saturating_sub(clone.used_at) / DAY_MS) {
            Ok(0) => "used today".to_owned(),
            Ok(days) => format!("used {} ago", count(days, "day")),
            Err(_) => "never used".to_owned(),
        };
        let reviews = count(clone.open_reviews, "open review");
        out(format!("{}  {}  {reviews}, {used}", clone.repository, size(clone.bytes)));
        out(format!("  {}", clone.dir));
        out(format!("  {}", fate(&clone.fate, now)));
    }
    for review in &result.ended {
        let state = if review.state == ReviewState::Merged { "merged" } else { "closed" };
        out(format!(
            "{} {} {}  {}  {state}",
            review.repository,
            review.label,
            review.title,
            size(review.bytes)
        ));
        out(format!("  {}", review.thread_id));
        out(format!("  {}", fate(&review.fate, now)));
    }
}

fn print_due(result: &ReviewClonesResult, now: u64) {
    if result.frees == 0 {
        out("There is nothing to delete.");
        return;
    }
    for clone in &result.clones {
        if matches!(clone.fate, CleanupFate::Due { at } if at <= now) {
            out(format!("the clone of {}  {}", clone.repository, size(clone.bytes)));
        }
    }
    for review in &result.ended {
        if matches!(review.fate, CleanupFate::Due { .. }) {
            let of = format!("{} {}", review.repository, review.label);
            out(format!("the directory of {of}  {}", size(review.bytes)));
        }
    }
    out(format!("This would free {}.", size(result.frees)));
}

fn print_cleaned(result: &ReviewCleanupResult) {
    for review in &result.archived {
        out(format!("archived {} {}", review.repository, review.label));
    }
    for repository in &result.deleted {
        out(format!("deleted the clone of {repository}"));
    }
    for kept in &result.kept {
        out(format!("kept {kept}"));
    }
    for unanswered in &result.unanswered {
        out(format!("not asked in full: {unanswered}"));
    }
    out(match result.freed {
        0 => "Nothing was deleted.".to_owned(),
        freed => format!("Freed {}.", size(freed)),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_fates_read_as_text() {
        assert_eq!(size(0), "0 B");
        assert_eq!(size(214_300_000), "214 MB");
        assert_eq!(size(1_100_000_000), "1.1 GB");
        assert_eq!(fate(&CleanupFate::Due { at: 5 }, 5), "will be deleted");
        assert_eq!(fate(&CleanupFate::Due { at: DAY_MS + 6 }, 5), "deleted in 2 days unless used");
        assert_eq!(fate(&CleanupFate::Due { at: 6 }, 5), "deleted in 1 day unless used");
    }
}
