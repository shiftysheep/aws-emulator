// SPDX-License-Identifier: CC0-1.0

//! What a CAPACITY-SERIALISED workload costs the client that submits it and then polls, and what
//! the hold it is serialised behind has to outlast.
//!
//! RULE under test: **the wall clock this emulator spends on a wait a job's container program
//! names is a bounded reading of those seconds, and the bound is sized against the client that
//! reads the hold: one hold of a program written to be there for minutes has to outlast the time
//! that client takes to FIND the holder running — which it learns at a polling cadence of its own,
//! not at the instant the job reaches `RUNNING` — plus the window it then samples the hold over;
//! and the WHOLE workload serialised behind such holds, one link per job a capacity cap or a
//! `SEQUENTIAL` dependency admits at a time, has to reach its last verdict inside the budget that
//! client allows a workload it submitted, with the client's own polling counted once per link.**
//!
//! Why both halves are the rule and neither alone is: a bound sized only for the sampling window
//! runs out one read short of a client that has not even discovered the holder yet, so the capacity
//! reads as free — and the job waiting for it as unexplained — while that client is still watching
//! one job hold the single unit; a bound sized only for the holder spends the whole of the client's
//! budget on the first link and leaves every verdict behind it ungraded, however correct each step
//! of the chain is. `ComputeResource$maxvCpus` is "the maximum number of vCPUs that a compute
//! environment can support" and `JobStatus$RUNNABLE` is where "the job is ready to be scheduled to
//! a host", so a capped environment is exactly such a chain: the vCPUs are given back where a job
//! ENDS, and the next job is placed then and not before.
//!
//! The reading is a pure function of the seconds a program names — the Amazon ECS crate's
//! `state::wait_ceiling`, because the container of a Batch job placed on Fargate capacity is a
//! container of that service's task — so the arithmetic is asserted directly here rather than
//! waited out: nothing in this suite sleeps, and nothing asserts on elapsed time. The end-to-end
//! faces are driven where those holds are really taken:
//! [`crate::capacity_cap_serialises_two_jobs_for_a_watching_client`] for the watching client and
//! [`crate::sequential_array_children_run_in_index_order`] for the chain.
//!
//! The rows differ along what the rule generalises over: the CADENCE the client polls at (from a
//! second up to the tens of seconds the waiters AWS ships keep), the SECONDS each link's program
//! names (from the dwell an array child is written with up to the day a long-lived program names)
//! and how MANY links the client is serialised behind.
//!
//! Sources: `smithy_query(query="shape",shape="ComputeResource")` for `maxvCpus`,
//! `smithy_query(query="doc",shape="JobStatus")` for `RUNNABLE`, and
//! `smithy_query(query="doc",shape="SubmitJob",member="dependsOn")` for the `SEQUENTIAL` chain.

use std::time::Duration;

use service_com_amazonaws_batch_awsbatchv20160810::state;
use service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::wait_ceiling;

// The budget such a client allows a workload it submitted, the window it samples a hold over, and
// what the job plane's own moves cost per job and per estate: declared ONCE, beside the suite that
// first needed them, so the two tables cannot drift apart.
use crate::capacity_cap_serialises_two_jobs_for_a_watching_client::{
    estate_control_plane, job_control_plane, POLLING_CLIENT_BUDGET, WATCHED_HOLD_WINDOW,
};

/// How many moves of this service's clock a job makes before its container is RUNNING: out of
/// `SUBMITTED`, the placement, and the start of the container — what a client polling for `RUNNING`
/// waits out before its own cadence even gets a chance to find the job there.
const MOVES_TO_RUNNING: u32 = 3;

/// The cadences a client reads a job back at — ITS cadences, not this emulator's: from a second,
/// the fastest such a client polls, up to the tens of seconds the waiters AWS ships keep.
const CLIENT_CADENCE_SECONDS: &[u64] = &[1, 2, 3, 5, 6, 10];

/// The band a program a client WATCHES a hold of is written in: from the minute-and-a-bit at which
/// this emulator's reading of a wait reaches its cap, up to the day a long-lived program names.
const WATCHED_PROGRAM_SECONDS: &[u64] = &[75, 90, 120, 150, 300, 900, 3_600, 86_400];

/// One span of this service's clock.
fn phase() -> Duration {
    Duration::from_millis(u64::try_from(state::JOB_PHASE_MILLIS).unwrap_or(1_000))
}

/// One row of the budget table: how fast the client polls, what the job HOLDING the capacity
/// names, what each job serialised behind it names, and how many of those there are.
struct Row {
    case: &'static str,
    cadence_seconds: u64,
    holder_names_seconds: u64,
    behind_names_seconds: u64,
    links_behind: u32,
}

