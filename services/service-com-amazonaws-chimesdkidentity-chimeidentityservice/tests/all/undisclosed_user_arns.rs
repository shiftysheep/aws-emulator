// SPDX-License-Identifier: CC0-1.0

//! What the operations ADDRESSED BY an `AppInstanceUserArn` answer when this service holds no
//! user under it, end to end over HTTP.
//!
//! The RULE pinned here: a request whose addressed resource is an `AppInstanceUser` of an
//! `AppInstance` — an ARN spelled in that instance's `…/user/…` space — which this service
//! holds no live user under is a request the caller is not allowed to make, answered with the
//! modelled `ForbiddenException` (HTTP 403, `Code` `Forbidden`) carrying the service's one
//! fixed forbidden sentence, which names nothing of the request and nothing of the store.
//! Every operation addressed by such an ARN answers that way and none of them reports whether
//! a user is there, so the answer is the same whether no user was ever created under the ARN,
//! one was created and deleted, one expired, or the `AppInstance` it hangs off is gone.
//!
//! The second RULE pinned here draws its edge: an ARN handed to one of those operations that
//! names no `AppInstanceUser` at all — the `AppInstance`'s own ARN, one of its
//! `AppInstanceBot`s, a resource of another service — withholds nothing about any user, so it
//! is still REPORTED absent through the absence shape each operation's own model declares
//! (`BadRequestException`, HTTP 400), carrying the one `NotFound` code and the one sentence
//! naming the addressed `AppInstanceUser`.
//!
//! The controls, which the rule leaves untouched: the same caller still describes the parent
//! `AppInstance`, still lists its users — a listing that gains no row for an ARN just refused
//! and keeps every row it had — and still reads and writes a user this service does hold.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::app_instance_lifecycle::{uri_encode, Emulator};

/// The one sentence this service refuses a request this caller may not make with, the `Code`
/// that refusal carries, and the shape name the wire gives it.
const FORBIDDEN_MESSAGE: &str = "You are not allowed to make this request.";
const FORBIDDEN_CODE: &str = "Forbidden";
const FORBIDDEN_SHAPE: &str = "ForbiddenException";

/// The `Code` a report of an absent resource carries, whichever shape reports it.
const NOT_FOUND_CODE: &str = "NotFound";

/// The absence shape every operation addressed by an `AppInstanceUserArn` declares — none of
/// them declares the model's 404 shape
/// (`smithy_query(query="digest")` lists `NotFoundException` under `DescribeAppInstanceBot`
/// alone).
const ABSENCE_SHAPE: &str = "BadRequestException";

/// The response header a REST+JSON client resolves a failure's error SHAPE from.
const ERROR_SHAPE_HEADER: &str = "x-amzn-errortype";

/// Every operation ADDRESSED BY an `AppInstanceUserArn`: its name, the verb it answers on, the
/// path suffix under `/app-instance-users/{AppInstanceUserArn}` and the body it requires.
///
/// Source: `smithy_query(query="digest")` — `DescribeAppInstanceUser`,
/// `UpdateAppInstanceUser` and `DeleteAppInstanceUser` are bound to
/// `/app-instance-users/{AppInstanceUserArn}`, `PutAppInstanceUserExpirationSettings` to its
/// `/expiration-settings` sub-resource, and `RegisterAppInstanceUserEndpoint` /
/// `ListAppInstanceUserEndpoints` to its `/endpoints` collection. All of them declare
/// `ForbiddenException` (403) and `BadRequestException` (400).
fn user_addressed_operations() -> Vec<(&'static str, &'static str, &'static str, Option<Value>)> {
    vec![
        ("DescribeAppInstanceUser", "GET", "", None),
        (
            "UpdateAppInstanceUser",
            "PUT",
            "",
            Some(json!({ "Name": "written", "Metadata": "written" })),
        ),
        ("DeleteAppInstanceUser", "DELETE", "", None),
        (
            "PutAppInstanceUserExpirationSettings",
            "PUT",
            "/expiration-settings",
            Some(json!({
                "ExpirationSettings": {
                    "ExpirationDays": 1,
                    "ExpirationCriterion": "CREATED_TIMESTAMP",
                }
            })),
        ),
        (
            "RegisterAppInstanceUserEndpoint",
            "POST",
            "/endpoints",
            Some(json!({
                "ClientRequestToken": "tok-undisclosed-user-endpoint",
                "Type": "APNS",
                "ResourceArn":
                    "arn:aws:mobiletargeting:us-east-1:123456789012:apps/\
                     0123456789abcdef0123456789abcdef",
                "EndpointAttributes": { "DeviceToken": "device-token-undisclosed" },
            })),
        ),
        ("ListAppInstanceUserEndpoints", "GET", "/endpoints", None),
    ]
}

