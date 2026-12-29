// SPDX-License-Identifier: CC0-1.0

//! WHEN the first run of a maintenance window opens: the occurrence a window is created INSIDE.
//!
//! RULE under test: an occurrence of a window's schedule opens one run of that window, and the
//! instants a `cron(...)` body states are MINUTES — "[Minutes] [Hours] [Day_of_Month] [Month]
//! [Day_of_Week] [Year]" is the layout it states, minutes being its finest field, and every instant
//! this service reports a window at is written to that same minute
//! (`smithy_query(query="shape",shape="MaintenanceWindowStringDateTime")` is a plain string the
//! service writes). So a window created inside a minute its own schedule names was created inside
//! that occurrence and opens its run AT it, rather than sitting out the rest of that minute and
//! waiting for the next one — while a schedule stating an instant INSIDE a minute (a `cron(...)`
//! body carrying its own seconds field) or anchored at the window's own creation (a `rate(...)`
//! series) is read to the second exactly as it states it, so its first occurrence stands ahead of
//! the create and the run of it is the brought-forward first one
//! (`all/maintenance_window_first_run_inside_the_lead.rs`). Either way the window holds exactly one
//! run, and it never stands before the window existed: it opens at the create at the earliest. A
//! window created INSIDE a named occurrence has that run on the first read, while one whose first
//! occurrence stands AHEAD of the create has it once the span this emulator compresses that gap to
//! has passed (`maintenance_window_runs::FIRST_RUN_LEAD_IN`) — which is what the first read below
//! looks again for — and a caller reading it there still sees the run `PENDING`.
//!
//! Which instant a schedule's own search for the first occurrence starts after — the minute the
//! window was created in, or the create itself for a body stating a second of its own — is pinned
//! per schedule form by the unit table of `MaintenanceWindowRecord::first_run_searches_after`.
//!
//! The rows span the class the rule generalises over: WHICH minutes the schedule names relative to
//! the one the window is created in (every minute, this minute by name, a minute that is not this
//! one) and WHETHER the schedule states its occurrences to the minute at all (a body stating its own
//! seconds, a rate anchored at the create). Every row goes through the front door a client uses.
//!
//! The ONE thing reached through the engine is the window's `CreatedDate`
//! (`crate::maintenance_window_one_time_schedule::created_at`), written to the instant the row
//! states its schedule against: the schedule is read against the clock, so FIXING the creation
//! instant is how a row places the create inside — or clear of — the minute its schedule names,
//! rather than reading the clock and depending on the create landing before that minute turns
//! over. Nothing here sleeps for a transition and nothing asserts on elapsed time: a read that
//! waits looks AGAIN until the condition holds, and the only other wait is for WHERE the clock
//! stands inside its minute, which is a condition too.

use std::time::{Duration, Instant, SystemTime};

use serde_json::json;

use crate::maintenance_window_first_run_lead::{
    opened_runs, runs, upcoming, window_on, DEADLINE, LOOKS, POLL_PAUSE,
};
use crate::maintenance_window_one_time_schedule::created_at;
use crate::parameter_store::{call, router_with_engine};

/// Every `MaintenanceWindowExecutionStatus` the modelled enum declares
/// (`smithy_query(query="shape",shape="MaintenanceWindowExecutionStatus")`), so a row can pin that
/// a reported status is one of them.
const EXECUTION_STATUSES: [&str; 8] = [
    "PENDING",
    "IN_PROGRESS",
    "SUCCESS",
    "FAILED",
    "TIMED_OUT",
    "CANCELLING",
    "CANCELLED",
    "SKIPPED_OVERLAPPING",
];

/// How many minutes the hour holds, which is the field a `cron(...)` body names its minute in.
const MINUTES_IN_AN_HOUR: u64 = 60;

/// How many seconds the minute holds, the unit a `cron(...)` body states a SECONDS field of its
/// own in.
const SECONDS_IN_A_MINUTE: u64 = 60;

/// Half a minute, in seconds: how far into a minute a row places an instant a body states a SECONDS
/// field of its own at, so the instant stands inside that minute rather than at its start.
const HALF_A_MINUTE: u64 = SECONDS_IN_A_MINUTE / 2;

/// How many minutes past the one the window was created in a row places an occurrence that is NOT
/// that minute: far enough ahead that the clock cannot reach it while the row is read, with two
/// minutes to spare.
const MINUTES_CLEAR_OF_THE_CREATE: u64 = MINUTES_IN_AN_HOUR / 2 + 2;

/// The minute of the hour the instant `created` (whole seconds since the epoch) falls in — the
/// minute a `cron(...)` body names to name that instant's own occurrence.
fn minute_of_the_hour(created: u64) -> u64 {
    (created / SECONDS_IN_A_MINUTE) % MINUTES_IN_AN_HOUR
}

/// A minute of the hour that is NOT the one `created` falls in, and that the clock cannot reach
/// while the row is read.
fn a_minute_clear_of(created: u64) -> u64 {
    (minute_of_the_hour(created) + MINUTES_CLEAR_OF_THE_CREATE) % MINUTES_IN_AN_HOUR
}