const ROWS: &[Row] = &[
    Row {
        // The shape a one-vCPU cap produces: a job that dwells for minutes, and a brief one held
        // in `RUNNABLE` until the first gives the vCPU back.
        case: "a client reading every second, one brief job behind a holder naming two and a half \
               minutes",
        cadence_seconds: 1,
        holder_names_seconds: 150,
        behind_names_seconds: 1,
        links_behind: 1,
    },
    Row {
        case: "a client reading every two seconds, two brief jobs behind the same holder",
        cadence_seconds: 2,
        holder_names_seconds: 150,
        behind_names_seconds: 2,
        links_behind: 2,
    },
    Row {
        case: "a client reading every five seconds, one brief job behind a holder naming five \
               minutes",
        cadence_seconds: 5,
        holder_names_seconds: 300,
        behind_names_seconds: 1,
        links_behind: 1,
    },
    Row {
        case: "a client reading at the cadence AWS's own waiters keep, behind a holder naming an \
               hour",
        cadence_seconds: 6,
        holder_names_seconds: 3_600,
        behind_names_seconds: 1,
        links_behind: 1,
    },
    Row {
        // Nothing behind it at all: the watched hold on its own still has to leave the client its
        // own reads.
        case: "a client reading every ten seconds watching a holder naming a day",
        cadence_seconds: 10,
        holder_names_seconds: 86_400,
        behind_names_seconds: 0,
        links_behind: 0,
    },
    Row {
        // The chain the API itself defines: the children of an array ordered by a `SEQUENTIAL`
        // dependency, each naming the dwell such a child is written with.
        case: "a client reading every five seconds behind three children each naming fifteen \
               seconds",
        cadence_seconds: 5,
        holder_names_seconds: 15,
        behind_names_seconds: 15,
        links_behind: 2,
    },
    Row {
        case: "a client reading every second behind three children each naming half a minute",
        cadence_seconds: 1,
        holder_names_seconds: 30,
        behind_names_seconds: 30,
        links_behind: 2,
    },
    Row {
        case: "a client reading every second behind four children each naming fifteen seconds",
        cadence_seconds: 1,
        holder_names_seconds: 15,
        behind_names_seconds: 15,
        links_behind: 3,
    },
];

/// The instant a client polling at `cadence` can first find a job it submitted reported `RUNNING`:
/// the moves this service's clock owes the job before its container runs, rounded UP to that
/// client's own next read, because it learns nothing between two of its reads.
fn discovered_running_at(cadence: Duration) -> Duration {
    let ladder = phase() * MOVES_TO_RUNNING;
    let cadences = ladder
        .as_millis()
        .div_ceil(cadence.as_millis().max(1))
        .max(1);
    cadence * u32::try_from(cadences).unwrap_or(u32::MAX)
}

/// What one link of such a workload costs the client: the wait its program names as this emulator
/// reads it, the moves this service's clock owes the job, and one read of the client's own —
/// because a client that polls learns the link's verdict at its cadence and not at the instant the
/// service writes it.
fn per_link(names_seconds: u64, cadence: Duration) -> Duration {
    wait_ceiling(Duration::from_secs(names_seconds))
        .saturating_add(job_control_plane())
        .saturating_add(cadence)
}

/// RULE, first half: one hold of a program written to be there for minutes outlasts the time a
/// polling client takes to FIND the holder running plus the window it then samples the hold over —
/// so the holder is still reported `RUNNING` on that client's last sample, and the job held behind
/// it still has an occupancy to be held by.
#[test]
fn one_hold_outlasts_a_polling_clients_discovery_and_its_sampling_window() {
    for cadence_seconds in CLIENT_CADENCE_SECONDS {
        let cadence = Duration::from_secs(*cadence_seconds);
        for names_seconds in WATCHED_PROGRAM_SECONDS {
            let named = Duration::from_secs(*names_seconds);
            let hold = wait_ceiling(named);
            // What the client is still watching when it takes its last sample, measured from the
            // submit: its own discovery, then its window.
            let discovered = discovered_running_at(cadence);
            let watched_until = discovered.saturating_add(WATCHED_HOLD_WINDOW);
            // What the service reports `RUNNING` until, measured from the same submit.
            let running_until = (phase() * MOVES_TO_RUNNING).saturating_add(hold);
            assert!(
                running_until > watched_until,
                "case a client reading every {cadence:?} watching a program naming {named:?}: the \
                 holder must still be RUNNING at {watched_until:?} — the {discovered:?} that \
                 client takes to find it plus the {WATCHED_HOLD_WINDOW:?} it samples the hold \
                 over — got RUNNING until {running_until:?} ({hold:?} of hold)"
            );
            assert!(
                hold <= named,
                "case a program naming {named:?}: a wait may never spend more than it named, got \
                 {hold:?}"
            );
        }
    }
}

