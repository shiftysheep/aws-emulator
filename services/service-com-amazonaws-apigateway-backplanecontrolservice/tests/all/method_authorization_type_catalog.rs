// SPDX-License-Identifier: CC0-1.0

//! WHICH `authorizationType` a `Method` can be configured with, and what happens to a value
//! outside that set.
//!
//! THE RULE UNDER TEST:
//!
//! > A method's `authorizationType` is one of the values the member publishes — `NONE`,
//! > `AWS_IAM`, `CUSTOM`, `COGNITO_USER_POOLS` (and the `JWT` type an authorizer of that type
//! > guards a method with) — stored under the catalog's own spelling whichever case the
//! > request wrote it in; a value outside the set is refused `400 BadRequestException` and
//! > nothing is stored, whether the record is being created (`PutMethod`) or patched
//! > (`UpdateMethod`).
//!
//! `PutMethod$authorizationType` is modelled as a required `String` with no enumerated type
//! behind it, so the set is the member's documentation rather than the model's, and the check
//! is the handler's own.
//!
//! The rows differ along what the rule generalises over: each value of the catalog, the case
//! it is written in (upper, lower, mixed), and the values outside it — a word of no catalog,
//! a near miss of an admitted value, the empty string, and a value of ANOTHER catalog of this
//! same service (`AuthorizerType`'s `TOKEN`, which is a type an authorizer carries and not an
//! authorization a method carries).

use serde_json::{json, Value};

use crate::rest_api_lifecycle::{create_api, resource_under, Answer, Gateway};

/// The sentence API Gateway refuses a value outside the catalog with: fixed text naming the
/// member in the record's spelling and listing the catalog, comma-separated with no spaces, in
/// the order `Method$authorizationType`'s documentation publishes it — the sentence this
/// operation's other catalog is refused with, written for this member
/// (`crate::put_method` has the recorded `Invalid HttpMethod specified. Valid options are …`).
const INVALID_AUTHORIZATION_TYPE: &str =
    "Invalid AuthorizationType specified. Valid options are NONE,AWS_IAM,CUSTOM,COGNITO_USER_POOLS";

/// The verb every case puts its method under.
const VERB: &str = "GET";

/// Put a method on `resource` with the `authorizationType` `declared`, as the caller wrote
/// it.
async fn put_method(gateway: &Gateway, api: &str, resource: &str, declared: &str) -> Answer {
    gateway
        .call(
            "PUT",
            &format!("/restapis/{api}/resources/{resource}/methods/{VERB}"),
            Some(json!({ "authorizationType": declared })),
        )
        .await
}

/// Patch the `authorizationType` of the method on `resource` to `declared`.
async fn update_method(gateway: &Gateway, api: &str, resource: &str, declared: &str) -> Answer {
    gateway
        .call(
            "PATCH",
            &format!("/restapis/{api}/resources/{resource}/methods/{VERB}"),
            Some(json!({
                "patchOperations": [
                    { "op": "replace", "path": "/authorizationType", "value": declared }
                ]
            })),
        )
        .await
}