/// One call addressed by `arn`, with the response's error shape kept.
async fn addressed_call(
    emulator: &Emulator,
    method: &str,
    arn: &str,
    suffix: &str,
    body: Option<Value>,
) -> (u16, Option<String>, Value) {
    let (status, headers, answered) = emulator
        .call_with_headers(
            method,
            &format!("/app-instance-users/{}{suffix}", uri_encode(arn)),
            body,
        )
        .await;
    let shape = headers.get(ERROR_SHAPE_HEADER).map(|value| {
        value
            .to_str()
            .expect("the error-shape header is a shape name")
            .to_string()
    });
    (status, shape, answered)
}

/// Every `AppInstanceUserArn` `ListAppInstanceUsers` reports for `app_instance_arn`.
async fn listed_users(emulator: &Emulator, app_instance_arn: &str) -> BTreeSet<String> {
    let (status, body) = emulator
        .call(
            "GET",
            &format!(
                "/app-instance-users?app-instance-arn={}",
                uri_encode(app_instance_arn)
            ),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "expected ListAppInstanceUsers to answer 200, got {status} {body:?}"
    );
    body["AppInstanceUsers"]
        .as_array()
        .unwrap_or_else(|| panic!("expected a user list, got {body:?}"))
        .iter()
        .filter_map(|user| user["AppInstanceUserArn"].as_str().map(str::to_string))
        .collect()
}

/// `DELETE /app-instance-users/{AppInstanceUserArn}`, failing the test if it was refused.
async fn delete_user(emulator: &Emulator, app_instance_user_arn: &str) {
    let (status, body) = emulator
        .call(
            "DELETE",
            &format!("/app-instance-users/{}", uri_encode(app_instance_user_arn)),
            None,
        )
        .await;
    assert_eq!(
        status, 204,
        "expected DeleteAppInstanceUser to answer 204, got {status} {body:?}"
    );
}

/// `DELETE /app-instances/{AppInstanceArn}`, failing the test if it was refused.
async fn delete_app_instance(emulator: &Emulator, app_instance_arn: &str) {
    let (status, body) = emulator
        .call(
            "DELETE",
            &format!("/app-instances/{}", uri_encode(app_instance_arn)),
            None,
        )
        .await;
    assert_eq!(
        status, 204,
        "expected DeleteAppInstance to answer 204, got {status} {body:?}"
    );
}

/// `arn` with its REGION segment (the 4th) replaced, so a row can name the same resource in
/// another region without hardcoding the region the emulator was built in.
fn in_another_region(arn: &str) -> String {
    let mut segments: Vec<&str> = arn.splitn(6, ':').collect();
    assert_eq!(segments.len(), 6, "expected a six-segment ARN, got {arn:?}");
    segments[3] = if segments[3] == "eu-west-1" {
        "us-east-2"
    } else {
        "eu-west-1"
    };
    segments.join(":")
}

/// `arn` with its ACCOUNT segment (the 5th) replaced, so a row can name the same resource in
/// another account without hardcoding the emulator's account id.
fn in_another_account(arn: &str) -> String {
    let mut segments: Vec<&str> = arn.splitn(6, ':').collect();
    assert_eq!(segments.len(), 6, "expected a six-segment ARN, got {arn:?}");
    segments[4] = if segments[4] == "210987654321" {
        "123456789012"
    } else {
        "210987654321"
    };
    segments.join(":")
}

/// A refusal body as two answers are COMPARED with each other: without the `RequestId` this
/// service's error envelope mints per RESPONSE.
fn without_request_id(body: &Value) -> Value {
    let mut compared = body.clone();
    if let Some(members) = compared.as_object_mut() {
        members.remove("RequestId");
    }
    compared
}

