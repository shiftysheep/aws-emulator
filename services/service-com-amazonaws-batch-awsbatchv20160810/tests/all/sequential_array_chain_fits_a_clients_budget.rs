// SPDX-License-Identifier: CC0-1.0

//! What a chain of array children COSTS a client that submitted the array and is polling for it.
//!
//! RULE under test: **the wall clock this emulator spends on the wait a job's container program
//! names is a bounded reading of those seconds and never the seconds themselves, so an array whose
//! children are ordered one at a time by a `SEQUENTIAL` dependency — which pays that reading, and
//! the spans the job plane owes a child, once per child — reaches its last child's verdict inside
//! the budget a client allows the workload it submitted and then polls.**
//!
//! `SubmitJob$dependsOn`: "You can specify a `SEQUENTIAL` type dependency without specifying a job
//! ID for array jobs so that each child array job completes sequentially, starting at index 0" —
//! so the children of such an array are a CHAIN, and what the client waits for is the last of
//! their verdicts rather than the first. POSIX states what a program's own `sleep` means for the
//! program ("suspend execution for at least the integral number of seconds specified by the
//! `time` operand"), which is the work that child declares; the span this emulator spends on one
//! such wait is the Amazon ECS crate's own reading of it (`state::wait_ceiling`), because the
//! container of a Batch job placed on Fargate capacity is a container of that service's task.
//!
//! The rows differ along what the rule generalises over: HOW MANY children the array carries
//! (from the smallest array `ArrayProperties$size` admits up to a sharded one) and HOW MANY
//! seconds each child's program names (from a second up to the tens of seconds a dwelling
//! workload is written in) — so no row's verdict comes from the one array size or the one dwell a
//! recording happened to use.
//!
//! Nothing here asserts on elapsed time and nothing sleeps: the reading is a pure function of the
//! seconds a program names, so the chains are stated and the arithmetic is asserted. The
//! end-to-end faces are pinned where the chains are really run
//! ([`crate::sequential_array_children_run_in_index_order`] on capacity that takes an Amazon ECS
//! task, and [`crate::sequential_array_without_a_task_runs_in_index_order`] on capacity that can
//! take none).
//!
//! Sources: `smithy_query(query="doc",shape="SubmitJob",member="dependsOn")` and
//! `smithy_query(query="shape",shape="ArrayProperties")` for the size the member admits.

use std::time::Duration;

use service_com_amazonaws_batch_awsbatchv20160810::state;
use service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::wait_ceiling;

/// The budget a client allows the workload it SUBMITTED and then polls: a couple of minutes,
/// which is the order of such a client's patience for an array it submitted and waits on — and
/// the whole point of the bound under test, because every second above it is wall clock the
/// request's own words took from the client.
///
/// It covers the statuses that client POLLS FOR at every link of the chain as well as the
/// waits: each move the job plane owes a child is observable for one span of its clock
/// ([`state::JOB_PHASE_MILLIS`], sized by that same polling client), so a chain pays those
/// spans once per link — which is what [`child_control_plane`] below counts.
const CLIENT_BUDGET: Duration = Duration::from_secs(120);

/// What ONE child costs beside the wait its program names: the spans the job plane owes it — the
/// release its predecessor's end allows, the placement, the start of its container and the end
/// that follows it, one `state::JOB_PHASE_MILLIS` apiece.
fn child_control_plane() -> Duration {
    Duration::from_millis(u64::try_from(state::JOB_PHASE_MILLIS).unwrap_or(500) * 4)
}

/// One row: an array ordered by a `SEQUENTIAL` dependency, and the seconds each child's program
/// names.
struct Chain {
    case: &'static str,
    /// `ArrayProperties$size` — how many children the array carries, and so how many links the
    /// client is serialised behind.
    children: u32,
    /// The seconds the wait in every child's program names.
    names_seconds: u64,
}

const CHAINS: &[Chain] = &[
    Chain {
        // The smallest array `ArrayProperties$size` admits, whose children state the dwell a
        // recorded batch workload is written with.
        case: "two children each naming fifteen seconds",
        children: 2,
        names_seconds: 15,
    },
    Chain {
        case: "three children each naming fifteen seconds",
        children: 3,
        names_seconds: 15,
    },
    Chain {
        case: "three children each naming half a minute",
        children: 3,
        names_seconds: 30,
    },
    Chain {
        case: "four children each naming five seconds",
        children: 4,
        names_seconds: 5,
    },
    Chain {
        // A sharded array whose children each state a brief wait.
        case: "ten children each naming one second",
        children: 10,
        names_seconds: 1,
    },
];

/// RULE: a client that submits a `SEQUENTIAL` array and polls for it reaches the last child's
/// verdict inside its own budget, because each child costs this emulator's reading of the seconds
/// its program named and never those seconds.
#[test]
fn a_sequential_array_reaches_its_last_childs_verdict_inside_a_clients_budget() {
    for chain in CHAINS {
        let case = chain.case;
        let named = Duration::from_secs(chain.names_seconds);
        let spends = wait_ceiling(named);
        let per_child = spends.saturating_add(child_control_plane());
        let whole = per_child.saturating_mul(chain.children);
        assert!(
            whole <= CLIENT_BUDGET,
            "case {case:?}: an array of {} children each naming {named:?} must reach its last \
             verdict inside {CLIENT_BUDGET:?}, got {whole:?} ({spends:?} of wait plus {:?} of job \
             plane per child)",
            chain.children,
            child_control_plane()
        );
        assert!(
            spends <= named,
            "case {case:?}: a wait may never spend more than it named, got {spends:?} for \
             {named:?}"
        );
    }
}

/// RULE, as the invariant the chains above follow from: the seconds a program names are the
/// REQUEST's own words, so a chain of them costs this emulator's spans and never the request's
/// seconds — swept across the array sizes `ArrayProperties$size` admits and the band a dwelling
/// workload is written in.
#[test]
fn the_chain_costs_this_emulators_spans_and_never_the_seconds_the_programs_named() {
    for children in [2_u32, 3, 4, 10, 100, 10_000] {
        for seconds in [10_u64, 15, 20, 30, 45, 60, 150, 3_600] {
            let named = Duration::from_secs(seconds);
            let spends = wait_ceiling(named);
            assert!(
                spends < named,
                "case an array of {children} children each naming {named:?}: the seconds a \
                 program names are never spent in full past this emulator's floor, got {spends:?}"
            );
            let chain = spends.saturating_mul(children);
            let named_chain = named.saturating_mul(children);
            assert!(
                chain < named_chain,
                "case an array of {children} children each naming {named:?}: the chain must cost \
                 less than {named_chain:?}, got {chain:?}"
            );
        }
    }
}
