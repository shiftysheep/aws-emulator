// SPDX-License-Identifier: CC0-1.0

//! WHOSE running environments the `DeleteApplication` guard is about: the ones the
//! application named in the REQUEST holds, and no others.
//!
//! RULE: "you cannot delete an application that has a running environment" is a
//! statement about the environments of THAT application — an environment belongs to
//! exactly one application ("the name of the application associated with this
//! environment"), so a delete is refused only while the application the request
//! names still holds one that has not reached `Terminated`, the sentence it is
//! refused with names the application from the request, and
//! `TerminateEnvByForce` — "when set to true, running environments will be
//! terminated before deleting the application" — terminates only that
//! application's own environments. Another application's environment neither blocks
//! the delete nor is touched by it, whatever status it is in.
//!
//! ## What this suite adds to the guard's coverage
//!
//! The refusal's status, code, sentence and the force flag's spellings are pinned
//! by `state_guard_refusals`, the STATUS an environment blocks in by
//! `delete_application_environment_statuses`, and the whole client sequence around
//! them by `application_lifecycle_guard` — every one of them over a store holding
//! ONE application. What is driven here is the guard's SCOPE, which only a store
//! holding more than one application can show: a guard that counted every
//! environment of the store, or a forced delete that terminated every environment
//! of it, would answer each of those suites exactly as it does now and still refuse
//! deletes AWS serves and tear down environments AWS keeps running.
//!
//! The rows span what the rule generalises over: how many environments the named
//! application holds (none, one, two), how many neighbouring applications hold
//! environments of their own (one, two) and how many each of them holds — and, for
//! the forced delete, that the neighbour's environment survives a teardown of the
//! named application's. Every wait is a poll for the CONDITION under a generous
//! deadline, never a fixed sleep, and nothing asserts on elapsed time.

use crate::harness::{wait_for_status, Emulator, POLL_INTERVAL, SOLUTION_STACK, STATUS_DEADLINE};
// The ONE statement of the sentence this guard refuses with, read from the suite
// that writes it out, so a change to the handler's wording fails both rather than
// moving past one of them.
use crate::state_guard_refusals::unable_to_delete_application;

/// One neighbouring application and the environments IT holds.
type Neighbour = (&'static str, &'static [&'static str]);

/// One row: the application the delete names, the environments it holds, and the
/// neighbours standing beside it in the same store.
struct ScopeRow {
    case: &'static str,
    /// The application `DeleteApplication` names.
    named: &'static str,
    /// The environments that application holds — empty for a row whose delete is
    /// served.
    held: &'static [&'static str],
    /// The other applications of the same store, each with its own environments.
    neighbours: &'static [Neighbour],
}

/// Create the application `name`.
async fn application(emulator: &Emulator, case: &str, name: &str) {
    let created = emulator
        .call("CreateApplication", &[("ApplicationName", name)])
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected 200 from CreateApplication for {name:?}, got {} and body {}",
        created.status, created.body
    );
}

/// Launch `environment` under `application`, on a platform this service publishes.
async fn launch(emulator: &Emulator, case: &str, application: &str, environment: &str) {
    let launched = emulator
        .call(
            "CreateEnvironment",
            &[
                ("ApplicationName", application),
                ("EnvironmentName", environment),
                ("SolutionStackName", SOLUTION_STACK.as_str()),
            ],
        )
        .await;
    assert_eq!(
        launched.status, 200,
        "case {case:?}: expected 200 from CreateEnvironment for {environment:?}, got {} and body {}",
        launched.status, launched.body
    );
}

/// The applications `DescribeApplications` reports under the name `application` —
/// the filtered form a client polling one application's existence sends.
async fn described_applications(emulator: &Emulator, case: &str, application: &str) -> Vec<String> {
    let described = emulator
        .call(
            "DescribeApplications",
            &[("ApplicationNames.member.1", application)],
        )
        .await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: expected 200 from DescribeApplications, got {} and body {}",
        described.status, described.body
    );
    described
        .values_at("Applications/member/ApplicationName")
        .into_iter()
        .map(str::to_string)
        .collect()
}

/// The status `DescribeEnvironments` reports for `environment` under
/// `application` — both filters, with deleted records left out, as a client that
/// knows which application holds the environment reads it.
async fn status_under(
    emulator: &Emulator,
    case: &str,
    application: &str,
    environment: &str,
) -> Option<String> {
    let described = emulator
        .call(
            "DescribeEnvironments",
            &[
                ("ApplicationName", application),
                ("EnvironmentNames.member.1", environment),
                ("IncludeDeleted", "false"),
            ],
        )
        .await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: expected 200 from DescribeEnvironments, got {} and body {}",
        described.status, described.body
    );
    described
        .value("Environments/member/Status")
        .map(str::to_string)
}