/// RULE: every operation addressed by an `AppInstanceUserArn` in an `AppInstance`'s user space
/// that this service holds no live user under answers the modelled `ForbiddenException` (403,
/// `Code` `Forbidden`) carrying the one fixed forbidden sentence — the same answer, byte for
/// byte, whatever the ARN and whichever way it came to resolve to no user, and naming neither
/// the ARN nor the reason — while the parent `AppInstance` stays readable, its listing keeps
/// exactly the users it held, and a user this service does hold is still served.
#[tokio::test]
async fn a_user_arn_this_service_holds_no_user_under_is_refused_and_discloses_nothing() {
    let emulator = Emulator::new();
    let instance = emulator
        .app_instance("undisclosed-user", "tok-undisclosed-user")
        .await;
    let held = emulator.user(&instance, "held", "tok-undisclosed-held").await;
    let (status, held_before) = emulator
        .call(
            "GET",
            &format!("/app-instance-users/{}", uri_encode(&held)),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "expected the held user to describe, got {status} {held_before:?}"
    );
    let listed_before = listed_users(&emulator, &instance).await;

    // A user created and deleted under the live parent, and one the delete of its parent
    // cascaded away: both ARNs were once served, so the rows test the answer and not the
    // shape of an id nothing ever carried.
    let deleted = emulator
        .user(&instance, "departing", "tok-undisclosed-gone")
        .await;
    delete_user(&emulator, &deleted).await;
    let doomed = emulator
        .app_instance("undisclosed-user-doomed", "tok-undisclosed-doomed")
        .await;
    let cascaded = emulator
        .user(&doomed, "cascaded", "tok-undisclosed-casc")
        .await;
    delete_app_instance(&emulator, &doomed).await;

    // Rows span what the rule generalises over: WHY the ARN resolves to no user (never
    // created, created and deleted, cascaded away with its parent, under an `AppInstance`
    // that never existed, in another account or region) and the FORM the ARN takes inside the
    // user space (a plain id, a decimal id, a non-ASCII id, a long id, no id at all, a path
    // running deeper than a user, and an ARN one character off a live user's). Every ARN
    // satisfies the modelled input (`smithy_query(query="shape",shape="ChimeArn")`: len
    // 5..1600, pattern
    // `^arn:[a-z0-9-\.]{1,63}:[a-z0-9-\.]{0,63}:[a-z0-9-\.]{0,63}:[a-z0-9-\.]{0,63}:[^/].{0,1023}$`),
    // so what is under test is the answer and not input validation.
    let long_id = "9".repeat(128);
    let one_character_off = {
        let mut flipped = held.clone();
        flipped.pop();
        format!("{flipped}z")
    };
    let rows: Vec<(&str, String)> = vec![
        (
            "a user id the live parent never created",
            format!("{instance}/user/never-created"),
        ),
        ("a decimal user id", format!("{instance}/user/42")),
        (
            "a user id carrying non-ASCII characters",
            format!("{instance}/user/ユーザー"),
        ),
        ("a long user id", format!("{instance}/user/{long_id}")),
        (
            "the user segment with no id at all",
            format!("{instance}/user"),
        ),
        (
            "a path running deeper than a user",
            format!("{instance}/user/team/alpha/member"),
        ),
        ("a user the live parent deleted", deleted.clone()),
        ("a user cascaded away with its parent", cascaded.clone()),
        (
            "a user of an AppInstance that never existed",
            format!("{instance}-absent/user/orphan"),
        ),
        (
            "the held user's ARN in another account",
            in_another_account(&held),
        ),
        (
            "the held user's ARN in another region",
            in_another_region(&held),
        ),
        (
            "an ARN one character off the held user's",
            one_character_off.clone(),
        ),
    ];

    // Collected with nothing written out: one answer for every row means the refusal
    // discloses neither the ARN nor the reason behind it.
    let mut answers: BTreeSet<String> = BTreeSet::new();
    for (operation, method, suffix, body) in user_addressed_operations() {
        for (label, arn) in &rows {
            let case = format!("{operation} on {label}");
            let (status, shape, answered) =
                addressed_call(&emulator, method, arn, suffix, body.clone()).await;
            assert_eq!(
                (
                    status,
                    shape.as_deref(),
                    answered["__type"].as_str(),
                    answered["Code"].as_str(),
                    answered["Message"].as_str()
                ),
                (
                    403,
                    Some(FORBIDDEN_SHAPE),
                    Some(FORBIDDEN_SHAPE),
                    Some(FORBIDDEN_CODE),
                    Some(FORBIDDEN_MESSAGE)
                ),
                "case {case:?}: expected the one permanent refusal for {arn:?}, got {status} \
                 {shape:?} {answered:?}"
            );
            let rendered = without_request_id(&answered).to_string();
            assert!(
                !rendered.contains(arn.as_str()) && !rendered.contains(NOT_FOUND_CODE),
                "case {case:?}: expected the refusal to name neither {arn:?} nor an absence, \
                 got {rendered}"
            );
            answers.insert(rendered);
        }
    }
    assert_eq!(
        answers.len(),
        1,
        "expected one refusal for every unresolvable user ARN over every operation addressed \
         by one, got {answers:?}"
    );

    // The controls: nothing above was a refusal of the CALLER, and nothing above wrote. The
    // parent still describes, its listing holds exactly the users it held, and the user this
    // service does hold still reads back byte for byte.
    let (status, described) = emulator
        .call(
            "GET",
            &format!("/app-instances/{}", uri_encode(&instance)),
            None,
        )
        .await;
    assert_eq!(
        (status, described["AppInstance"]["AppInstanceArn"].as_str()),
        (200, Some(instance.as_str())),
        "expected the parent AppInstance to stay readable, got {status} {described:?}"
    );
    assert_eq!(
        listed_users(&emulator, &instance).await,
        listed_before,
        "expected the listing to hold exactly the users it held before the refusals"
    );
    let (status, held_after) = emulator
        .call(
            "GET",
            &format!("/app-instance-users/{}", uri_encode(&held)),
            None,
        )
        .await;
    assert_eq!(
        (status, &held_after),
        (200, &held_before),
        "expected the held user to be untouched by the refusals, got {held_after:?}"
    );
    let (status, written) = emulator
        .call(
            "PUT",
            &format!("/app-instance-users/{}", uri_encode(&held)),
            Some(json!({ "Name": "renamed", "Metadata": "" })),
        )
        .await;
    assert_eq!(
        (status, written["AppInstanceUserArn"].as_str()),
        (200, Some(held.as_str())),
        "expected the held user to still take an update, got {status} {written:?}"
    );
}