/// RULE, second half: the whole workload serialised behind those holds reaches its LAST verdict
/// inside the client's budget — the estate's own moves, every link's moves and wait, and the
/// client's own polling once per link.
#[test]
fn the_whole_serialised_workload_reaches_its_last_verdict_inside_the_clients_budget() {
    for row in ROWS {
        let case = row.case;
        let cadence = Duration::from_secs(row.cadence_seconds);
        let holder = per_link(row.holder_names_seconds, cadence);
        let behind = per_link(row.behind_names_seconds, cadence) * row.links_behind;
        let whole = estate_control_plane()
            .saturating_add(holder)
            .saturating_add(behind);
        assert!(
            whole <= POLLING_CLIENT_BUDGET,
            "case {case:?}: the workload must reach its last verdict inside \
             {POLLING_CLIENT_BUDGET:?}, got {whole:?} ({holder:?} for the holder, {behind:?} for \
             the {} job(s) behind it and {:?} for the estate)",
            row.links_behind,
            estate_control_plane()
        );
    }
}

/// How many moves of this service's clock the workload of one row owes: the estate's either side
/// of it and each job's, read off the helpers that count the same moves as wall clock
/// ([`estate_control_plane`], [`job_control_plane`]) rather than restated, so the two cannot drift
/// apart.
fn moves_owed(row: &Row) -> u32 {
    let owed = estate_control_plane()
        .saturating_add(job_control_plane().saturating_mul(1 + row.links_behind));
    u32::try_from(owed.as_millis() / phase().as_millis().max(1)).unwrap_or(u32::MAX)
}

/// RULE, second half read off the SPAN instead of off the sum: what this service's clock spends on
/// ONE move of a job is held under the ceiling that budget fixes — the budget less what the same
/// workload spends on its bounded holds and on the client's own reads, shared out over the moves
/// that workload owes — for every shape the rows sweep.
///
/// The same arithmetic as the sum above, stated as the bound it puts on
/// [`state::JOB_PHASE_MILLIS`]: the job plane's share of a polling client's budget is paid in that
/// span, so a span raised past this ceiling is exactly what takes a serialised workload past the
/// budget, and the ceiling says by how much rather than only that some sum grew.
#[test]
fn the_span_one_move_of_a_job_takes_is_under_the_ceiling_the_clients_budget_fixes() {
    for row in ROWS {
        let case = row.case;
        let cadence = Duration::from_secs(row.cadence_seconds);
        let links = 1 + row.links_behind;
        // What the workload spends BESIDE this service's own moves: each link's bounded hold, and
        // one read of the client's per link.
        let beside = wait_ceiling(Duration::from_secs(row.holder_names_seconds))
            .saturating_add(
                wait_ceiling(Duration::from_secs(row.behind_names_seconds))
                    .saturating_mul(row.links_behind),
            )
            .saturating_add(cadence.saturating_mul(links));
        let moves = moves_owed(row).max(1);
        let ceiling = POLLING_CLIENT_BUDGET.saturating_sub(beside) / moves;
        assert!(
            phase() <= ceiling,
            "case {case:?}: one move of a job may take at most {ceiling:?} — the \
             {POLLING_CLIENT_BUDGET:?} this client allows the workload it submitted, less the \
             {beside:?} its holds and its own reads spend, over the {moves} move(s) the workload \
             owes — got {:?}",
            phase()
        );
    }
}

/// RULE, as the invariant the rows rest on rather than as a table: the seconds a program names are
/// the REQUEST's own words, so a chain of them costs this emulator's bounded reading and never
/// those seconds — swept across the chain lengths a capacity cap serialises and the whole band
/// such programs are written in.
#[test]
fn a_chain_costs_this_emulators_reading_and_never_the_seconds_the_programs_named() {
    for links in [2_u32, 3, 4, 10, 100] {
        for seconds in [15_u64, 30, 45, 60, 120, 150, 300, 900, 3_600, 86_400] {
            let named = Duration::from_secs(seconds);
            let hold = wait_ceiling(named);
            assert!(
                hold < named,
                "case {links} links each naming {named:?}: past this emulator's floor the seconds \
                 a program names are never spent in full, got {hold:?}"
            );
            let chain = hold.saturating_mul(links);
            let named_chain = named.saturating_mul(links);
            assert!(
                chain < named_chain,
                "case {links} links each naming {named:?}: the chain must cost less than \
                 {named_chain:?}, got {chain:?}"
            );
        }
    }
}
