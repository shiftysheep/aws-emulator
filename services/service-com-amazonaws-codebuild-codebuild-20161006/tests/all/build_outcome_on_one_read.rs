// SPDX-License-Identifier: CC0-1.0

//! What ONE read of a build answers — the position a client that cannot look again is in.
//!
//! RULE under test: **a build's bring-up is waited out by the emulator, not by the client, so
//! the FIRST `BatchGetBuilds` of a build whose commands state no time reports that build
//! complete — `buildComplete` true, a terminal `buildStatus` from `StatusType`, `currentPhase`
//! `COMPLETED` and an `endTime` — however little wall-clock time passed between the call that
//! minted it and that read.** Every build walks `SUBMITTED`, `QUEUED` and `PROVISIONING`
//! before its first command runs, and this emulator compresses that bring-up into one span it
//! records on the build; a client has only the CALLS it makes to spend, so the report waits the
//! remainder of that span out itself rather than answering the transient record to a caller
//! that will never read again (`crate::state::build_provisioning`).
//!
//! What this suite adds over its siblings: `minted_build_is_in_flight.rs` and
//! `build_outcome_at_the_first_read.rs` drive the same read for builds that DO state time (and
//! for the transient answer the minting call itself gives); this one pins the single-read
//! convergence across the ways a read addresses its builds, which is what a client polling
//! exactly once depends on.
//!
//! The rows span what the rule generalises over: which operation minted the build
//! (`StartBuild`, `RetryBuild`), how the read ADDRESSES it (the `<projectName>:<uuid>` id, the
//! build's own ARN), how many builds one read names (one, and two started together), and a
//! read that also names an id nothing was started under — which is reported as not found
//! rather than waited for.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::build_log_delivery::buildspec;
use super::project_build_lifecycle::{call, create_project, emulator, start_build, COMPLETED_PHASE};

/// The terminal `StatusType` values a build may come to rest in
/// (`smithy_query(query="shape",shape="StatusType")`: SUCCEEDED, FAILED, FAULT, TIMED_OUT,
/// IN_PROGRESS, STOPPED — every one of them but the in-flight value).
const TERMINAL_STATUSES: [&str; 5] = ["SUCCEEDED", "FAILED", "FAULT", "TIMED_OUT", "STOPPED"];

/// The `StatusType` the commands of every build below come to.
const SUCCEEDED: &str = "SUCCEEDED";

/// How a row's one read addresses the build it names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AddressedBy {
    /// The `<projectName>:<uuid>` id the build reports.
    Id,
    /// The build's own ARN, which names the same build.
    Arn,
}

/// One row: what the read names, and how.
struct Row {
    /// The case, named in every assertion.
    case: &'static str,
    /// Whether the build the row reads was minted by a retry of a build started first.
    retried: bool,
    /// How many builds of the project the row starts and reads in ONE call.
    builds: usize,
    /// How the read addresses each of them.
    addressed_by: AddressedBy,
    /// Whether the read also names an id nothing was started under.
    with_an_unknown_id: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one build, addressed by its id",
            retried: false,
            builds: 1,
            addressed_by: AddressedBy::Id,
            with_an_unknown_id: false,
        },
        Row {
            case: "one build, addressed by its ARN",
            retried: false,
            builds: 1,
            addressed_by: AddressedBy::Arn,
            with_an_unknown_id: false,
        },
        Row {
            case: "two builds started together, read in one call",
            retried: false,
            builds: 2,
            addressed_by: AddressedBy::Id,
            with_an_unknown_id: false,
        },
        Row {
            case: "one build beside an id nothing was started under",
            retried: false,
            builds: 1,
            addressed_by: AddressedBy::Id,
            with_an_unknown_id: true,
        },
        Row {
            case: "the build a retry minted",
            retried: true,
            builds: 1,
            addressed_by: AddressedBy::Id,
            with_an_unknown_id: false,
        },
    ]
}

/// The id and ARN of one build record.
fn addressed(case: &str, build: &Value, by: AddressedBy) -> String {
    let member = match by {
        AddressedBy::Id => "id",
        AddressedBy::Arn => "arn",
    };
    build[member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the build reports its {member}, got {build}"))
        .to_string()
}

/// Retry `id`, asserting the retry was served, and hand back the build it minted.
async fn retry(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let (status, body) = call(router, "RetryBuild", json!({"id": id})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: RetryBuild {id:?} expected 200, got {status} with {body}"
    );
    body["build"].clone()
}

/// RULE: one read is enough — a build whose commands state no time is reported complete by the
/// first `BatchGetBuilds` after the call that minted it.
#[tokio::test]
async fn one_read_after_the_mint_reports_the_builds_own_outcome() {
    let router = emulator();

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let project = format!("one-read-proj-{index}");
        create_project(
            &router,
            &project,
            // A command that states no time: the only thing between the mint and the outcome
            // is then the bring-up span this rule is about.
            json!({"source": {"type": "NO_SOURCE", "buildspec": buildspec(&["echo one read"])}}),
        )
        .await;

        let mut addresses = Vec::new();
        for _ in 0..row.builds {
            let started = start_build(&router, json!({"projectName": project})).await;
            let minted = if row.retried {
                let id = addressed(case, &started, AddressedBy::Id);
                retry(&router, case, &id).await
            } else {
                started
            };
            addresses.push(addressed(case, &minted, row.addressed_by));
        }
        let unknown = format!("{project}:00000000-0000-8000-8000-000000000000");
        let mut asked = addresses.clone();
        if row.with_an_unknown_id {
            asked.push(unknown.clone());
        }

        // The ONE read, taken with nothing in between — no second look, no pause.
        let (status, read) = call(&router, "BatchGetBuilds", json!({"ids": asked})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: BatchGetBuilds expected 200, got {status} with {read}"
        );
        let reported = read["builds"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            reported.len(),
            addresses.len(),
            "case {case:?}: expected {} build(s) back, got {read}",
            addresses.len()
        );
        for build in &reported {
            let status = build["buildStatus"].as_str().unwrap_or_default();
            assert!(
                TERMINAL_STATUSES.contains(&status),
                "case {case:?}: expected a terminal buildStatus out of {TERMINAL_STATUSES:?} on \
                 the first read, got {status:?} in {build}"
            );
            assert_eq!(
                (
                    build["buildStatus"].as_str(),
                    build["buildComplete"].as_bool(),
                    build["currentPhase"].as_str(),
                    build["endTime"].is_null(),
                ),
                (Some(SUCCEEDED), Some(true), Some(COMPLETED_PHASE), false),
                "case {case:?}: the first read must report the build complete with an endTime, \
                 got {build}"
            );
        }
        let not_found = read["buildsNotFound"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let expected_not_found: Vec<Value> = if row.with_an_unknown_id {
            vec![json!(unknown)]
        } else {
            Vec::new()
        };
        assert_eq!(
            not_found, expected_not_found,
            "case {case:?}: an id nothing was started under is reported not found and waited \
             for by nothing, got {read}"
        );
    }
}