/// The `authorizationType` the stored method reports, read back through `GetMethod`.
async fn stored_authorization_type(gateway: &Gateway, api: &str, resource: &str) -> Option<String> {
    let read = gateway
        .call(
            "GET",
            &format!("/restapis/{api}/resources/{resource}/methods/{VERB}"),
            None,
        )
        .await;
    read.body
        .get("authorizationType")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The refusal a value outside the catalog earns, asserted the same way for both operations.
///
/// `sentence` is the message the refusal must carry, and `None` for a value another rule of the
/// same member refuses FIRST — an empty value, which no member of a method may be patched to —
/// where what this asserts is the refusal and not whose sentence it is.
fn assert_refused(answered: &Answer, case: &str, sentence: Option<&str>) {
    assert_eq!(
        answered.status, 400,
        "case {case:?}: expected the call to be refused 400, got {} with {}",
        answered.status, answered.body
    );
    assert_eq!(
        answered.error.as_deref(),
        Some("BadRequestException"),
        "case {case:?}: expected a BadRequestException, got {:?} with {}",
        answered.error,
        answered.body
    );
    if let Some(sentence) = sentence {
        assert_eq!(
            answered.body.get("message").and_then(Value::as_str),
            Some(sentence),
            "case {case:?}: expected the member's own sentence, got {}",
            answered.body
        );
    }
}

#[tokio::test]
async fn a_method_takes_the_authorization_types_the_member_publishes() {
    // `(case, the value as written, the spelling it is stored under)`.
    let rows: &[(&str, &str, &str)] = &[
        ("open access", "NONE", "NONE"),
        ("IAM permissions", "AWS_IAM", "AWS_IAM"),
        ("a custom authorizer", "CUSTOM", "CUSTOM"),
        (
            "a Cognito user pool",
            "COGNITO_USER_POOLS",
            "COGNITO_USER_POOLS",
        ),
        ("a JWT authorizer", "JWT", "JWT"),
        ("the lower-case spelling of open access", "none", "NONE"),
        ("the lower-case spelling of IAM", "aws_iam", "AWS_IAM"),
        ("a mixed-case spelling", "Cognito_User_Pools", "COGNITO_USER_POOLS"),
    ];

    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "authorization-type-catalog").await;
    for (at, (case, written, canonical)) in rows.iter().enumerate() {
        // A verb names at most one method per resource, so every row puts its method on a
        // resource of its own.
        let resource = resource_under(&gateway, &api, &root, &format!("row-{at}")).await;
        // `CUSTOM`, `COGNITO_USER_POOLS` and `JWT` each name an authorizer the method is
        // guarded by, and a method of those types naming none is refused for THAT (the
        // invalid-authorizer rule, which has its own suite): what this row asserts of them is
        // that the TYPE is not what the refusal is about, so each is created with an
        // authorizer absent and only the catalog membership is read off the answer.
        let answered = put_method(&gateway, &api, &resource, written).await;
        if *canonical == "NONE" || *canonical == "AWS_IAM" {
            assert_eq!(
                answered.status, 201,
                "case {case:?}: expected the method to be created, got {} with {}",
                answered.status, answered.body
            );
            assert_eq!(
                answered
                    .body
                    .get("authorizationType")
                    .and_then(Value::as_str),
                Some(*canonical),
                "case {case:?}: expected the type stored as {canonical:?}, got {}",
                answered.body
            );
            // ...and read back through `GetMethod`, which is where a later caller sees it.
            assert_eq!(
                stored_authorization_type(&gateway, &api, &resource)
                    .await
                    .as_deref(),
                Some(*canonical),
                "case {case:?}: expected {canonical:?} read back"
            );
        } else {
            // A type that needs an authorizer and names none is refused for the AUTHORIZER,
            // never for the type: the message is the invalid-authorizer one, so a refusal
            // quoting the type would mean the catalog rejected an admitted value.
            let message = answered
                .body
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or_default();
            assert!(
                message.contains("Invalid authorizer ID specified"),
                "case {case:?}: expected the refusal to be about the authorizer the type \
                 needs, got {} with {}",
                answered.status,
                answered.body
            );
        }
    }
}

#[tokio::test]
async fn a_type_outside_the_catalog_is_refused_and_nothing_is_stored() {
    // The values outside the catalog: a word of no catalog, a near miss of an admitted value,
    // nothing at all, and a value of this service's OTHER type catalog. The sentence each
    // refusal must carry is the member's own, except for the EMPTY value, which a patch of any
    // member of a method refuses as an empty value before the catalog is read.
    let rows: &[(&str, &str, Option<&str>)] = &[
        ("a word of no catalog", "FOO", Some(INVALID_AUTHORIZATION_TYPE)),
        (
            "a near miss of an admitted value",
            "AWS_IAMM",
            Some(INVALID_AUTHORIZATION_TYPE),
        ),
        (
            "an admitted value with a space in it",
            "AWS IAM",
            Some(INVALID_AUTHORIZATION_TYPE),
        ),
        ("the empty string", "", None),
        (
            "an AuthorizerType, which is not an authorization",
            "TOKEN",
            Some(INVALID_AUTHORIZATION_TYPE),
        ),
    ];

    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "authorization-type-outside").await;
    for (at, (case, written, sentence)) in rows.iter().enumerate() {
        let resource = resource_under(&gateway, &api, &root, &format!("row-{at}")).await;

        // The CREATE: refused, and the method is not there to read. An empty value reaches the
        // catalog here — `authorizationType` is a required member of the create, carried as
        // written — so the sentence is the member's own for every row.
        let answered = put_method(&gateway, &api, &resource, written).await;
        assert_refused(&answered, case, Some(INVALID_AUTHORIZATION_TYPE));
        assert_eq!(
            stored_authorization_type(&gateway, &api, &resource).await,
            None,
            "case {case:?}: expected no method stored for a refused create"
        );

        // The PATCH: a method that IS valid keeps the type it carries when a patch names one
        // outside the catalog.
        let created = put_method(&gateway, &api, &resource, "NONE").await;
        assert_eq!(
            created.status, 201,
            "setup {case:?}: expected the open method to be created, got {}",
            created.body
        );
        let patched = update_method(&gateway, &api, &resource, written).await;
        assert_refused(&patched, case, *sentence);
        assert_eq!(
            stored_authorization_type(&gateway, &api, &resource)
                .await
                .as_deref(),
            Some("NONE"),
            "case {case:?}: expected the stored type to be untouched by a refused patch"
        );
    }
}