/// Look again until `application` is no longer described, under
/// [`STATUS_DEADLINE`] — the CONDITION a client polling its own delete waits on.
async fn wait_until_deleted(emulator: &Emulator, case: &str, application: &str) {
    let started = std::time::Instant::now();
    loop {
        let held = described_applications(emulator, case, application).await;
        if !held.iter().any(|name| name == application) {
            return;
        }
        assert!(
            started.elapsed() < STATUS_DEADLINE,
            "case {case:?}: the deleted application {application:?} is still described as {held:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Build the row's store: the named application with the environments it holds,
/// and each neighbour with its own — every one of them polled to `Ready`, so the
/// delete below meets environments that are running rather than coming up.
async fn settled_store(row: &ScopeRow) -> Emulator {
    let case = row.case;
    let emulator = Emulator::new();
    application(&emulator, case, row.named).await;
    for environment in row.held {
        launch(&emulator, case, row.named, environment).await;
    }
    for (neighbour, environments) in row.neighbours {
        application(&emulator, case, neighbour).await;
        for environment in *environments {
            launch(&emulator, case, neighbour, environment).await;
        }
    }
    for environment in row.held {
        wait_for_status(&emulator, case, environment, "Ready").await;
    }
    for (_, environments) in row.neighbours {
        for environment in *environments {
            wait_for_status(&emulator, case, environment, "Ready").await;
        }
    }
    emulator
}

/// Every neighbour of the row is untouched: still described, with every
/// environment of its own still reporting `Ready`.
async fn neighbours_untouched(emulator: &Emulator, row: &ScopeRow, after: &str) {
    let case = row.case;
    for (neighbour, environments) in row.neighbours {
        let held = described_applications(emulator, case, neighbour).await;
        assert_eq!(
            held,
            vec![(*neighbour).to_string()],
            "case {case:?}: {after} must leave the neighbour {neighbour:?} described, got {held:?}"
        );
        for environment in *environments {
            let status = status_under(emulator, case, neighbour, environment).await;
            assert_eq!(
                status.as_deref(),
                Some("Ready"),
                "case {case:?}: {after} must leave the neighbour's environment {environment:?} \
                 running, it reports {status:?}"
            );
        }
    }
}

/// RULE: an environment another application holds does not block this one's
/// delete — the guard counts the environments of the application the request
/// names, and an application holding none of its own is deleted without the force
/// flag however many environments the store runs beside it.
#[tokio::test]
async fn another_applications_running_environment_does_not_block_a_delete() {
    let rows = [
        ScopeRow {
            case: "one neighbour running one environment",
            named: "scope-free-single",
            held: &[],
            neighbours: &[("scope-busy-single", &["scope-busy-one"])],
        },
        ScopeRow {
            case: "two neighbours running one environment each",
            named: "scope-free-pair",
            held: &[],
            neighbours: &[
                ("scope-busy-pair-a", &["scope-pair-a-env"]),
                ("scope-busy-pair-b", &["scope-pair-b-env"]),
            ],
        },
        ScopeRow {
            case: "one neighbour running two environments",
            named: "scope-free-twin",
            held: &[],
            neighbours: &[("scope-busy-twin", &["scope-twin-one", "scope-twin-two"])],
        },
    ];

    for row in &rows {
        let case = row.case;
        let emulator = settled_store(row).await;
        let deleted = emulator
            .call("DeleteApplication", &[("ApplicationName", row.named)])
            .await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: expected 200 for an application holding no environment of its own, \
             got {} and body {}",
            deleted.status, deleted.body
        );
        assert_eq!(
            deleted.error_code(),
            "",
            "case {case:?}: expected a success envelope, got {}",
            deleted.body
        );
        // The delete it started settles, and nothing of the neighbours went with it.
        wait_until_deleted(&emulator, case, row.named).await;
        neighbours_untouched(&emulator, row, "a neighbour's delete").await;
    }
}

/// RULE: the refusal and the teardown are about the NAMED application — the
/// sentence carries the name the request sent and not the neighbour's, and the
/// forced delete terminates that application's environments alone.
#[tokio::test]
async fn the_guard_and_the_forced_teardown_are_scoped_to_the_named_application() {
    let rows = [
        ScopeRow {
            case: "one environment of its own beside a neighbour's",
            named: "scope-own-single",
            held: &["scope-own-one"],
            neighbours: &[("scope-other-single", &["scope-other-one"])],
        },
        ScopeRow {
            case: "two environments of its own beside two neighbours'",
            named: "scope-own-pair",
            held: &["scope-own-pair-a", "scope-own-pair-b"],
            neighbours: &[
                ("scope-other-pair-a", &["scope-other-pair-a-env"]),
                ("scope-other-pair-b", &["scope-other-pair-b-env"]),
            ],
        },
    ];

    for row in &rows {
        let case = row.case;
        let emulator = settled_store(row).await;

        // The unforced delete is refused, naming the application the REQUEST named.
        let refused = emulator
            .call("DeleteApplication", &[("ApplicationName", row.named)])
            .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400 while it holds a running environment, got {} and \
             body {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code(),
            "InvalidParameterValue",
            "case {case:?}: expected InvalidParameterValue, got body {}",
            refused.body
        );
        let expected = unable_to_delete_application(row.named);
        assert_eq!(
            refused.error_message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            refused.error_message()
        );
        for (neighbour, environments) in row.neighbours {
            assert!(
                !refused.error_message().contains(neighbour),
                "case {case:?}: the refusal must name the requested application and not the \
                 neighbour {neighbour:?}, got {:?}",
                refused.error_message()
            );
            for environment in *environments {
                assert!(
                    !refused.error_message().contains(environment),
                    "case {case:?}: the refusal must not name the neighbour's environment \
                     {environment:?}, got {:?}",
                    refused.error_message()
                );
            }
        }
        neighbours_untouched(&emulator, row, "the refused delete").await;

        // And the forced delete takes this application's own environments and
        // nothing else: each of them reaches `Terminated` while every neighbour
        // goes on running.
        let forced = emulator
            .call(
                "DeleteApplication",
                &[
                    ("ApplicationName", row.named),
                    ("TerminateEnvByForce", "true"),
                ],
            )
            .await;
        assert_eq!(
            forced.status, 200,
            "case {case:?}: expected 200 from the forced delete, got {} and body {}",
            forced.status, forced.body
        );
        for environment in row.held {
            wait_for_status(&emulator, case, environment, "Terminated").await;
        }
        wait_until_deleted(&emulator, case, row.named).await;
        neighbours_untouched(&emulator, row, "the forced delete").await;
    }
}
