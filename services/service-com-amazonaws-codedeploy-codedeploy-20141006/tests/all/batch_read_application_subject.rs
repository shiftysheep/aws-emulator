// SPDX-License-Identifier: CC0-1.0

//! WHICH SUBJECT the BATCH read of an application's deployment groups names when the
//! application is not there, driven over the wire.
//!
//! RULE under test: the batch read answers out of two lookups and states the subject of the
//! one that failed. The account's own record for the `applicationName` is read first, so a
//! name this account HAS HELD an application under — one created and then deleted — resolves
//! to a record that no longer names a live application and is refused for the APPLICATION the
//! caller asked for: `ApplicationDoesNotExistException`, HTTP 400, `No application found for
//! name: <applicationName>`. A name the account has NEVER held resolves to nothing at all, so
//! what the read can report is the account whose applications it searched: `Applications not
//! found for <accountId>`, which carries no name from the request.
//!
//! The singular readers addressed to ONE application take the first lookup only, so they name
//! the application whichever class the name falls in — which is what keeps the two subjects
//! from being confused for one another.
//!
//! Every row of the tables below differs along what the rule generalises over: the form of the
//! application name (a short one, one at the modelled maximum length, one built from the
//! punctuation `ApplicationName`'s pattern allows), whether the application was ever created,
//! whether it carried a deployment group before it was deleted, and the batch of deployment
//! group names sent beside it. Every call goes through the same front door a client uses.

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{refused_sentence, seeded_group, Emulator};

/// The most characters an `applicationName` carries
/// (`smithy_query(query="shape", shape="ApplicationName")` gives `@length(1, 100)`).
const MAX_NAME_LENGTH: usize = 100;

/// The compute platform the seeded applications are created on; nothing here turns on it.
const SERVER: &str = "Server";

/// The error class both subjects are stated under.
const APPLICATION_DOES_NOT_EXIST: &str = "ApplicationDoesNotExistException";

/// The fixed text of the account-scoped sentence, up to the account id. Spelled out here
/// rather than read from the service, so a later edit to the service's own wording fails this
/// suite instead of passing it.
const APPLICATIONS_NOT_FOUND: &str = "Applications not found for ";

/// The fixed text of the sentence that names the application, which the name FOLLOWS.
const NO_APPLICATION_FOUND: &str = "No application found for name: ";

/// RULE: a name this account has HELD an application under is refused by NAME, and the same
/// name is still named by the singular reader.
#[tokio::test]
async fn a_name_the_account_has_held_is_refused_by_name() {
    let at_bound = "h".repeat(MAX_NAME_LENGTH);
    // Rows differ along the form of the name, whether the application carried a deployment
    // group before it was deleted, and the batch sent beside it.
    let rows: Vec<(&str, String, bool, Value)> = vec![
        (
            "a short name, deleted with its group",
            "held-and-deleted".to_string(),
            true,
            json!(["held-and-deleted-dg"]),
        ),
        (
            "a name at the modelled maximum length",
            at_bound,
            false,
            json!(["dg"]),
        ),
        (
            "a name of the punctuation the pattern allows, never given a group",
            "held+=,.@_-".to_string(),
            false,
            json!(["dg"]),
        ),
        (
            "several deployment group names in the batch",
            "held-many".to_string(),
            false,
            json!(["a", "b", "c"]),
        ),
    ];

    for (case, name, with_group, group_names) in &rows {
        // One emulator per row, so a row cannot see another row's record of a name.
        let emulator = Emulator::new();
        if *with_group {
            seeded_group(&emulator, name, SERVER).await;
        } else {
            emulator
                .ok(
                    "CreateApplication",
                    json!({"applicationName": name, "computePlatform": SERVER}),
                )
                .await;
        }
        emulator
            .ok("DeleteApplication", json!({"applicationName": name}))
            .await;

        let actual = refused_sentence(
            &emulator,
            case,
            "BatchGetDeploymentGroups",
            json!({"applicationName": name, "deploymentGroupNames": group_names}),
            APPLICATION_DOES_NOT_EXIST,
        )
        .await;
        let expected = format!("{NO_APPLICATION_FOUND}{name}");
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );

        // The singular reader of the same name states the same subject, so the batch has not
        // taken a sentence of its own for a name the account has held.
        let named = refused_sentence(
            &emulator,
            case,
            "GetApplication",
            json!({"applicationName": name}),
            APPLICATION_DOES_NOT_EXIST,
        )
        .await;
        assert_eq!(
            named, expected,
            "case {case:?}: expected the single reader to state {expected:?}, got {named:?}"
        );
    }
}

