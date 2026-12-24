// SPDX-License-Identifier: CC0-1.0

//! What the operations ADDRESSED BY an `AppInstanceBotArn` answer when this service holds no
//! bot under it, end to end over HTTP.
//!
//! The RULE pinned here: a request whose addressed resource is a bot of an `AppInstance` —
//! an ARN spelled in that instance's `…/bot/…` space — which this service holds no bot under
//! is a request the caller is not allowed to make, answered with the modelled
//! `ForbiddenException` (HTTP 403, `Code` `Forbidden`) carrying the service's one fixed
//! forbidden sentence, which names nothing of the request and nothing of the store. Every
//! operation addressed by such an ARN answers that way and none of them reports whether a bot
//! is there, so the answer is the same whether no bot was ever minted under the ARN, one was
//! minted and deleted, or the `AppInstance` it hangs off is gone.
//!
//! The second RULE pinned here draws its edge: an ARN handed to one of those operations that
//! names no bot at all — the `AppInstance`'s own ARN, one of its `AppInstanceUser`s, a
//! resource of another service — withholds nothing about any bot, so it is still REPORTED
//! absent through the most specific absence shape each operation's own model declares (the
//! read's `NotFoundException`, HTTP 404; the two writes' `BadRequestException`, HTTP 400),
//! carrying the one `NotFound` code and the one sentence naming the addressed
//! `AppInstanceBot`.
//!
//! The controls, which the rule leaves untouched: the same caller still describes the parent
//! `AppInstance`, still lists its bots — a listing that gains no row for an ARN just refused
//! and keeps every row it had — and still reads and writes a bot this service does hold.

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

/// The response header a REST+JSON client resolves a failure's error SHAPE from.
const ERROR_SHAPE_HEADER: &str = "x-amzn-errortype";

/// The three operations addressed BY an `AppInstanceBotArn`, with the verb each answers on
/// and the status and shape its OWN model declares for an absence it reports.
///
/// Source: `smithy_query(query="digest")` lists the three under
/// `/app-instance-bots/{AppInstanceBotArn}`, and
/// `smithy_query(query="operation",operation="DescribeAppInstanceBot,UpdateAppInstanceBot,DeleteAppInstanceBot")`
/// their errors: all three declare `ForbiddenException` (403) and `BadRequestException`
/// (400), and the read alone also declares `NotFoundException` (404).
const BOT_ADDRESSED_OPERATIONS: [(&str, &str, u16, &str); 3] = [
    ("DescribeAppInstanceBot", "GET", 404, "NotFoundException"),
    ("UpdateAppInstanceBot", "PUT", 400, "BadRequestException"),
    ("DeleteAppInstanceBot", "DELETE", 400, "BadRequestException"),
];

/// A well-formed Amazon Lex V2 bot-alias ARN, as a bot's `Configuration` requires.
///
/// Source: `smithy_query(query="shape",shape="LexConfiguration")` — `LexBotAliasArn` is
/// `@required`, len 15..2048 and
/// `^arn:aws:lex:[a-z]{2}-[a-z]+-\d{1}:\d{12}:bot-alias/[A-Z0-9]{10}/[A-Z0-9]{10}$`.
fn lex_configuration(bot_id: &str) -> Value {
    json!({
        "Lex": {
            "LexBotAliasArn":
                format!("arn:aws:lex:us-west-2:123456789012:bot-alias/{bot_id}/ALIASAAAAA"),
            "LocaleId": "en_US",
            "RespondsTo": "STANDARD_MESSAGES",
        }
    })
}

/// `POST /app-instance-bots`, returning the ARN the create minted.
async fn create_bot(
    emulator: &Emulator,
    app_instance_arn: &str,
    token: &str,
    bot_id: &str,
) -> String {
    let (status, body) = emulator
        .call(
            "POST",
            "/app-instance-bots",
            Some(json!({
                "AppInstanceArn": app_instance_arn,
                "ClientRequestToken": token,
                "Name": token,
                "Configuration": lex_configuration(bot_id),
            })),
        )
        .await;
    assert_eq!(
        status, 201,
        "case {token:?}: expected CreateAppInstanceBot to answer 201, got {status} {body:?}"
    );
    body["AppInstanceBotArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {token:?}: CreateAppInstanceBot returned no ARN: {body:?}"))
        .to_string()
}