/// RULE: an ARN handed to one of those operations that names no `AppInstanceUser` at all
/// withholds nothing about any user, so it is REPORTED absent through the absence shape the
/// serving operation's own model declares (`BadRequestException`, 400), carrying the one
/// `NotFound` code and the one sentence naming the addressed `AppInstanceUser`.
#[tokio::test]
async fn an_arn_naming_no_user_at_all_is_reported_absent_by_each_user_operation() {
    let emulator = Emulator::new();
    let instance = emulator
        .app_instance("names-no-user", "tok-names-no-user")
        .await;
    let (status, created) = emulator
        .call(
            "POST",
            "/app-instance-bots",
            Some(json!({
                "AppInstanceArn": instance,
                "ClientRequestToken": "tok-names-no-user-bot",
                "Name": "names-no-user-bot",
                "Configuration": {
                    "Lex": {
                        "LexBotAliasArn":
                            "arn:aws:lex:us-west-2:123456789012:bot-alias/BOTIDNOUSR/ALIASAAAAA",
                        "LocaleId": "en_US",
                        "RespondsTo": "STANDARD_MESSAGES",
                    }
                },
            })),
        )
        .await;
    assert_eq!(
        status, 201,
        "expected CreateAppInstanceBot to answer 201, got {status} {created:?}"
    );
    let bot = created["AppInstanceBotArn"]
        .as_str()
        .expect("CreateAppInstanceBot returned an ARN")
        .to_string();

    // Rows span the ways an ARN reaches these operations naming no user: the app instance
    // itself, a live identity of the other kind, the bot space with no id, a sibling
    // service's child of the same instance, and a resource of another AWS service entirely.
    let rows: Vec<(&str, String)> = vec![
        ("the parent AppInstance's own ARN", instance.clone()),
        ("a live AppInstanceBot's ARN", bot.clone()),
        ("the bot segment with no id at all", format!("{instance}/bot")),
        (
            "a sibling service's child of the same AppInstance",
            format!("{instance}/channel/general"),
        ),
        (
            "an ARN of another AWS service entirely",
            "arn:aws:s3:us-west-2:123456789012:bucket-that-is-not-a-user".to_string(),
        ),
    ];

    for (operation, method, suffix, body) in user_addressed_operations() {
        for (label, arn) in &rows {
            let case = format!("{operation} on {label}");
            let sentence = format!("AppInstanceUser {arn} does not exist");
            let (status, shape, answered) =
                addressed_call(&emulator, method, arn, suffix, body.clone()).await;
            assert_eq!(
                (
                    status,
                    shape.as_deref(),
                    answered["__type"].as_str(),
                    answered["Code"].as_str(),
                    answered["Message"].as_str()
                ),
                (
                    400,
                    Some(ABSENCE_SHAPE),
                    Some(ABSENCE_SHAPE),
                    Some(NOT_FOUND_CODE),
                    Some(sentence.as_str())
                ),
                "case {case:?}: expected the absence through {ABSENCE_SHAPE} (400), got \
                 {status} {shape:?} {answered:?}"
            );
        }
    }

    // The control: the bot those rows addressed as a user is still a bot, so reporting the
    // user absent wrote nothing to it.
    let (status, described) = emulator
        .call("GET", &format!("/app-instance-bots/{}", uri_encode(&bot)), None)
        .await;
    assert_eq!(
        (
            status,
            described["AppInstanceBot"]["AppInstanceBotArn"].as_str()
        ),
        (200, Some(bot.as_str())),
        "expected the addressed AppInstanceBot to stay readable, got {status} {described:?}"
    );
}
