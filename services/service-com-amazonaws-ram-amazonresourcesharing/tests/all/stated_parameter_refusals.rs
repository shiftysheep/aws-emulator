// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the words this service refuses a parameter with.
//!
//! The rule the rows below pin, in one sentence: a request this service will not take is
//! refused as HTTP 400 `InvalidParameterException` with the sentence Resource Access Manager
//! words that refusal in — the value as the request supplied it, where the sentence carries
//! one, then fixed text naming what the service takes there — rather than with a clause
//! stating a member path, an expression or a shape's whole value set.
//!
//! So the rows vary along what the rule generalises over:
//!
//! * WHICH value set is broken — the association status, the resource owner, the resource
//!   region scope, the permission feature set and the resource share status — and WHICH
//!   operation the member carrying it belongs to, so the sentence follows the value set and
//!   not the operation;
//! * WHICH value is outside the set: a case variant of a value that is inside it, a value of
//!   another spelling entirely, a value that only looks like one, and the empty string;
//! * WHAT is wrong with the name a managed permission may carry — a character the service
//!   does not take there, a name past the declared maximum, an empty name — against the names
//!   it does take, which are stored and read back;
//! * WHICH filters a read is given at once, where it takes either but not both.
//!
//! And the two halves that are NOT relaxed:
//!
//! * a requirement this service words no sentence for keeps the clause the framework's
//!   constraint walk raises for it, so nothing is reworded by accident;
//! * the page-size range this one read does not apply is served — with the page the service
//!   sizes, and with the resource ARN it was given judged first — while the same bound on
//!   another read still refuses.
//!
//! Every sentence below is written out as AWS words it rather than read from the crate under
//! test, so a change of wording in the service fails here.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// Every suite in this crate calls the service the one way: through `tests/all/harness.rs`.
use super::harness::*;

/// The error class every operation of this service declares for a parameter it will not
/// take (`InvalidParameterException`, `@httpError 400`).
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The error class a malformed ARN earns (`MalformedArnException`, `@httpError 400`).
const MALFORMED_ARN: &str = "MalformedArnException";

/// A resource type a customer managed permission can be created for, as
/// `CreatePermission$resourceType` and `ListResourceTypes` spell one.
const RESOURCE_TYPE: &str = "codebuild:Project";

/// A policy template that reads as the statement `CreatePermission$policyTemplate`
/// documents, so a create is refused for its name alone or not at all.
const GOOD_TEMPLATE: &str = r#"{"Effect":"ALLOW","Action":["codebuild:ListProjects"]}"#;

/// An account outside the one that owns the shares, so a principal in it is external and the
/// share instantiates a policy document on its resource.
const FOREIGN_ACCOUNT: &str = "111122223333";

/// The sentence a value outside the association-status set earns, as AWS words it: the value,
/// then the statuses a caller filters associations by.
fn not_an_association_status(value: &str) -> String {
    format!(
        "{value} is not a valid association status. Valid values are ASSOCIATING, ASSOCIATED, \
         DISASSOCIATING, DISASSOCIATED, and FAILED."
    )
}

/// The sentence a value outside the resource-owner set earns, as AWS words it.
fn not_a_resource_owner(value: &str) -> String {
    format!(
        "{value} is not a valid resource owner. Specify either SELF or OTHER-ACCOUNTS and try \
         again."
    )
}

/// The sentence a value outside the resource-region-scope set earns, as AWS words it.
fn not_a_region_scope(value: &str) -> String {
    format!("{value} is not a valid resource region scope value. Specify a valid value and try again.")
}

/// The sentence a value outside the permission-feature-set set earns, as AWS words it.
fn not_a_feature_set(value: &str) -> String {
    format!(
        "{value} is not a valid feature set. Valid values are STANDARD, PROMOTING_TO_STANDARD, \
         and CREATED_FROM_POLICY."
    )
}

/// The sentence a value outside the resource-share-status set earns, as AWS words it.
fn not_a_share_status(value: &str) -> String {
    format!("{value} is not a valid resource share status. Specify a valid value and try again.")
}

/// The sentence a name spelled with something the service does not take earns: the rule in
/// words, with nothing of the request in it.
const NAME_CHARSET: &str =
    "Permission name can contain only alphabetic characters, numbers, periods, and dashes.";

/// The sentence a name past the declared maximum earns. 36 is `PermissionName`'s declared
/// maximum (`smithy_query(query="shape",shape="PermissionName")`).
const NAME_TOO_LONG: &str =
    "The permission name is too long. Enter a name that is less than 36 characters and try again.";