/// `DELETE /app-instance-bots/{AppInstanceBotArn}`, failing the test if it was refused.
async fn delete_bot(emulator: &Emulator, app_instance_bot_arn: &str) {
    let (status, body) = emulator
        .call(
            "DELETE",
            &format!("/app-instance-bots/{}", uri_encode(app_instance_bot_arn)),
            None,
        )
        .await;
    assert_eq!(
        status, 204,
        "expected DeleteAppInstanceBot to answer 204, got {status} {body:?}"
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

/// Every `AppInstanceBotArn` `ListAppInstanceBots` reports for `app_instance_arn`.
async fn listed_bots(emulator: &Emulator, app_instance_arn: &str) -> BTreeSet<String> {
    let (status, body) = emulator
        .call(
            "GET",
            &format!(
                "/app-instance-bots?app-instance-arn={}",
                uri_encode(app_instance_arn)
            ),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "expected ListAppInstanceBots to answer 200, got {status} {body:?}"
    );
    body["AppInstanceBots"]
        .as_array()
        .unwrap_or_else(|| panic!("expected a bot list, got {body:?}"))
        .iter()
        .filter_map(|bot| bot["AppInstanceBotArn"].as_str().map(str::to_string))
        .collect()
}

/// One call addressed by `arn`, with the response's error shape kept.
async fn addressed_call(
    emulator: &Emulator,
    operation: &str,
    method: &str,
    arn: &str,
) -> (u16, Option<String>, Value) {
    // `UpdateAppInstanceBot` is the one of the three with a body, and its `Name`/`Metadata`
    // pair is `@required`.
    let body = (operation == "UpdateAppInstanceBot")
        .then(|| json!({ "Name": "written", "Metadata": "written" }));
    let (status, headers, answered) = emulator
        .call_with_headers(
            method,
            &format!("/app-instance-bots/{}", uri_encode(arn)),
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

/// RULE: every operation addressed by an `AppInstanceBotArn` in an `AppInstance`'s bot space
/// that this service holds no bot under answers the modelled `ForbiddenException` (403,
/// `Code` `Forbidden`) carrying the one fixed forbidden sentence — the same answer, byte for
/// byte, whatever the ARN and whichever way it came to resolve to no bot, and naming neither
/// the ARN nor the reason — while the parent `AppInstance` stays readable, its listing keeps
/// exactly the bots it held, and a bot this service does hold is still served.
#[tokio::test]
async fn a_bot_arn_this_service_holds_no_bot_under_is_refused_and_discloses_nothing() {
    let emulator = Emulator::new();
    let instance = emulator.app_instance("undisclosed", "tok-undisclosed").await;
    let held = create_bot(&emulator, &instance, "tok-undisclosed-held", "BOTIDHELDA").await;
    let (status, held_before) = emulator
        .call(
            "GET",
            &format!("/app-instance-bots/{}", uri_encode(&held)),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "expected the held bot to describe, got {status} {held_before:?}"
    );
    let listed_before = listed_bots(&emulator, &instance).await;

    // A bot minted and deleted under the live parent, and one the delete of its parent
    // cascaded away: both ARNs were once served, so the rows test the answer and not the
    // shape of an id nothing ever carried.
    let deleted = create_bot(&emulator, &instance, "tok-undisclosed-gone", "BOTIDGONEA").await;
    delete_bot(&emulator, &deleted).await;
    let doomed = emulator
        .app_instance("undisclosed-doomed", "tok-undisclosed-doomed")
        .await;
    let cascaded = create_bot(&emulator, &doomed, "tok-undisclosed-casc", "BOTIDCASCA").await;
    delete_app_instance(&emulator, &doomed).await;

    // Rows span what the rule generalises over: WHY the ARN resolves to no bot (never
    // minted, minted and deleted, cascaded away with its parent, under an `AppInstance` that
    // never existed, in another account or region) and the FORM the ARN takes inside the bot
    // space (a uuid id, a decimal id, a non-ASCII id, a long id, no id at all, a path running
    // deeper than a bot, and an ARN one character off a live bot's). Every ARN satisfies the
    // modelled input (`smithy_query(query="shape",shape="ChimeArn")`: len 5..1600, pattern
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
            "a uuid-shaped bot id the live parent never minted",
            format!("{instance}/bot/7c4a1f20-9d3b-4e55-8a01-5c2d9b7e4f30"),
        ),
        ("a decimal bot id", format!("{instance}/bot/42")),
        (
            "a bot id carrying non-ASCII characters",
            format!("{instance}/bot/ロボット"),
        ),
        ("a long bot id", format!("{instance}/bot/{long_id}")),
        ("the bot segment with no id at all", format!("{instance}/bot")),
        (
            "a path running deeper than a bot",
            format!("{instance}/bot/team/alpha/assistant"),
        ),
        ("a bot the live parent deleted", deleted.clone()),
        ("a bot cascaded away with its parent", cascaded.clone()),
        (
            "a bot of an AppInstance that never existed",
            format!("{instance}-absent/bot/orphan"),
        ),
        (
            "the held bot's ARN in another account",
            in_another_account(&held),
        ),
        (
            "the held bot's ARN in another region",
            in_another_region(&held),
        ),
        (
            "an ARN one character off the held bot's",
            one_character_off.clone(),
        ),
    ];

    // Collected with nothing written out: one answer for every row means the refusal
    // discloses neither the ARN nor the reason behind it.
    let mut answers: BTreeSet<String> = BTreeSet::new();
    for (operation, method, _, _) in BOT_ADDRESSED_OPERATIONS {
        for (label, arn) in &rows {
            let case = format!("{operation} on {label}");
            let (status, shape, body) = addressed_call(&emulator, operation, method, arn).await;
            assert_eq!(
                (
                    status,
                    shape.as_deref(),
                    body["__type"].as_str(),
                    body["Code"].as_str(),
                    body["Message"].as_str()
                ),
                (
                    403,
                    Some(FORBIDDEN_SHAPE),
                    Some(FORBIDDEN_SHAPE),
                    Some(FORBIDDEN_CODE),
                    Some(FORBIDDEN_MESSAGE)
                ),
                "case {case:?}: expected the one permanent refusal for {arn:?}, got {status} \
                 {shape:?} {body:?}"
            );
            let rendered = without_request_id(&body).to_string();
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
        "expected one refusal for every unresolvable bot ARN over every operation addressed \
         by one, got {answers:?}"
    );

    // The controls: nothing above was a refusal of the CALLER, and nothing above wrote. The
    // parent still describes, its listing holds exactly the bots it held, and the bot this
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
        listed_bots(&emulator, &instance).await,
        listed_before,
        "expected the listing to hold exactly the bots it held before the refusals"
    );
    let (status, held_after) = emulator
        .call(
            "GET",
            &format!("/app-instance-bots/{}", uri_encode(&held)),
            None,
        )
        .await;
    assert_eq!(
        (status, &held_after),
        (200, &held_before),
        "expected the held bot to be untouched by the refusals, got {held_after:?}"
    );
    let (status, written) = emulator
        .call(
            "PUT",
            &format!("/app-instance-bots/{}", uri_encode(&held)),
            Some(json!({ "Name": "renamed", "Metadata": "" })),
        )
        .await;
    assert_eq!(
        (status, written["AppInstanceBotArn"].as_str()),
        (200, Some(held.as_str())),
        "expected the held bot to still take an update, got {status} {written:?}"
    );
}

/// RULE: an ARN handed to one of those operations that names no bot at all withholds nothing
/// about any bot, so it is REPORTED absent through the most specific absence shape the
/// serving operation's own model declares — the read's `NotFoundException` (404) and the two
/// writes' `BadRequestException` (400) — each carrying the one `NotFound` code and the one
/// sentence naming the addressed `AppInstanceBot`.
#[tokio::test]
async fn an_arn_naming_no_bot_at_all_is_reported_absent_by_each_bot_operation() {
    let emulator = Emulator::new();
    let instance = emulator.app_instance("names-no-bot", "tok-names-no-bot").await;
    let (status, created) = emulator
        .call(
            "POST",
            "/app-instance-users",
            Some(json!({
                "AppInstanceArn": instance,
                "AppInstanceUserId": "names-no-bot-user",
                "Name": "names-no-bot-user",
                "ClientRequestToken": "tok-names-no-bot-user",
            })),
        )
        .await;
    assert_eq!(
        status, 201,
        "expected CreateAppInstanceUser to answer 201, got {status} {created:?}"
    );
    let user = created["AppInstanceUserArn"]
        .as_str()
        .expect("CreateAppInstanceUser returned an ARN")
        .to_string();

    // Rows span the ways an ARN reaches these operations naming no bot: the app instance
    // itself, a live identity of the other kind, the user space with no id, a sibling
    // service's child of the same instance, and a resource of another AWS service entirely.
    let rows: Vec<(&str, String)> = vec![
        ("the parent AppInstance's own ARN", instance.clone()),
        ("a live AppInstanceUser's ARN", user.clone()),
        (
            "the user segment with no id at all",
            format!("{instance}/user"),
        ),
        (
            "a sibling service's child of the same AppInstance",
            format!("{instance}/channel/general"),
        ),
        (
            "an ARN of another AWS service entirely",
            "arn:aws:s3:us-west-2:123456789012:bucket-that-is-not-a-bot".to_string(),
        ),
    ];

    for (operation, method, status_expected, shape_expected) in BOT_ADDRESSED_OPERATIONS {
        for (label, arn) in &rows {
            let case = format!("{operation} on {label}");
            let sentence = format!("AppInstanceBot {arn} does not exist");
            let (status, shape, body) = addressed_call(&emulator, operation, method, arn).await;
            assert_eq!(
                (
                    status,
                    shape.as_deref(),
                    body["__type"].as_str(),
                    body["Code"].as_str(),
                    body["Message"].as_str()
                ),
                (
                    status_expected,
                    Some(shape_expected),
                    Some(shape_expected),
                    Some(NOT_FOUND_CODE),
                    Some(sentence.as_str())
                ),
                "case {case:?}: expected the absence through {shape_expected} \
                 ({status_expected}), got {status} {shape:?} {body:?}"
            );
        }
    }

    // The control: the user those rows addressed as a bot is still a user, so reporting the
    // bot absent wrote nothing to it.
    let (status, described) = emulator
        .call(
            "GET",
            &format!("/app-instance-users/{}", uri_encode(&user)),
            None,
        )
        .await;
    assert_eq!(
        (
            status,
            described["AppInstanceUser"]["AppInstanceUserArn"].as_str()
        ),
        (200, Some(user.as_str())),
        "expected the addressed AppInstanceUser to stay readable, got {status} {described:?}"
    );
}
