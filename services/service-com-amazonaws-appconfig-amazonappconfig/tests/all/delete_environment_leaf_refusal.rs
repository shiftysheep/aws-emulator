// SPDX-License-Identifier: CC0-1.0

//! The dimensions only `DeleteEnvironment` has, over the lookup-subject rule its siblings share.
//!
//! The rule under test, in one sentence: a delete addressed at a resource nested under a parent
//! resolves the whole path as ONE lookup of the resource it addresses, so a path that resolves
//! nothing is refused as that LEAF — `ResourceNotFoundException` (HTTP 404) in the leaf kind's
//! own template, naming every identifier the request scoped the lookup with and the account it
//! was scoped to — whichever level of the path is the unresolvable one, however it came to
//! resolve nothing, and whatever else the request asked for.
//!
//! `crate::nested_resource_lookup_subject` tables that rule across the operations addressed at a
//! nested resource, the delete among them, and over the FORMS an unresolvable identifier takes;
//! this suite adds what only a delete has, reusing that suite's own assertion so the two cannot
//! state the refusal differently:
//!
//! * WHY the path resolves nothing — never created, the environment deleted, or the application
//!   that held it deleted after it — since a path that stopped resolving is refused exactly as
//!   one that never resolved;
//! * which `DeletionProtectionCheck` the call asks for (every value the model declares, plus the
//!   header omitted), since the check decides whether an environment that IS there may be
//!   removed and so says nothing about a path addressing none;
//! * the WHOLE sentence rather than its opening, the delete being refused by the lookup itself
//!   rather than by a component it relays;
//! * and the bound one character PAST the member's modelled `@length` maximum, which never
//!   reaches the lookup at all: that is a constraint refusal (`BadRequestException`, HTTP 400),
//!   not a miss.
//!
//! `DeleteEnvironment` is `DELETE /applications/{ApplicationId}/environments/{EnvironmentId}`
//! with success 204, both path labels `@required` `@httpLabel` targeting `Name` (`@length`
//! 1..64), and `ResourceNotFoundException` at 404
//! (`smithy_query(query="operation",operation="DeleteEnvironment")`).
//!
//! Every row drives a real HTTP request through the router the emulator's front door uses, and
//! ends by reading back the environment the account does hold, so a row pins a refusal that
//! removed nothing rather than a delete that landed.

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::appconfig_workflow::{
    account, create_application, create_environment, json_call, router, send, Answer,
};
use crate::nested_resource_lookup_subject::{assert_refused_as, NAME_MAX_LENGTH};

/// The `@length` minimum of `ApplicationId` and `EnvironmentId`
/// (`smithy_query(query="operation",operation="DeleteEnvironment")`).
const NAME_MIN_LENGTH: usize = 1;

/// Every value the model declares for `DeletionProtectionCheck`, plus the header omitted
/// (`smithy_query(query="operation",operation="DeleteEnvironment")`).
const DELETION_PROTECTION_CHECKS: [Option<&str>; 4] =
    [None, Some("ACCOUNT_DEFAULT"), Some("APPLY"), Some("BYPASS")];

/// `DELETE /applications/{application}/environments/{environment}`, asking for `check` when the
/// caller sends the deletion-protection header.
async fn delete_environment(
    router: &MultiServiceRouter,
    application: &str,
    environment: &str,
    check: Option<&str>,
) -> Answer {
    let headers: Vec<(&str, String)> = check
        .map(|check| vec![("x-amzn-deletion-protection-check", check.to_string())])
        .unwrap_or_default();
    send(
        router,
        "DELETE",
        &format!("/applications/{application}/environments/{environment}"),
        "application/json",
        Vec::new(),
        &headers,
    )
    .await
}

