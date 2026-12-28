// SPDX-License-Identifier: CC0-1.0

//! WHICH NAME the delete-blocked refusal carries, over the names an application may
//! be created under.
//!
//! RULE: the sentence `DeleteApplication` refuses with while the application still
//! holds an environment that has not reached `Terminated` has exactly one variable
//! part — the `ApplicationName` the REQUEST carried — reproduced as the caller sent
//! it, whatever that name is made of; the fixed text around it never changes, and
//! the refused delete destroys nothing. An `ApplicationName` is bounded by its
//! modelled `@length` of 1 to 100 and carries no `@pattern` the model declares, so
//! every name inside those bounds is one a client may create and one this sentence
//! has to carry back.
//!
//! ## What this suite adds to the refusal's own coverage
//!
//! The refusal's status, code, sentence and the application surviving it are pinned
//! over the force flag's spellings, how many environments the application holds and
//! which status each of them reports (`state_guard_refusals`,
//! `delete_application_environment_statuses`), across the services an environment's
//! configuration names (`application_lifecycle_guard`), across Regions
//! (`delete_application_guard_scope`) and over a store already holding other
//! environments (`lifecycle_settles_in_a_filled_store`) — every one of them with a
//! name made of the lowercase letters and hyphens a fixture happens to use.
//!
//! What is driven HERE is the NAME dimension: the modelled minimum length of one
//! character, a name carrying each character XML reserves, a name whose own text
//! opens the error envelope's elements, and a name written outside ASCII. A
//! response is read the way a client reads one — through the readers
//! `application_lifecycle_guard` already exports, which decode the entities the
//! envelope escapes ([`crate::harness::xml_decoded`]) — so a name that reaches the
//! caller altered, or an envelope a client could not parse at all, fails here
//! instead of being read as the name that was sent.
//!
//! Every row drives the whole sequence the guard sits in: the launch answers
//! `Launching`, the environment settles in `Ready`, the unforced delete is refused
//! while the application and its environment survive untouched, and the identical
//! call with `TerminateEnvByForce` set is served and the application stops being
//! described. Every wait is a poll for the CONDITION under a generous deadline,
//! never a fixed sleep, and nothing asserts on elapsed time.

use crate::application_lifecycle_guard::{
    described_applications, environment_status, wait_until_deleted,
};
use crate::harness::{wait_for_status, Emulator, SOLUTION_STACK};
// The ONE statement of the sentence this guard refuses with, read from the suite
// that writes it out, so a change to the handler's wording fails both rather than
// moving past one of them.
use crate::state_guard_refusals::unable_to_delete_application;

/// One row: a name an application may be created under, and the environment the
/// application holds while the delete is refused.
struct NameRow {
    case: &'static str,
    /// The `ApplicationName` the request carries — the sentence's only variable
    /// part.
    application: &'static str,
    /// The environment launched under it, named inside `EnvironmentName`'s own
    /// modelled bounds (4 to 40 characters).
    environment: &'static str,
}

#[tokio::test]
async fn the_delete_blocked_refusal_carries_the_application_name_the_request_sent() {
    // The rows span what the rule generalises over: what the name is MADE OF. Each
    // one is inside `ApplicationName`'s modelled bounds of 1 to 100 characters, and
    // the maximum length itself is driven by `state_guard_refusals`.
    let rows = [
        NameRow {
            case: "a name at the modelled minimum of one character",
            application: "a",
            environment: "refusal-name-minimum",
        },
        NameRow {
            case: "a name carrying every character XML reserves",
            application: "refusal & <name> \"quoted\" 'apostrophe'",
            environment: "refusal-name-escaped",
        },
        NameRow {
            // No path separator: an application name is a path segment of the names
            // this service builds from it, so `/` is the one character it cannot
            // carry (`service::constraint_clauses::APPLICATION_NAME_PATTERN`).
            case: "a name whose own text opens the error envelope's elements",
            application: "<ErrorResponse><Error><Message>spoofed",
            environment: "refusal-name-envelope",
        },
        NameRow {
            case: "a name written outside ASCII",
            application: "refusal-приложение-日本語",
            environment: "refusal-name-unicode",
        },
    ];

    for row in rows {
        let case = row.case;
        // A fresh emulator per row, so what one row's application holds says
        // nothing about the next row's.
        let emulator = Emulator::new();
        let created = emulator
            .call("CreateApplication", &[("ApplicationName", row.application)])
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected 200 from CreateApplication, got {} and body {}",
            created.status, created.body
        );
        // The name is the account's record as sent, read back through the reader a
        // client polls the application's existence with.
        let held = described_applications(&emulator, case, row.application).await;
        assert_eq!(
            held,
            vec![row.application.to_string()],
            "case {case:?}: expected exactly that application described, got {held:?}"
        );

        let launched = emulator
            .call(
                "CreateEnvironment",
                &[
                    ("ApplicationName", row.application),
                    ("EnvironmentName", row.environment),
                    ("SolutionStackName", SOLUTION_STACK.as_str()),
                ],
            )
            .await;
        assert_eq!(
            launched.status, 200,
            "case {case:?}: expected 200 from CreateEnvironment, got {} and body {}",
            launched.status, launched.body
        );
        assert_eq!(
            launched.value("Status"),
            Some("Launching"),
            "case {case:?}: expected the launch to answer Launching, got {}",
            launched.body
        );
        // The CONDITION the guard is reachable in: the launch settles, polled for
        // rather than waited out.
        wait_for_status(&emulator, case, row.environment, "Ready").await;

        let refused = emulator
            .call("DeleteApplication", &[("ApplicationName", row.application)])
            .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400, got {} and body {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code(),
            "InvalidParameterValue",
            "case {case:?}: expected InvalidParameterValue, got body {}",
            refused.body
        );
        let expected = unable_to_delete_application(row.application);
        assert_eq!(
            refused.error_message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?} in body {}",
            refused.error_message(),
            refused.body
        );
        // Nothing was destroyed: the application is still described under the name
        // it was created with, and its environment still reports the status it had.
        let held = described_applications(&emulator, case, row.application).await;
        assert_eq!(
            held,
            vec![row.application.to_string()],
            "case {case:?}: the refused delete must leave exactly that application \
             described, got {held:?}"
        );
        assert_eq!(
            environment_status(&emulator, case, row.application, row.environment)
                .await
                .as_deref(),
            Some("Ready"),
            "case {case:?}: the refused delete must leave the environment as it was"
        );

        // And the identical call with the flag set is served: the environment goes
        // with the application, which stops being described.
        let forced = emulator
            .call(
                "DeleteApplication",
                &[
                    ("ApplicationName", row.application),
                    ("TerminateEnvByForce", "true"),
                ],
            )
            .await;
        assert_eq!(
            forced.status, 200,
            "case {case:?}: expected 200 from the forced delete, got {} and body {}",
            forced.status, forced.body
        );
        wait_until_deleted(&emulator, case, row.application).await;
    }
}
