//! Scheduled patch-notes check, every 6 hours.
//!
//! The next check is due a full interval after the latest scheduled run recorded in
//! `patch_runs`, so restarts and redeploys never add checks. A scheduled run that fails is still
//! recorded, and the next attempt waits a full interval: GGG's API is never polled more often
//! than once per [`CHECK_INTERVAL`]. Manual runs (`POST /api/v1/patches/run`) don't move the
//! schedule.

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use sqlx::PgPool;

use crate::PatchRunner;
use crate::patches::{self, Trigger};

/// How often the scheduler checks for new posts.
pub const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
/// Wait before trying again when the database is unreachable or a manual run holds the lock.
/// Neither case has called GGG's API.
const RETRY_AFTER: Duration = Duration::from_secs(5 * 60);

/// When the next scheduled run is due, given the latest one.
pub fn next_due(
    last: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
    interval: Duration,
) -> DateTime<Utc> {
    match last {
        None => now,
        Some(last) => {
            let interval = chrono::Duration::from_std(interval).unwrap_or(chrono::Duration::MAX);
            last.checked_add_signed(interval)
                .unwrap_or(DateTime::<Utc>::MAX_UTC)
        }
    }
}

/// Runs the pipeline every `interval` until the task is dropped.
pub async fn run(pool: PgPool, runner: Arc<dyn PatchRunner>, interval: Duration) {
    loop {
        let wait = tick(&pool, runner.as_ref(), interval).await;
        tokio::time::sleep(wait).await;
    }
}

/// Runs a scheduled check if one is due, and returns how long to wait before the next tick.
pub async fn tick(pool: &PgPool, runner: &dyn PatchRunner, interval: Duration) -> Duration {
    let last = match patches::last_scheduled_run(pool).await {
        Ok(last) => last,
        Err(error) => {
            tracing::warn!(%error, "scheduler: reading the last run failed");
            return RETRY_AFTER;
        }
    };
    let now = Utc::now();
    let due = next_due(last, now, interval);
    if due > now {
        tracing::info!(%due, "scheduler: next patch check");
        return (due - now).to_std().unwrap_or(Duration::ZERO);
    }
    match runner.run(pool, Trigger::Scheduled, None).await {
        None => {
            tracing::info!("scheduler: a manual run is in progress; waiting");
            RETRY_AFTER
        }
        // Read the schedule again; the run just recorded makes the next one a full interval away.
        Some(Ok(_)) => Duration::ZERO,
        Some(Err(error)) => {
            tracing::error!(%error, "scheduler: patch run failed");
            // A run that failed before it was recorded leaves no row, so don't loop straight back.
            RETRY_AFTER
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_run_is_due_now_and_later_runs_a_full_interval_after_the_last() {
        let now: DateTime<Utc> = "2026-12-15T10:00:00Z".parse().unwrap();
        assert_eq!(next_due(None, now, CHECK_INTERVAL), now);
        let last: DateTime<Utc> = "2026-12-15T08:00:00Z".parse().unwrap();
        assert_eq!(
            next_due(Some(last), now, CHECK_INTERVAL),
            "2026-12-15T14:00:00Z".parse::<DateTime<Utc>>().unwrap()
        );
        let old: DateTime<Utc> = "2026-12-01T00:00:00Z".parse().unwrap();
        assert!(next_due(Some(old), now, CHECK_INTERVAL) < now);
    }
}