/// The sentence an empty name earns.
const NAME_EMPTY: &str = "Name cannot be empty. Specify a value for Name and try again.";

/// The sentence a read told both which shares it is about and which status to filter them by
/// earns, for a read of associations and for a read of shares.
const ARNS_AND_ASSOCIATION_STATUS: &str = "You cannot use ResourceShareArns and AssociationStatus \
     in one request. Specify one parameter and try again.";
const ARNS_AND_SHARE_STATUS: &str = "You cannot use ResourceShareArns and ResourceShareStatus in \
     one request. Specify one parameter and try again.";

/// A well-formed resource-share-invitation ARN, which the required member of the pending
/// invitation read takes.
fn invitation_arn() -> String {
    format!("arn:aws:ram:{REGION}:{ACCOUNT}:resource-share-invitation/11111111-2222-3333-4444-555555555555")
}

/// One call to `uri` with `body`.
async fn post(router: &MultiServiceRouter, uri: &str, body: &Value) -> (u16, Value) {
    call(router, "POST", uri, Some(body)).await
}

#[tokio::test]
async fn a_value_outside_a_worded_value_set_is_refused_in_this_services_words() {
    let router = emulator();

    // One row per (value set, operation, value): the sentence follows the value set, so the
    // same set earns the same sentence from every operation whose member targets it.
    let cases: Vec<(&str, &str, Value, String)> = vec![
        (
            "associationStatus of the association read",
            "/getresourceshareassociations",
            json!({"associationType": "RESOURCE", "associationStatus": "ACTIVE"}),
            not_an_association_status("ACTIVE"),
        ),
        (
            "associationStatus cased the other way",
            "/getresourceshareassociations",
            json!({"associationType": "PRINCIPAL", "associationStatus": "associated"}),
            not_an_association_status("associated"),
        ),
        (
            "associationStatus of the permission-association read",
            "/listpermissionassociations",
            json!({"associationStatus": "SUSPEND"}),
            not_an_association_status("SUSPEND"),
        ),
        (
            "resourceOwner of the share read",
            "/getresourceshares",
            json!({"resourceOwner": "self"}),
            not_a_resource_owner("self"),
        ),
        (
            "an empty resourceOwner",
            "/getresourceshares",
            json!({"resourceOwner": ""}),
            not_a_resource_owner(""),
        ),
        (
            "resourceOwner of the principal read",
            "/listprincipals",
            json!({"resourceOwner": "OTHER_ACCOUNTS"}),
            not_a_resource_owner("OTHER_ACCOUNTS"),
        ),
        (
            "resourceOwner of the resource read",
            "/listresources",
            json!({"resourceOwner": "Self"}),
            not_a_resource_owner("Self"),
        ),
        (
            "resourceOwner of the permission listing",
            "/listpermissions",
            json!({"resourceOwner": "self"}),
            not_a_resource_owner("self"),
        ),
        (
            "resourceOwner of the permission-association read",
            "/listpermissionassociations",
            json!({"resourceOwner": "OTHER-ACCOUNT"}),
            not_a_resource_owner("OTHER-ACCOUNT"),
        ),
        (
            "resourceRegionScope of the pending-invitation read",
            "/listpendinginvitationresources",
            json!({
                "resourceShareInvitationArn": invitation_arn(),
                "resourceRegionScope": "EVERYWHERE",
            }),
            not_a_region_scope("EVERYWHERE"),
        ),
        (
            "resourceRegionScope of the resource read",
            "/listresources",
            json!({"resourceOwner": "SELF", "resourceRegionScope": "regional"}),
            not_a_region_scope("regional"),
        ),
        (
            "resourceRegionScope of the resource-type catalog",
            "/listresourcetypes",
            json!({"resourceRegionScope": "ALL_REGIONS"}),
            not_a_region_scope("ALL_REGIONS"),
        ),
        (
            "featureSet of the permission-association read",
            "/listpermissionassociations",
            json!({"featureSet": "PROMOTED"}),
            not_a_feature_set("PROMOTED"),
        ),
        (
            "featureSet cased the other way",
            "/listpermissionassociations",
            json!({"featureSet": "standard"}),
            not_a_feature_set("standard"),
        ),
        (
            "resourceShareStatus of the share read",
            "/getresourceshares",
            json!({"resourceOwner": "SELF", "resourceShareStatus": "ENABLED"}),
            not_a_share_status("ENABLED"),
        ),
        (
            "resourceShareStatus cased the other way",
            "/getresourceshares",
            json!({"resourceOwner": "SELF", "resourceShareStatus": "active"}),
            not_a_share_status("active"),
        ),
    ];

    for (case, uri, body, expected) in &cases {
        let (status, refused) = post(&router, uri, body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            INVALID_PARAMETER,
            "case {case:?}: expected the modelled input error, got {refused:?}"
        );
        assert_eq!(
            &error_message(&refused),
            expected,
            "case {case:?}: expected the service's own sentence, got {refused:?}"
        );
    }
}