/// `DELETE` a resource, asserting it answered the modelled 204.
async fn delete_ok(router: &MultiServiceRouter, case: &str, uri: &str) {
    let answer = send(router, "DELETE", uri, "application/json", Vec::new(), &[]).await;
    assert_eq!(
        answer.status,
        204,
        "case {case:?}: the delete must answer the modelled 204, got {} / {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
}

/// `GET /applications/{application}/environments/{environment}`.
async fn get_environment(
    router: &MultiServiceRouter,
    application: &str,
    environment: &str,
) -> Answer {
    json_call(
        router,
        "GET",
        &format!("/applications/{application}/environments/{environment}"),
        &Value::Null,
    )
    .await
}

/// A delete whose path resolves no environment is refused as that ENVIRONMENT — the whole
/// sentence, naming both path identifiers and the serving account — however the path came to
/// resolve nothing and whichever deletion-protection check the call asks for.
#[tokio::test]
async fn a_delete_whose_path_misses_names_the_environment_whatever_the_check() {
    let router = router();
    let account = account();
    let application = create_application(&router, "delete-lookup-subject").await;
    // The environment the account holds, which every row reads back untouched.
    let held = create_environment(&router, &application, "held").await;

    // An environment this application held until it was deleted.
    let removed = create_environment(&router, &application, "removed").await;
    delete_ok(
        &router,
        "the environment removed first",
        &format!("/applications/{application}/environments/{removed}"),
    )
    .await;

    // And a whole application deleted after the environment it held, so a row addresses a path
    // whose PARENT stopped existing.
    let gone_application = create_application(&router, "delete-lookup-gone").await;
    let orphaned = create_environment(&router, &gone_application, "orphaned").await;
    delete_ok(
        &router,
        "the environment of the application removed next",
        &format!("/applications/{gone_application}/environments/{orphaned}"),
    )
    .await;
    delete_ok(
        &router,
        "the application removed after the environment it held",
        &format!("/applications/{gone_application}"),
    )
    .await;

    // (case, the ApplicationId the request carries, the EnvironmentId it carries)
    let rows: Vec<(&str, String, String)> = vec![
        (
            "an environment id of the minted shape that was never minted",
            application.clone(),
            "nosuche".to_string(),
        ),
        (
            "an environment id at the member's length minimum",
            application.clone(),
            "e".repeat(NAME_MIN_LENGTH),
        ),
        (
            "an environment id at the member's length maximum",
            application.clone(),
            "e".repeat(NAME_MAX_LENGTH),
        ),
        (
            "an environment this application held until it was deleted",
            application.clone(),
            removed.clone(),
        ),
        (
            "an application that held the environment until it was deleted",
            gone_application.clone(),
            orphaned.clone(),
        ),
        (
            "an application id that was never minted",
            "zzzzzzz".to_string(),
            held.clone(),
        ),
        (
            "neither identifier resolves",
            "zzzzzzz".to_string(),
            "nosuche".to_string(),
        ),
    ];

    for (case, application_id, environment_id) in &rows {
        let expected = format!(
            "Environment with Application Id {application_id} and Environment Id \
             {environment_id} could not be found for account {account}."
        );
        for check in DELETION_PROTECTION_CHECKS {
            let case = format!("{case} with deletion-protection check {check:?}");
            let answer = delete_environment(&router, application_id, environment_id, check).await;
            assert_refused_as(&case, "DeleteEnvironment", &answer, &expected);
            let message = answer.string("Message").unwrap_or_default();
            assert_eq!(
                message, expected,
                "case {case:?}: DeleteEnvironment must state exactly {expected:?}, got {message:?}"
            );
        }

        // None of those refusals removed anything.
        let still_there = get_environment(&router, &application, &held).await;
        assert_eq!(
            still_there.status,
            200,
            "case {case:?}: the environment the application holds must still be reported, got {} \
             / {}",
            still_there.status,
            String::from_utf8_lossy(&still_there.body)
        );
    }
}

/// An identifier one character PAST the member's modelled `@length` maximum never reaches the
/// lookup at all: it is refused as a malformed request (`BadRequestException`, HTTP 400) rather
/// than as a resource that could not be found.
#[tokio::test]
async fn an_identifier_past_the_modelled_maximum_is_a_constraint_refusal() {
    let router = router();
    let application = create_application(&router, "delete-lookup-bounds").await;
    let held = create_environment(&router, &application, "held").await;

    let too_long = "x".repeat(NAME_MAX_LENGTH + 1);
    for (case, application_id, environment_id) in [
        (
            "an environment id one past the maximum",
            application.clone(),
            too_long.clone(),
        ),
        (
            "an application id one past the maximum",
            too_long.clone(),
            held.clone(),
        ),
    ] {
        let answer = delete_environment(&router, &application_id, &environment_id, None).await;
        assert_eq!(
            answer.status,
            400,
            "case {case:?}: DeleteEnvironment must answer 400 for an identifier past the modelled \
             maximum, got {} / {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        assert!(
            answer.error_code().contains("BadRequestException"),
            "case {case:?}: DeleteEnvironment must answer BadRequestException, got {:?}",
            answer.error_code()
        );
    }

    // Neither refusal removed the environment the application holds.
    let still_there = get_environment(&router, &application, &held).await;
    assert_eq!(
        still_there.status,
        200,
        "the environment the application holds must still be reported, got {} / {}",
        still_there.status,
        String::from_utf8_lossy(&still_there.body)
    );
}