/// A `cron(...)` body naming `minute` of every hour: the six documented fields, whose seconds the
/// service supplies, so the occurrence it names stands on that whole minute.
///
/// ONE minute of the hour, so the occurrence after the one a row is about stands a whole hour
/// later — out of reach of the clock while the row is read.
fn cron_naming_the_minute(minute: u64) -> String {
    format!("cron({minute} * * * ? *)")
}

/// The same minute with a SECONDS field of its own in front of the six documented ones: an
/// occurrence standing half a minute INTO that minute rather than at the minute itself.
fn cron_naming_a_second_inside_the_minute(minute: u64) -> String {
    format!("cron({HALF_A_MINUTE} {minute} * * * ? *)")
}

/// An instant the clock has reached that stands strictly INSIDE the minute it falls in, as whole
/// seconds since the epoch: the clock, read again until it stands at least a second past a minute
/// boundary.
///
/// What this waits for is WHERE the clock stands, never a span of time, and a row writes the
/// instant it answers as its window's `CreatedDate` — so a row about a window created inside a
/// minute its schedule names has the create strictly inside that minute however the host is timed,
/// and the create is never read as the minute's own occurrence instant.
///
/// Bounded by [`DEADLINE`] like every other poll loop in these suites, so a clock that never
/// answers fails the row rather than hanging it. The condition is reached in under a second on any
/// clock that runs at all — only a create landing on the very first second of a minute waits at
/// all — so the generous bound is never approached; it is a guard, not a budget.
async fn an_instant_inside_its_minute(case: &str) -> u64 {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .expect("the clock stands after the epoch")
            .as_secs();
        if !now.is_multiple_of(SECONDS_IN_A_MINUTE) {
            return now;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the clock to stand inside the minute it falls in, and it \
             stands at {now} seconds past the epoch"
        );
        ::tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// One row: the schedule the window is created on, stated against the instant the row places the
/// create at, and what the clock can reach while the row is read.
struct Row {
    case: &'static str,
    /// The row's schedule, stated against the instant it places the window's creation at (whole
    /// seconds since the epoch).
    schedule_of: fn(u64) -> String,
    /// Whether the schedule names another occurrence the CLOCK can reach while the looks below are
    /// made, which is a run of its own.
    may_run_again: bool,
    /// Whether the instant the row places the create at falls INSIDE an occurrence the schedule
    /// names — so the run of that occurrence is owed from the create itself and stands on the
    /// first read, rather than a span later as a brought-forward first occurrence does.
    created_inside_an_occurrence: bool,
}

/// RULE: a window created inside a minute its own schedule names opens its run AT that occurrence,
/// and one whose first occurrence stands ahead of the create opens that first run all the same, a
/// span after it had work to run — either way the window ends up holding exactly one run of it.
#[tokio::test]
async fn a_window_runs_at_the_occurrence_it_was_created_inside() {
    let rows: [Row; 6] = [
        Row {
            case: "a cron naming every minute",
            schedule_of: |_created| "cron(0/1 * * * ? *)".to_string(),
            may_run_again: true,
            created_inside_an_occurrence: true,
        },
        Row {
            case: "a cron naming every minute as a wildcard",
            schedule_of: |_created| "cron(* * * * ? *)".to_string(),
            may_run_again: true,
            created_inside_an_occurrence: true,
        },
        Row {
            case: "a cron naming the minute of the hour the window is created in",
            schedule_of: |created| cron_naming_the_minute(minute_of_the_hour(created)),
            may_run_again: false,
            created_inside_an_occurrence: true,
        },
        Row {
            case: "a cron naming a minute of the hour that is not the one the window is created in",
            schedule_of: |created| cron_naming_the_minute(a_minute_clear_of(created)),
            may_run_again: false,
            created_inside_an_occurrence: false,
        },
        Row {
            // A body stating its own seconds names an instant INSIDE the minute, so the minute it
            // names is no occurrence of it: the window's first occurrence is the instant itself,
            // standing clear of the create.
            case: "a cron stating a second of its own inside a minute clear of the create",
            schedule_of: |created| {
                cron_naming_a_second_inside_the_minute(a_minute_clear_of(created))
            },
            may_run_again: false,
            created_inside_an_occurrence: false,
        },
        Row {
            // A rate series is anchored at the window's own creation, so its first occurrence
            // stands a whole period after the create however the create is timed.
            case: "a rate of ten minutes, anchored at the window's creation",
            schedule_of: |_created| "rate(10 minutes)".to_string(),
            may_run_again: false,
            created_inside_an_occurrence: false,
        },
    ];

    for (
        ordinal,
        Row {
            case,
            schedule_of,
            may_run_again,
            created_inside_an_occurrence,
        },
    ) in rows.into_iter().enumerate()
    {
        let (router, engine) = router_with_engine();
        // The instant the row places the window's creation at, and the schedule it states against
        // it: both fixed here, so which minute the create falls in — the one its own schedule names
        // or one clear of it — is the row's to state and not the clock's to decide.
        let created = an_instant_inside_its_minute(case).await;
        let schedule = schedule_of(created);
        let window_id = window_on(
            &router,
            &engine,
            case,
            &format!("created-inside-window-{ordinal}"),
            &schedule,
            // Nothing is aged: the row is about the occurrence the CREATE itself fell inside, and
            // it writes that creation instant itself below.
            Duration::ZERO,
            true,
        )
        .await;
        created_at(
            &engine,
            case,
            &window_id,
            SystemTime::UNIX_EPOCH + Duration::from_secs(created),
        );

        // A window created INSIDE an occurrence of its own schedule is owed the run of it from the
        // create, so it holds that run on the very first read — it is not the brought-forward first
        // occurrence, which the window has no run of until the compressed lead-in has passed. The
        // other way round is deliberately NOT asserted: whether a brought-forward occurrence has
        // opened by the first read is a question about the clock, so a row that asked the first
        // read to be EMPTY would be asserting on elapsed time. What such a row asks instead is that
        // the run turns up at all (below) and that there is exactly one of it.
        let first_look = runs(&router, case, &window_id).await;
        if created_inside_an_occurrence {
            assert!(
                !first_look.is_empty(),
                "case {case:?}: expected the run owed from the create of a window created inside \
                 an occurrence of its own schedule, got {first_look:?}"
            );
        }

        // The run is owed from the create — at once for an occurrence the create fell inside, and a
        // span later for a first occurrence still ahead of it, which this read looks again for — and
        // reading again neither opens another nor replaces it, except where the CLOCK can reach a
        // later occurrence of the series while the looks are made, which is a run of its own.
        let _ = opened_runs(&router, case, &window_id).await;
        for look in 0..LOOKS {
            let listed = runs(&router, case, &window_id).await;
            if may_run_again {
                assert!(
                    !listed.is_empty(),
                    "case {case:?}: look {look} expected the run the window's first occurrence \
                     owes, got {listed:?}"
                );
            } else {
                assert_eq!(
                    listed.len(),
                    1,
                    "case {case:?}: look {look} expected the one run the window's first occurrence \
                     owes, got {listed:?}"
                );
            }
        }

        // A window still waiting for a later occurrence reports the ones it is going to open at,
        // and nothing more is asked of it.
        let scheduled = upcoming(&router, case, &window_id).await;
        assert!(
            !scheduled.is_empty()
                && scheduled
                    .iter()
                    .all(|at| at["ExecutionTime"].as_str().is_some()),
            "case {case:?}: the occurrences the window is going to open at are reported as its \
             upcoming executions, got {scheduled:?}"
        );

        let listed = runs(&router, case, &window_id).await;
        let run = listed
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the window opened its run, got {listed:?}"));
        assert_eq!(
            run["WindowId"].as_str(),
            Some(window_id.as_str()),
            "case {case:?}: the run names the window it is a run of, got {run}"
        );
        let status = run["Status"].as_str().unwrap_or_default();
        assert!(
            EXECUTION_STATUSES.contains(&status),
            "case {case:?}: a run reports a modelled status, got {run}"
        );

        // The run stands where the window does: "the time the execution started"
        // (`MaintenanceWindowExecution$StartTime`) is never before the window that opened it was
        // created, so the spans the clock gives the run are counted from the create.
        let (status_code, read_window) = call(
            &router,
            "GetMaintenanceWindow",
            &json!({ "WindowId": window_id }),
        )
        .await;
        assert_eq!(
            status_code, 200,
            "case {case:?}: the window must be readable, got {status_code} {read_window}"
        );
        let reported_created = read_window["CreatedDate"].as_f64().unwrap_or_else(|| {
            panic!("case {case:?}: the window reports its CreatedDate, got {read_window}")
        });
        // The instant the row placed the create at is the one the window reports through the front
        // door, so the occurrence the row states its schedule against is the one it is read against
        // too — this is the whole mechanism the row's placement rests on.
        let pinned = created as f64;
        assert!(
            (reported_created - pinned).abs() < 1.0,
            "case {case:?}: the window reports the creation instant the row placed it at, \
             {pinned}, got {reported_created}"
        );
        let started = run["StartTime"]
            .as_f64()
            .unwrap_or_else(|| panic!("case {case:?}: the run reports its StartTime, got {run}"));
        assert!(
            started >= reported_created,
            "case {case:?}: a run never starts before the window existed, got StartTime \
             {started} against CreatedDate {reported_created}"
        );

        // And it is a run backed by state of its own: it reads back by the id it was executed
        // under, reporting the same status the listing did.
        let execution_id = run["WindowExecutionId"].as_str().unwrap_or_default();
        let (status_code, read_run) = call(
            &router,
            "GetMaintenanceWindowExecution",
            &json!({ "WindowExecutionId": execution_id }),
        )
        .await;
        assert_eq!(
            status_code, 200,
            "case {case:?}: the run must read back by its id, got {status_code} {read_run}"
        );
        assert_eq!(
            read_run["WindowExecutionId"].as_str(),
            Some(execution_id),
            "case {case:?}: the read reports the run the listing did, got {read_run}"
        );
    }
}