#[tokio::test]
async fn the_name_a_managed_permission_may_carry_is_refused_in_words() {
    let router = emulator();

    // Every name the declared spelling admits is taken and reads back, and every name it does
    // not is refused with the rule in words: the rows differ along WHICH character is not
    // taken and HOW the length is wrong.
    let taken = ["a", "probe.one", "probe-one", "probe_one", "9probe", &"N".repeat(36)];
    for name in taken {
        let case = format!("a name the service takes: {name:?}");
        let (status, created) = post(
            &router,
            "/createpermission",
            &json!({
                "name": name,
                "resourceType": RESOURCE_TYPE,
                "policyTemplate": GOOD_TEMPLATE,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to be taken, got {status} with {created:?}"
        );
        let arn = format!("arn:aws:ram:{REGION}:{ACCOUNT}:permission/{name}");
        let (read_status, read) =
            post(&router, "/getpermission", &json!({"permissionArn": arn})).await;
        assert_eq!(
            read_status, 200,
            "case {case:?}: expected the permission to read back, got {read_status} with {read:?}"
        );
    }

    let refused: Vec<(String, Value, &str)> = vec![
        ("a slash".to_string(), json!("probe/one"), NAME_CHARSET),
        ("a space".to_string(), json!("probe one"), NAME_CHARSET),
        ("a colon".to_string(), json!("probe:one"), NAME_CHARSET),
        ("a star".to_string(), json!("probe*"), NAME_CHARSET),
        (
            "one character past the declared maximum".to_string(),
            json!("N".repeat(37)),
            NAME_TOO_LONG,
        ),
        (
            "far past the declared maximum".to_string(),
            json!("N".repeat(200)),
            NAME_TOO_LONG,
        ),
        ("an empty name".to_string(), json!(""), NAME_EMPTY),
    ];
    for (case, name, expected) in &refused {
        let (status, answered) = post(
            &router,
            "/createpermission",
            &json!({
                "name": name,
                "resourceType": RESOURCE_TYPE,
                "policyTemplate": GOOD_TEMPLATE,
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {answered:?}"
        );
        assert_eq!(
            error_code(&answered),
            INVALID_PARAMETER,
            "case {case:?}: expected the modelled input error, got {answered:?}"
        );
        let message = error_message(&answered);
        assert_eq!(
            message, *expected,
            "case {case:?}: expected the rule in words, got {message:?}"
        );
        // The sentence states the rule, so it carries neither the expression behind it nor
        // the name it refused.
        let refused_name = name.as_str().unwrap_or_default();
        assert!(
            !message.contains("[\\w") && (refused_name.is_empty() || !message.contains(refused_name)),
            "case {case:?}: the sentence must report neither the expression nor the name, got \
             {message:?}"
        );
    }
}

#[tokio::test]
async fn a_requirement_this_service_words_no_sentence_for_keeps_the_constraint_clause() {
    let router = emulator();

    // Nothing is reworded by accident: a value set this service words no sentence for, a
    // member the shape requires and the request left out, and a page-size bound another read
    // applies are all stated as the framework's own clause.
    let cases: Vec<(&str, &str, Value)> = vec![
        (
            "a permissionStatus outside its set",
            "/listpermissions",
            json!({"permissionStatus": "attachable"}),
        ),
        (
            "an associationType outside its set",
            "/getresourceshareassociations",
            json!({"associationType": "RESOURCES"}),
        ),
        (
            "a required member the request left out",
            "/getresourceshares",
            json!({}),
        ),
        (
            "a page size past the maximum of a read that applies it",
            "/getresourceshares",
            json!({"resourceOwner": "SELF", "maxResults": 501}),
        ),
    ];

    for (case, uri, body) in &cases {
        let (status, refused) = post(&router, uri, body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            INVALID_PARAMETER,
            "case {case:?}: expected the modelled input error, got {refused:?}"
        );
        let message = error_message(&refused);
        assert!(
            message.contains("validation error") && message.contains("failed to satisfy"),
            "case {case:?}: expected the constraint walk's own clause, got {message:?}"
        );
    }
}

#[tokio::test]
async fn the_page_size_range_the_resource_policy_read_does_not_apply_is_served() {
    let router = emulator();

    // One share that shares one resource with an account outside the organization, so the
    // resource carries exactly one instantiated policy document.
    let created = create_ok(
        &router,
        "the shared resource",
        &json!({
            "name": "page-size-probe",
            "resourceArns": [LOCAL_RESOURCE],
            "principals": [FOREIGN_ACCOUNT],
        }),
    )
    .await;
    let share_arn = arn_of("the shared resource", &created);

    // Every page size, inside the declared range and outside both ends of it, is served with
    // the page this service sizes: the one document this resource carries.
    for max_results in [None, Some(0), Some(1), Some(500), Some(501), Some(100_000)] {
        let case = format!("maxResults {max_results:?}");
        let mut body = json!({"resourceArns": [LOCAL_RESOURCE]});
        if let Some(size) = max_results {
            body["maxResults"] = json!(size);
        }
        let (status, reported) = post(&router, "/getresourcepolicies", &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {reported:?}"
        );
        assert_eq!(
            reported
                .get("policies")
                .and_then(Value::as_array)
                .map(Vec::len),
            Some(1),
            "case {case:?}: expected the one document this resource carries, got {reported:?}"
        );
    }

    // And the request is judged by the ARN it names, which is classified before any page is
    // built: a page size past the declared maximum does not pre-empt it.
    for (case, arn, expected) in [
        (
            "a value that is not an ARN",
            "subnet-1111".to_string(),
            MALFORMED_ARN,
        ),
        (
            "an ARN of a type this service cannot share",
            share_arn.clone(),
            MALFORMED_ARN,
        ),
    ] {
        let (status, refused) = post(
            &router,
            "/getresourcepolicies",
            &json!({"resourceArns": [arn], "maxResults": 501}),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            expected,
            "case {case:?}: expected the ARN to be judged first, got {refused:?}"
        );
    }
}

#[tokio::test]
async fn a_read_is_not_told_both_which_shares_and_which_status() {
    let router = emulator();
    let created = create_ok(
        &router,
        "the share",
        &json!({
            "name": "filter-pair-probe",
            "resourceArns": [LOCAL_RESOURCE],
            "principals": [FOREIGN_ACCOUNT],
        }),
    )
    .await;
    let arn = arn_of("the share", &created);

    // Either filter alone is served; the two together are refused, by both reads that take
    // the pair, with the sentence naming the two parameters.
    let cases: Vec<(&str, &str, Value, Option<&str>)> = vec![
        (
            "the share read, shares alone",
            "/getresourceshares",
            json!({"resourceOwner": "SELF", "resourceShareArns": [arn.clone()]}),
            None,
        ),
        (
            "the share read, status alone",
            "/getresourceshares",
            json!({"resourceOwner": "SELF", "resourceShareStatus": "ACTIVE"}),
            None,
        ),
        (
            "the share read, both",
            "/getresourceshares",
            json!({
                "resourceOwner": "SELF",
                "resourceShareArns": [arn.clone()],
                "resourceShareStatus": "ACTIVE",
            }),
            Some(ARNS_AND_SHARE_STATUS),
        ),
        (
            "the association read, shares alone",
            "/getresourceshareassociations",
            json!({"associationType": "PRINCIPAL", "resourceShareArns": [arn.clone()]}),
            None,
        ),
        (
            "the association read, status alone",
            "/getresourceshareassociations",
            json!({"associationType": "PRINCIPAL", "associationStatus": "ASSOCIATING"}),
            None,
        ),
        (
            "the association read, both",
            "/getresourceshareassociations",
            json!({
                "associationType": "PRINCIPAL",
                "resourceShareArns": [arn.clone()],
                "associationStatus": "ASSOCIATING",
            }),
            Some(ARNS_AND_ASSOCIATION_STATUS),
        ),
    ];

    for (case, uri, body, expected) in &cases {
        let (status, answered) = post(&router, uri, body).await;
        match expected {
            None => assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} with {answered:?}"
            ),
            Some(sentence) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400, got {status} with {answered:?}"
                );
                assert_eq!(
                    error_code(&answered),
                    INVALID_PARAMETER,
                    "case {case:?}: expected the modelled input error, got {answered:?}"
                );
                assert_eq!(
                    error_message(&answered),
                    *sentence,
                    "case {case:?}: expected the service's own sentence, got {answered:?}"
                );
            }
        }
    }
}