/// RULE: a name the account has NEVER held is refused against the ACCOUNT whose applications
/// the batch searched, carrying no name from the request — while the singular reader still
/// names the application.
#[tokio::test]
async fn a_name_the_account_has_never_held_is_refused_against_the_account() {
    let at_bound = "g".repeat(MAX_NAME_LENGTH);
    let rows: Vec<(&str, String, Value)> = vec![
        ("a short name", "never-held".to_string(), json!(["dg"])),
        (
            "a name at the modelled maximum length",
            at_bound,
            json!(["dg"]),
        ),
        (
            "a name of the punctuation the pattern allows",
            "ghost+=,.@_-".to_string(),
            json!(["dg"]),
        ),
        (
            "several deployment group names in the batch",
            "never-held-many".to_string(),
            json!(["a", "b", "c"]),
        ),
    ];

    let emulator = Emulator::new();
    // An application the account DOES hold, so the account is not empty and the subject
    // cannot be following from "this account has no applications".
    seeded_group(&emulator, "batch-subject-held", SERVER).await;
    let account = engine::emulator_account_id();
    let expected = format!("{APPLICATIONS_NOT_FOUND}{account}");

    for (case, ghost, group_names) in &rows {
        let actual = refused_sentence(
            &emulator,
            case,
            "BatchGetDeploymentGroups",
            json!({"applicationName": ghost, "deploymentGroupNames": group_names}),
            APPLICATION_DOES_NOT_EXIST,
        )
        .await;
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        assert!(
            !actual.contains(ghost.as_str()),
            "case {case:?}: a name the account has never held is reported against the account \
             rather than by the name {ghost:?}, got {actual:?}"
        );

        let named = refused_sentence(
            &emulator,
            case,
            "GetApplication",
            json!({"applicationName": ghost}),
            APPLICATION_DOES_NOT_EXIST,
        )
        .await;
        assert_eq!(
            named,
            format!("{NO_APPLICATION_FOUND}{ghost}"),
            "case {case:?}: expected the single reader to name the application, got {named:?}"
        );
    }
}

/// RULE: the subject follows the account's record of the NAME, and nothing else — the same
/// name is refused with the same sentence whether the handler resolved the application or the
/// batch was refused for the application AHEAD of a deployment group name past its modelled
/// maximum length (`smithy_query(query="shape", shape="DeploymentGroupName")` gives
/// `@length(1, 100)`), which this service resolves the application before measuring.
///
/// Rows differ along the length of the group name sent beside the application — at the bound,
/// one past it and far past it — crossed with whether the account has HELD the name.
#[tokio::test]
async fn the_subject_is_the_same_whichever_refusal_path_answers() {
    // (case, how long the deployment group name sent beside the application is)
    let lengths: &[(&str, usize)] = &[
        ("a group name at the modelled maximum length", MAX_NAME_LENGTH),
        ("a group name one past the bound", MAX_NAME_LENGTH + 1),
        ("a group name far past the bound", MAX_NAME_LENGTH * 4),
    ];
    let held = "subject-path-held";
    let never_held = "subject-path-never-held";

    let emulator = Emulator::new();
    // A name the account HAS held: created, given a group, then deleted.
    seeded_group(&emulator, held, SERVER).await;
    emulator
        .ok("DeleteApplication", json!({"applicationName": held}))
        .await;
    let account = engine::emulator_account_id();

    for (case, length) in lengths {
        let group_name = "p".repeat(*length);

        let by_name = refused_sentence(
            &emulator,
            case,
            "BatchGetDeploymentGroups",
            json!({"applicationName": held, "deploymentGroupNames": [&group_name]}),
            APPLICATION_DOES_NOT_EXIST,
        )
        .await;
        assert_eq!(
            by_name,
            format!("{NO_APPLICATION_FOUND}{held}"),
            "case {case:?}: a name the account has held is refused by name whichever path \
             answers, got {by_name:?}"
        );
        assert!(
            !by_name.contains(account),
            "case {case:?}: a name the account has held is not reported against the account \
             {account:?}, got {by_name:?}"
        );

        let by_account = refused_sentence(
            &emulator,
            case,
            "BatchGetDeploymentGroups",
            json!({"applicationName": never_held, "deploymentGroupNames": [&group_name]}),
            APPLICATION_DOES_NOT_EXIST,
        )
        .await;
        assert_eq!(
            by_account,
            format!("{APPLICATIONS_NOT_FOUND}{account}"),
            "case {case:?}: a name the account has never held is refused against the account \
             whichever path answers, got {by_account:?}"
        );
    }
}

/// RULE: re-creating a name the account has held leaves the batch read answering that
/// application again, and deleting it a second time returns it to the by-name subject — the
/// account's record of the name outlives every delete.
#[tokio::test]
async fn a_recreated_name_is_answered_again_and_keeps_its_subject_when_deleted_again() {
    let emulator = Emulator::new();
    let name = "held-recreated";
    let group = seeded_group(&emulator, name, SERVER).await;

    // Held: the batch is answered rather than refused.
    let answered = emulator
        .ok(
            "BatchGetDeploymentGroups",
            json!({"applicationName": name, "deploymentGroupNames": [&group]}),
        )
        .await;
    assert_eq!(
        answered["deploymentGroupsInfo"][0]["applicationName"].as_str(),
        Some(name),
        "case \"held\": expected the batch to answer for {name}, got {answered}"
    );

    for round in ["the first delete", "the second delete"] {
        emulator
            .ok("DeleteApplication", json!({"applicationName": name}))
            .await;
        let actual = refused_sentence(
            &emulator,
            round,
            "BatchGetDeploymentGroups",
            json!({"applicationName": name, "deploymentGroupNames": [&group]}),
            APPLICATION_DOES_NOT_EXIST,
        )
        .await;
        assert_eq!(
            actual,
            format!("{NO_APPLICATION_FOUND}{name}"),
            "case {round:?}: expected the application to be named, got {actual:?}"
        );
        // Re-create it for the next round; after the last one nothing reads it again.
        emulator
            .ok(
                "CreateApplication",
                json!({"applicationName": name, "computePlatform": SERVER}),
            )
            .await;
    }
}
