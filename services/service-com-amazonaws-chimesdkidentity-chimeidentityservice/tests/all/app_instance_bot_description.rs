// SPDX-License-Identifier: CC0-1.0

//! `DescribeAppInstanceBot` and `UpdateAppInstanceBot`, end to end over HTTP — the bot's
//! read-and-write round trip, so what an update persists is asserted through the reader
//! that reports it.
//!
//! The RULE pinned here: `DescribeAppInstanceBot` REPORTS the bot persisted under the
//! `AppInstanceBotArn` it is asked about — that ARN, the `Name`, `Metadata` and
//! `Configuration` the bot was created with, and the instants it was created and last
//! written at — and changes nothing; an `AppInstanceBotArn` this service holds no live bot
//! under is answered as the crate's one rule for a call addressed by a bot's ARN decides. An
//! ARN spelled in an `AppInstance`'s bot space is one this read tells the caller nothing
//! about, so it earns the one modelled permanent refusal (403 `ForbiddenException`, `Code`
//! `Forbidden`, the fixed forbidden-request sentence, naming no ARN), whether no bot was ever
//! minted under it, one was minted and deleted, or its `AppInstance` is gone; an ARN naming
//! no bot at all is an ABSENCE, reported through the modelled `NotFoundException` (404,
//! `Code` `NotFound`, the one sentence naming the addressed `AppInstanceBot`) — this read
//! being the only operation of the service that declares a 404 shape.
//!
//! The tables span what the rule generalises over: which optional members a bot carries
//! and at which sizes (absent, empty, the model's length maxima, non-ASCII), the shape of
//! its `Configuration` (the deprecated `RespondsTo` against each `InvokedBy` combination,
//! several locales, with and without a welcome intent), and every way an ARN can fail to
//! resolve to a bot (never minted, under an absent parent, deleted, cascaded away, or
//! naming another resource kind entirely).
//!
//! The second RULE pinned here: `UpdateAppInstanceBot` REPLACES the stored `Name` and
//! `Metadata` of the bot its `AppInstanceBotArn` names with the required pair the request
//! carries, replaces the bot's `Configuration` only when the request carries one — leaving
//! the stored configuration in place when it does not — re-stamps the bot's last-updated
//! instant without moving its created instant, and writes to no other bot; an
//! `AppInstanceBotArn` that resolves to no bot persists nothing and is answered by that same
//! one rule — the permanent refusal for an ARN in a bot space, and otherwise the absence
//! class ITS model declares, which is the modelled 400 `BadRequestException` since it
//! declares no 404 shape — over the same table of cases the describe's answer spans.
//!
//! The third RULE pinned here: which CLASS the wire names — the shape a REST+JSON client
//! resolves the failure from, in `x-amzn-errortype` and in the body's `__type` — is the most
//! specific one the operation's OWN model declares for the answer it serves: for an absence
//! the read's `NotFoundException` (404) and the two writes' `BadRequestException` (400), each
//! carrying the one `NotFound` code and the one sentence naming the absent bot, and
//! `ForbiddenException` (403) from all three for a request they do not answer about.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::app_instance_lifecycle::{uri_encode, Emulator};

/// The one sentence this service refuses a request this caller may not make with, and the
/// `Code` that refusal carries.
const FORBIDDEN_MESSAGE: &str = "You are not allowed to make this request.";
const FORBIDDEN_CODE: &str = "Forbidden";

/// The `Code` a report of an absent `AppInstanceBot` carries, whichever shape reports it.
const NOT_FOUND_CODE: &str = "NotFound";

/// Why an `AppInstanceBotArn` resolves to no bot: the half of the answer the STORE decides,
/// beside the half the ARN itself decides ([`addresses_a_bot`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unresolved {
    /// Nothing this service holds carries the ARN, and no deletion of an `AppInstance`
    /// took it away.
    Absent,
    /// The ARN is at or under an `AppInstance` this service has deleted, so the request is
    /// one this caller may no longer make.
    UnderDeletedParent,
}

/// The sentence a report of an absent `AppInstanceBot` carries — the wording this service
/// reports an absent resource with, with the addressed ARN in it.
fn absent_bot_message(arn: &str) -> String {
    format!("AppInstanceBot {arn} does not exist")
}

/// Whether `arn` addresses the bot SPACE of an `AppInstance` — the path an `AppInstanceBot`
/// is spelled at, `app-instance/<id>/bot/…`, whatever the `bot` segment carries below it.
///
/// Source for the ARN form: `smithy_query(query="doc",shape="AppInstanceBot",member="AppInstanceBotArn")`
/// and the ARNs `CreateAppInstanceBot` mints under an `AppInstanceArn`.
fn addresses_a_bot(arn: &str) -> bool {
    arn.splitn(6, ':').nth(5).is_some_and(|resource| {
        let tokens: Vec<&str> = resource.split('/').collect();
        matches!(tokens.as_slice(), ["app-instance", id, "bot", ..] if !id.is_empty())
    })
}

/// Whether the answer for `arn` REPORTS the absence, rather than refusing the request
/// without saying whether a bot is there.
///
/// An ARN in a bot's space is one none of these operations answers about, so it earns the
/// permanent refusal whichever way it came to resolve to nothing; so does an ARN at or under
/// a deleted `AppInstance`, whether or not it names a bot. What is left — an ARN naming no
/// bot at all under a live parent — is the absence they do report.
fn reports_absence(class: Unresolved, arn: &str) -> bool {
    class == Unresolved::Absent && !addresses_a_bot(arn)
}

/// The status, error shape, `Code` and `Message` an operation answering an absence through
/// `answer` gives `arn`, given why that ARN resolves to no bot.
///
/// The permanent refusal where the answer discloses nothing ([`reports_absence`]); otherwise
/// the absence, through the shape that operation's own model declares for it.
fn expected_answer(
    answer: AbsenceAnswer,
    class: Unresolved,
    arn: &str,
) -> (u16, String, String, String) {
    if reports_absence(class, arn) {
        return (
            answer.status,
            answer.shape.to_string(),
            NOT_FOUND_CODE.to_string(),
            absent_bot_message(arn),
        );
    }
    forbidden_answer()
}

/// The one permanent refusal, as the four values every assertion here reads off the wire.
fn forbidden_answer() -> (u16, String, String, String) {
    (
        403,
        FORBIDDEN_SHAPE.to_string(),
        FORBIDDEN_CODE.to_string(),
        FORBIDDEN_MESSAGE.to_string(),
    )
}

/// A refusal body as two answers are COMPARED with each other: without the `RequestId` this
/// service's error ENVELOPE names the request in.
///
/// That member is in no model and is minted per RESPONSE, so two answers that are the same
/// answer name different requests. Every other byte is compared exactly as the renderer wrote
/// it, which is what the rows below assert.
fn without_request_id(body: &Value) -> Value {
    let mut compared = body.clone();
    if let Some(members) = compared.as_object_mut() {
        members.remove("RequestId");
    }
    compared
}

/// The status and error shape an operation addressed by an `AppInstanceBotArn` reports one
/// it resolves no bot under as ABSENT with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AbsenceAnswer {
    /// The HTTP status that answer carries.
    status: u16,
    /// The error shape's name, as the wire names it.
    shape: &'static str,
}

/// How `DescribeAppInstanceBot` reports an `AppInstanceBotArn` it does report as ABSENT:
/// through the modelled `NotFoundException` (404), the most specific absence shape its own
/// model declares.
///
/// It is the ONE operation of this model that declares a 404 shape
/// (`smithy_query(query="digest")` lists `"errors": ["NotFoundException"]` under
/// `DescribeAppInstanceBot` and under no other operation, and
/// `smithy_query(query="shape",shape="NotFoundException")` gives `"httpError": 404` with the
/// doc "One or more of the resources in the request does not exist in the system"), which is
/// the trigger an ARN naming no resource of this service meets.
const DESCRIBE_ANSWER: AbsenceAnswer = AbsenceAnswer {
    status: 404,
    shape: ABSENCE_SHAPE_404,
};

/// How the two WRITE operations addressed by an `AppInstanceBotArn` report one they do report
/// as absent: neither declares a 404 shape
/// (`smithy_query(query="operation",operation="UpdateAppInstanceBot,DeleteAppInstanceBot")`),
/// so the absence is the modelled `BadRequestException` carrying the `NotFound` error code.
const WRITE_ANSWER: AbsenceAnswer = AbsenceAnswer {
    status: 400,
    shape: ABSENCE_SHAPE_400,
};

/// A well-formed Amazon Lex V2 bot-alias ARN for `bot_id`/`alias_id`.
///
/// Source: `smithy_query(query="shape",shape="LexConfiguration")` — `LexBotAliasArn` is
/// `@required`, len 15..2048 and
/// `^arn:aws:lex:[a-z]{2}-[a-z]+-\d{1}:\d{12}:bot-alias/[A-Z0-9]{10}/[A-Z0-9]{10}$`.
fn lex_bot_alias_arn(bot_id: &str, alias_id: &str) -> String {
    format!("arn:aws:lex:us-west-2:123456789012:bot-alias/{bot_id}/{alias_id}")
}

/// A `Configuration` driven by the deprecated `RespondsTo` member.
///
/// Source: `smithy_query(query="shape",shape="RespondsTo")` — the enum's only value is
/// `STANDARD_MESSAGES`. `LocaleId` is `@required` and modelled as a free string the Lex V2
/// service resolves, so a locale is a value this table varies rather than a catalog.
fn responds_to_configuration(bot_id: &str, locale_id: &str) -> Value {
    json!({
        "Lex": {
            "LexBotAliasArn": lex_bot_alias_arn(bot_id, "ALIASAAAAA"),
            "LocaleId": locale_id,
            "RespondsTo": "STANDARD_MESSAGES",
        }
    })
}

/// A `Configuration` driven by `InvokedBy`, the member that replaces `RespondsTo`.
///
/// Source: `smithy_query(query="shape",shape="InvokedBy")` — both members are
/// `@required`; `StandardMessages` is one of `AUTO`/`ALL`/`MENTIONS`/`NONE` and
/// `TargetedMessages` one of `ALL`/`NONE`. `WelcomeIntent` is optional, len 1..100,
/// pattern `^([A-Za-z]_?)+$`.
fn invoked_by_configuration(
    bot_id: &str,
    locale_id: &str,
    standard: &str,
    targeted: &str,
    welcome_intent: Option<&str>,
) -> Value {
    let mut lex = json!({
        "LexBotAliasArn": lex_bot_alias_arn(bot_id, "ALIASBBBBB"),
        "LocaleId": locale_id,
        "InvokedBy": { "StandardMessages": standard, "TargetedMessages": targeted },
    });
    if let Some(intent) = welcome_intent {
        lex["WelcomeIntent"] = json!(intent);
    }
    json!({ "Lex": lex })
}

/// `POST /app-instance-bots`, with only the members the row carries, returning the ARN
/// the create minted.
async fn create_bot(
    emulator: &Emulator,
    app_instance_arn: &str,
    token: &str,
    name: Option<&str>,
    metadata: Option<&str>,
    configuration: &Value,
) -> String {
    let mut body = json!({
        "AppInstanceArn": app_instance_arn,
        "ClientRequestToken": token,
        "Configuration": configuration,
    });
    if let Some(name) = name {
        body["Name"] = json!(name);
    }
    if let Some(metadata) = metadata {
        body["Metadata"] = json!(metadata);
    }
    let (status, body) = emulator.call("POST", "/app-instance-bots", Some(body)).await;
    assert_eq!(
        status, 201,
        "case {token:?}: expected CreateAppInstanceBot to answer 201, got {status} {body:?}"
    );
    body["AppInstanceBotArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {token:?}: CreateAppInstanceBot returned no ARN: {body:?}"))
        .to_string()
}

/// `GET /app-instance-bots/{AppInstanceBotArn}`.
async fn describe_bot(emulator: &Emulator, app_instance_bot_arn: &str) -> (u16, Value) {
    emulator
        .call(
            "GET",
            &format!(
                "/app-instance-bots/{}",
                uri_encode(app_instance_bot_arn)
            ),
            None,
        )
        .await
}

/// `DELETE /app-instance-bots/{AppInstanceBotArn}`, failing the test if it was refused.
async fn delete_bot(emulator: &Emulator, app_instance_bot_arn: &str) {
    let (status, body) = emulator
        .call(
            "DELETE",
            &format!(
                "/app-instance-bots/{}",
                uri_encode(app_instance_bot_arn)
            ),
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

/// `arn` with its REGION segment (the 4th) replaced, so a row can name the same resource
/// in another region without hardcoding the region the emulator was built in.
fn in_another_region(arn: &str) -> String {
    let mut segments: Vec<&str> = arn.splitn(6, ':').collect();
    assert_eq!(segments.len(), 6, "expected a six-segment ARN, got {arn:?}");
    let other = if segments[3] == "eu-west-1" {
        "us-east-2"
    } else {
        "eu-west-1"
    };
    segments[3] = other;
    segments.join(":")
}

/// `arn` with its ACCOUNT segment (the 5th) replaced, so a row can name the same
/// resource in another account without hardcoding the emulator's account id.
fn in_another_account(arn: &str) -> String {
    let mut segments: Vec<&str> = arn.splitn(6, ':').collect();
    assert_eq!(segments.len(), 6, "expected a six-segment ARN, got {arn:?}");
    let other = if segments[4] == "210987654321" {
        "123456789012"
    } else {
        "210987654321"
    };
    segments[4] = other;
    segments.join(":")
}

/// The reported member, or `Value::Null` when the response omits it.
fn member(described: &Value, name: &str) -> Value {
    described["AppInstanceBot"]
        .get(name)
        .cloned()
        .unwrap_or(Value::Null)
}

/// RULE: a describe reports the bot PERSISTED under the ARN it names — that ARN and the
/// `Name`, `Metadata` and `Configuration` the create stored, member for member, with an
/// absent optional member still absent — plus the instants it was created and last
/// written at.
#[tokio::test]
async fn a_describe_reports_the_bot_that_was_created() {
    let emulator = Emulator::new();
    let instance = emulator.app_instance("described-bots", "tok-describe").await;

    // Rows differ in which optional members the bot carries and at which size (absent,
    // empty, the modelled maxima of `Name` len 0..256 and `Metadata` len 0..1024,
    // non-ASCII), and in the shape of the configuration: the deprecated `RespondsTo`
    // against each documented `InvokedBy` combination, a different locale each time, and
    // a welcome intent present or not.
    let max_name = "n".repeat(256);
    let max_metadata = "m".repeat(1024);
    let cases: Vec<(&str, Option<&str>, Option<&str>, Value)> = vec![
        (
            "no Name, no Metadata, RespondsTo",
            None,
            None,
            responds_to_configuration("BOTIDAAAAA", "en_US"),
        ),
        (
            "empty Name and Metadata",
            Some(""),
            Some(""),
            responds_to_configuration("BOTIDBBBBB", "de_DE"),
        ),
        (
            "Name at the modelled maximum",
            Some(max_name.as_str()),
            None,
            invoked_by_configuration("BOTIDCCCCC", "ja_JP", "ALL", "NONE", None),
        ),
        (
            "Metadata at the modelled maximum",
            Some("sized"),
            Some(max_metadata.as_str()),
            invoked_by_configuration("BOTIDDDDDD", "fr_FR", "AUTO", "ALL", Some("Welcome")),
        ),
        (
            "non-ASCII Name and Metadata",
            Some("ボット ⚙"),
            Some("メタデータ — ©"),
            invoked_by_configuration(
                "BOTIDEEEEE",
                "es_US",
                "MENTIONS",
                "NONE",
                Some("Greet_User"),
            ),
        ),
        (
            "a bot nothing triggers",
            Some("silent"),
            Some("triggers nothing"),
            invoked_by_configuration("BOTIDFFFFF", "it_IT", "NONE", "NONE", None),
        ),
    ];

    let mut minted: Vec<(&str, String)> = Vec::new();
    for (index, (label, name, metadata, configuration)) in cases.iter().enumerate() {
        let arn = create_bot(
            &emulator,
            &instance,
            &format!("tok-described-{index}"),
            *name,
            *metadata,
            configuration,
        )
        .await;

        let (status, body) = describe_bot(&emulator, &arn).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected DescribeAppInstanceBot to answer 200, got {status} {body:?}"
        );
        assert_eq!(
            member(&body, "AppInstanceBotArn").as_str(),
            Some(arn.as_str()),
            "case {label:?}: expected the described ARN {arn:?}, got {body:?}"
        );
        assert_eq!(
            member(&body, "Name"),
            name.map(|name| json!(name)).unwrap_or(Value::Null),
            "case {label:?}: expected the Name the create stored ({name:?}), got {body:?}"
        );
        assert_eq!(
            member(&body, "Metadata"),
            metadata.map(|value| json!(value)).unwrap_or(Value::Null),
            "case {label:?}: expected the Metadata the create stored ({metadata:?}), got {body:?}"
        );
        assert_eq!(
            &member(&body, "Configuration"),
            configuration,
            "case {label:?}: expected the Configuration the create stored, got {body:?}"
        );

        let created = member(&body, "CreatedTimestamp").as_f64().unwrap_or_else(|| {
            panic!("case {label:?}: expected a numeric CreatedTimestamp, got {body:?}")
        });
        let updated = member(&body, "LastUpdatedTimestamp")
            .as_f64()
            .unwrap_or_else(|| {
                panic!("case {label:?}: expected a numeric LastUpdatedTimestamp, got {body:?}")
            });
        assert!(
            created > 0.0,
            "case {label:?}: expected a CreatedTimestamp after the epoch, got {created}"
        );
        assert!(
            updated >= created,
            "case {label:?}: expected LastUpdatedTimestamp {updated} at or after CreatedTimestamp {created}"
        );

        minted.push((label, arn));
    }

    // Every ARN still describes ITS OWN bot once all of them exist: a describe resolves
    // the ARN it was given rather than the last bot written.
    for (index, (label, arn)) in minted.iter().enumerate() {
        let (_, _, expected_metadata, expected_configuration) = &cases[index];
        let (status, body) = describe_bot(&emulator, arn).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected the describe to still answer 200, got {status} {body:?}"
        );
        assert_eq!(
            member(&body, "AppInstanceBotArn").as_str(),
            Some(arn.as_str()),
            "case {label:?}: expected the describe to report {arn:?}, got {body:?}"
        );
        assert_eq!(
            member(&body, "Metadata"),
            expected_metadata
                .map(|value| json!(value))
                .unwrap_or(Value::Null),
            "case {label:?}: expected its own Metadata, got {body:?}"
        );
        assert_eq!(
            &member(&body, "Configuration"),
            expected_configuration,
            "case {label:?}: expected its own Configuration, got {body:?}"
        );
    }
}

/// RULE: a describe REPORTS, so repeating it answers exactly the same bot and leaves
/// every later caller — another describe, the listing — seeing what it saw before.
#[tokio::test]
async fn a_describe_changes_nothing_a_later_caller_sees() {
    let emulator = Emulator::new();
    let instance = emulator.app_instance("stable-bots", "tok-stable").await;

    // Rows differ in how many times the same bot is read before the state is checked.
    for (label, reads) in [("read once", 1_usize), ("read twice", 2), ("read ten times", 10)] {
        let arn = create_bot(
            &emulator,
            &instance,
            &format!("tok-stable-{reads}"),
            Some(label),
            Some("unchanged by reading"),
            &responds_to_configuration("BOTIDSTABL", "en_GB"),
        )
        .await;

        let (status, first) = describe_bot(&emulator, &arn).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected the first describe to answer 200, got {status} {first:?}"
        );
        for read in 1..reads {
            let (status, again) = describe_bot(&emulator, &arn).await;
            assert_eq!(
                status, 200,
                "case {label:?}: expected read {read} to answer 200, got {status} {again:?}"
            );
            assert_eq!(
                again, first,
                "case {label:?}: expected read {read} to answer exactly what the first did, got {again:?}"
            );
        }

        // The bot is still listed, and still described, after the reads.
        let (status, listed) = emulator
            .call(
                "GET",
                &format!(
                    "/app-instance-bots?app-instance-arn={}",
                    uri_encode(&instance)
                ),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected ListAppInstanceBots to answer 200, got {status} {listed:?}"
        );
        let holds = listed["AppInstanceBots"]
            .as_array()
            .unwrap_or_else(|| panic!("case {label:?}: expected a bot list, got {listed:?}"))
            .iter()
            .any(|bot| bot["AppInstanceBotArn"].as_str() == Some(arn.as_str()));
        assert!(
            holds,
            "case {label:?}: expected the read bot {arn:?} to still be listed, got {listed:?}"
        );
    }
}

/// RULE: an `AppInstanceBotArn` this service resolves no bot for reports no bot, and the
/// class it is answered with follows what that ARN addresses and why it resolves to nothing:
/// an ARN in an `AppInstance`'s bot space is one this read says nothing about, so it earns
/// the one modelled permanent refusal (403 `ForbiddenException`, `Code` `Forbidden`, the
/// fixed forbidden-request sentence, naming no ARN) — as does any ARN at or under a deleted
/// `AppInstance` — while an ARN naming no bot at all is an absence, reported through the 404
/// `NotFoundException` this read declares (`Code` `NotFound`, the one sentence naming the
/// addressed `AppInstanceBot`); so the rows below carry their cause and each earns the answer
/// its cause and its ARN decide.
#[tokio::test]
async fn an_unresolvable_bot_arn_is_answered_by_the_class_its_cause_earns() {
    let emulator = Emulator::new();
    let instance = emulator.app_instance("refused-bots", "tok-refused").await;
    let user = emulator.user(&instance, "refused-user", "tok-refused-user").await;
    let kept = create_bot(
        &emulator,
        &instance,
        "tok-refused-kept",
        Some("kept"),
        None,
        &responds_to_configuration("BOTIDKEPTA", "en_US"),
    )
    .await;

    // A bot created and then deleted, and a bot whose parent instance is deleted under
    // it: both ARNs were once real, so they test the answer and not just a malformed id.
    let deleted = create_bot(
        &emulator,
        &instance,
        "tok-refused-deleted",
        Some("deleted"),
        None,
        &responds_to_configuration("BOTIDDELET", "en_US"),
    )
    .await;
    delete_bot(&emulator, &deleted).await;

    let doomed_instance = emulator.app_instance("doomed", "tok-refused-doomed").await;
    let cascaded = create_bot(
        &emulator,
        &doomed_instance,
        "tok-refused-cascaded",
        Some("cascaded"),
        None,
        &responds_to_configuration("BOTIDCASCA", "en_US"),
    )
    .await;
    delete_app_instance(&emulator, &doomed_instance).await;

    // Rows span every way a well-formed ChimeArn can fail to resolve to a bot, and carry
    // the cause each one fails for — which is what decides the answer.
    for (label, arn, class) in [
        (
            "an ARN under a live parent that was never minted",
            format!("{instance}/bot/never-minted"),
            Unresolved::Absent,
        ),
        (
            "a bot ARN under an AppInstance that does not exist",
            format!("{instance}x/bot/absent-parent"),
            Unresolved::Absent,
        ),
        ("a bot that was deleted", deleted.clone(), Unresolved::Absent),
        (
            "a bot whose parent AppInstance was deleted",
            cascaded.clone(),
            Unresolved::UnderDeletedParent,
        ),
        (
            "the parent AppInstance's own ARN",
            instance.clone(),
            Unresolved::Absent,
        ),
        ("an AppInstanceUser ARN", user.clone(), Unresolved::Absent),
        (
            "the same bot ARN in another account",
            in_another_account(&kept),
            Unresolved::Absent,
        ),
    ] {
        let (expected_status, expected_shape, expected_code, expected_message) =
            expected_answer(DESCRIBE_ANSWER, class, &arn);
        let (status, body) = describe_bot(&emulator, &arn).await;
        assert_eq!(
            status, expected_status,
            "case {label:?}: expected {arn:?} to answer {expected_status}, got {status} {body:?}"
        );
        assert_eq!(
            body["__type"].as_str(),
            Some(expected_shape.as_str()),
            "case {label:?}: expected the {expected_shape} class, got {body:?}"
        );
        assert_eq!(
            body["Code"].as_str(),
            Some(expected_code.as_str()),
            "case {label:?}: expected the {expected_code} code, got {body:?}"
        );
        assert_eq!(
            body["Message"].as_str(),
            Some(expected_message.as_str()),
            "case {label:?}: expected the sentence {expected_message:?}, got {body:?}"
        );
        assert!(
            body.get("AppInstanceBot").is_none(),
            "case {label:?}: expected the failure to report no bot, got {body:?}"
        );
    }

    // None of the refusals disturbed the bot that does exist.
    let (status, body) = describe_bot(&emulator, &kept).await;
    assert_eq!(
        status, 200,
        "expected the surviving bot to still be described, got {status} {body:?}"
    );
    assert_eq!(
        member(&body, "Name").as_str(),
        Some("kept"),
        "expected the surviving bot to report the Name it was created with, got {body:?}"
    );
}

/// RULE: a `DescribeAppInstanceBot` addressed to an ARN this service resolves no bot for is
/// answered by ONE body per ANSWER class, byte for byte, with nothing else in it: the modelled
/// 403 `ForbiddenException`, `Code` `Forbidden`, the fixed forbidden-request sentence naming
/// no ARN, for an ARN in an `AppInstance`'s bot space or at or under a deleted `AppInstance`,
/// and the modelled 404 `NotFoundException`, `Code` `NotFound` and the one sentence naming the
/// addressed `AppInstanceBot` for an ARN naming no bot at all — so nothing of the bot beyond
/// the ARN the caller itself addressed ever reaches the answer.
#[tokio::test]
async fn every_unresolvable_bot_arn_earns_one_answer_per_cause_class() {
    let emulator = Emulator::new();
    let instance = emulator
        .app_instance("undisclosed-bots", "tok-undisclosed")
        .await;
    let user = emulator
        .user(&instance, "undisclosed-user", "tok-undisclosed-user")
        .await;
    let live = create_bot(
        &emulator,
        &instance,
        "tok-undisclosed-live",
        Some("live"),
        Some("still here"),
        &responds_to_configuration("BOTIDLIVEA", "en_US"),
    )
    .await;

    let deleted = create_bot(
        &emulator,
        &instance,
        "tok-undisclosed-deleted",
        Some("deleted"),
        None,
        &responds_to_configuration("BOTIDGONEA", "en_US"),
    )
    .await;
    delete_bot(&emulator, &deleted).await;

    let doomed_instance = emulator
        .app_instance("undisclosed-doomed", "tok-undisclosed-doomed")
        .await;
    let cascaded = create_bot(
        &emulator,
        &doomed_instance,
        "tok-undisclosed-cascaded",
        Some("cascaded"),
        None,
        &responds_to_configuration("BOTIDCASCB", "en_US"),
    )
    .await;
    delete_app_instance(&emulator, &doomed_instance).await;

    // Rows span the classes the rule generalises over: WHY the ARN resolves to no bot
    // (never minted, minted and deleted, cascaded away with its parent, belonging to
    // another account or region, or naming a live resource that is not a bot — a user,
    // the parent instance itself, or a resource of another service entirely), and the
    // SHAPE of the ARN (one segment longer than a bot ARN, one character off a live
    // bot's, a resource path of its own). Every `ChimeArn` here satisfies the modelled
    // pattern, so what is under test is the answer and not input validation.
    // Source for the ARN shape: `smithy_query(query="shape",shape="ChimeArn")` — len
    // 5..1600 and `^arn:[a-z0-9-\.]{1,63}:[a-z0-9-\.]{0,63}:[a-z0-9-\.]{0,63}:[a-z0-9-\.]{0,63}:[^/].{0,1023}$`.
    let one_character_off = {
        let mut flipped = live.clone();
        flipped.pop();
        format!("{flipped}z")
    };
    let rows: Vec<(&str, String, Unresolved)> = vec![
        (
            "a bot never minted under a live AppInstance",
            format!("{instance}/bot/never-minted"),
            Unresolved::Absent,
        ),
        (
            "a bot under an AppInstance that never existed",
            format!("{instance}-absent/bot/orphan"),
            Unresolved::Absent,
        ),
        ("a bot that was deleted", deleted.clone(), Unresolved::Absent),
        (
            "a bot whose parent AppInstance was deleted",
            cascaded.clone(),
            Unresolved::UnderDeletedParent,
        ),
        (
            "a live bot's ARN in another account",
            in_another_account(&live),
            Unresolved::Absent,
        ),
        (
            "a live bot's ARN in another region",
            in_another_region(&live),
            Unresolved::Absent,
        ),
        (
            "a live AppInstanceUser's ARN",
            user.clone(),
            Unresolved::Absent,
        ),
        (
            "the live parent AppInstance's own ARN",
            instance.clone(),
            Unresolved::Absent,
        ),
        (
            "an ARN one character off a live bot's",
            one_character_off.clone(),
            Unresolved::Absent,
        ),
        (
            "a bot ARN with a sub-resource path of its own",
            format!("{live}/channel/extra"),
            Unresolved::Absent,
        ),
        (
            "an ARN of another AWS service entirely",
            "arn:aws:s3:us-west-2:123456789012:bucket-that-is-not-a-bot".to_string(),
            Unresolved::Absent,
        ),
        (
            "the deleted parent AppInstance's own ARN",
            doomed_instance.clone(),
            Unresolved::UnderDeletedParent,
        ),
    ];

    // The answer is ONE body per answer class, so nothing of the bot leaks through it: every
    // row of a class carries the same body, with the ARN the caller itself addressed the only
    // part of it that varies.
    let mut canonical: Vec<(bool, &str, String)> = Vec::new();
    for (label, arn, class) in &rows {
        let reported = reports_absence(*class, arn);
        let (expected_status, expected_shape, expected_code, expected_message) =
            expected_answer(DESCRIBE_ANSWER, *class, arn);
        let (status, body) = describe_bot(&emulator, arn).await;
        assert_eq!(
            (
                status,
                body["__type"].as_str(),
                body["Code"].as_str(),
                body["Message"].as_str()
            ),
            (
                expected_status,
                Some(expected_shape.as_str()),
                Some(expected_code.as_str()),
                Some(expected_message.as_str())
            ),
            "case {label:?}: expected the {expected_shape} answer, got {status} {body:?}"
        );
        assert!(
            body.get("AppInstanceBot").is_none(),
            "case {label:?}: expected the answer to report no bot, got {body:?}"
        );
        // The absence names the ARN the caller addressed and nothing more; the permanent
        // refusal names no ARN at all, so it discloses neither the resource nor the cause.
        let rendered = without_request_id(&body).to_string();
        assert_eq!(
            rendered.contains(arn.as_str()),
            reported,
            "case {label:?}: expected the answer to name {arn:?} only where it reports an \
             absence, got {rendered}"
        );
        // Everything else is fixed too: with the addressed ARN written out, a row's body is
        // byte for byte the body of every other row of its class, whichever ARN it addressed.
        let shaped = rendered.replace(arn.as_str(), "<the addressed ARN>");
        let known = canonical
            .iter()
            .find(|(known_class, _, _)| *known_class == reported)
            .map(|(_, first_label, first_body)| (*first_label, first_body.clone()));
        match known {
            None => canonical.push((reported, label, shaped)),
            Some((first_label, first_body)) => assert_eq!(
                shaped, first_body,
                "case {label:?}: expected the same answer as case {first_label:?} \
                 ({first_body}), got {shaped}"
            ),
        }
    }
    assert_eq!(
        canonical.len(),
        2,
        "expected one answer for each of the two ways a bot ARN is answered — the refusal that \
         says nothing and the absence that names the ARN — got {canonical:?}"
    );

    // The answers above are not a blanket one: the bot that does exist is still reported,
    // with everything it was created with, after every row above.
    let (status, body) = describe_bot(&emulator, &live).await;
    assert_eq!(
        status, 200,
        "expected the live bot to still be described, got {status} {body:?}"
    );
    assert_eq!(
        member(&body, "AppInstanceBotArn").as_str(),
        Some(live.as_str()),
        "expected the live bot to report its own ARN, got {body:?}"
    );
    assert_eq!(
        member(&body, "Metadata").as_str(),
        Some("still here"),
        "expected the live bot to report the Metadata it was created with, got {body:?}"
    );
}

/// `PUT /app-instance-bots/{AppInstanceBotArn}` with the `Name`/`Metadata` pair the model
/// requires, and a `Configuration` only when the row carries one.
///
/// Source: `smithy_query(query="operation",operation="UpdateAppInstanceBot")` — `PUT
/// /app-instance-bots/{AppInstanceBotArn}`, `Name` (len 0..256) and `Metadata` (len
/// 0..1024) `@required`, `Configuration` optional, answering 200 with the bot's ARN.
async fn update_bot(
    emulator: &Emulator,
    app_instance_bot_arn: &str,
    name: &str,
    metadata: &str,
    configuration: Option<&Value>,
) -> (u16, Value) {
    let mut body = json!({ "Name": name, "Metadata": metadata });
    if let Some(configuration) = configuration {
        body["Configuration"] = configuration.clone();
    }
    emulator
        .call(
            "PUT",
            &format!("/app-instance-bots/{}", uri_encode(app_instance_bot_arn)),
            Some(body),
        )
        .await
}

/// The summary `ListAppInstanceBots` reports for `bot_arn` under `app_instance_arn`, or
/// `Value::Null` when the listing holds no row for it.
async fn listed_bot(emulator: &Emulator, app_instance_arn: &str, bot_arn: &str) -> Value {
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
        .find(|bot| bot["AppInstanceBotArn"].as_str() == Some(bot_arn))
        .cloned()
        .unwrap_or(Value::Null)
}

/// RULE: an update REPLACES the stored `Name`/`Metadata` pair of the bot its ARN names,
/// replaces the `Configuration` only when the request carries one and otherwise leaves the
/// stored configuration in place, re-stamps the last-updated instant without moving the
/// created instant, answers with that bot's ARN, and writes to no other bot.
#[tokio::test]
async fn an_update_replaces_the_stored_pair_and_only_the_configuration_it_is_given() {
    let emulator = Emulator::new();
    let instance = emulator.app_instance("updated-bots", "tok-update").await;

    let created_configuration = responds_to_configuration("BOTIDUPDAT", "en_US");
    let target = create_bot(
        &emulator,
        &instance,
        "tok-update-target",
        Some("created-name"),
        Some("created-metadata"),
        &created_configuration,
    )
    .await;
    // A second bot under the same parent: every row below has to leave it exactly as its
    // create left it, so an update writes to the ONE bot its ARN names.
    let bystander = create_bot(
        &emulator,
        &instance,
        "tok-update-bystander",
        Some("bystander"),
        Some("untouched"),
        &invoked_by_configuration("BOTIDBYSTA", "en_GB", "ALL", "ALL", Some("Hello")),
    )
    .await;
    let (status, bystander_before) = describe_bot(&emulator, &bystander).await;
    assert_eq!(
        status, 200,
        "expected the bystander bot to describe, got {status} {bystander_before:?}"
    );

    let (status, before) = describe_bot(&emulator, &target).await;
    assert_eq!(
        status, 200,
        "expected the fresh bot to describe, got {status} {before:?}"
    );
    let created = member(&before, "CreatedTimestamp")
        .as_f64()
        .unwrap_or_else(|| panic!("expected a numeric CreatedTimestamp, got {before:?}"));
    let mut previous_update = member(&before, "LastUpdatedTimestamp")
        .as_f64()
        .unwrap_or_else(|| panic!("expected a numeric LastUpdatedTimestamp, got {before:?}"));

    // Rows differ along what the rule generalises over: the value and size of the pair
    // being written (ordinary text, the empty values the model's `min 0` lengths allow,
    // each member at its modelled maximum, non-ASCII text), and whether the request
    // carries a `Configuration` at all — one driven by the deprecated `RespondsTo`, one by
    // `InvokedBy`, and rows carrying none, which must keep whatever the bot already holds.
    //
    // Source: `smithy_query(query="operation",operation="UpdateAppInstanceBot")` — `Name`
    // is `ResourceName` (len 0..256) and `Metadata` is len 0..1024.
    let max_name = "n".repeat(256);
    let max_metadata = "m".repeat(1024);
    let rows: Vec<(&str, String, String, Option<Value>)> = vec![
        (
            "an ordinary rename, no Configuration",
            "renamed".to_string(),
            "metadata-1".to_string(),
            None,
        ),
        (
            "the empty Name and Metadata the model allows",
            String::new(),
            String::new(),
            None,
        ),
        (
            "Name at the modelled maximum",
            max_name.clone(),
            "metadata-2".to_string(),
            None,
        ),
        (
            "Metadata at the modelled maximum",
            "sized".to_string(),
            max_metadata.clone(),
            None,
        ),
        (
            "non-ASCII Name and Metadata",
            "ボット ⚙".to_string(),
            "メタデータ — ©".to_string(),
            None,
        ),
        (
            "a Configuration driven by InvokedBy",
            "reconfigured".to_string(),
            "metadata-3".to_string(),
            Some(invoked_by_configuration(
                "BOTIDNEWCF",
                "de_DE",
                "MENTIONS",
                "ALL",
                Some("Greet_User"),
            )),
        ),
        (
            "a Configuration driven by RespondsTo",
            "reconfigured-again".to_string(),
            String::new(),
            Some(responds_to_configuration("BOTIDOLDCF", "ja_JP")),
        ),
        (
            "no Configuration after one was replaced",
            "pair-only".to_string(),
            "metadata-4".to_string(),
            None,
        ),
    ];

    let mut expected_configuration = created_configuration.clone();
    for (label, name, metadata, configuration) in &rows {
        let (status, answered) =
            update_bot(&emulator, &target, name, metadata, configuration.as_ref()).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected UpdateAppInstanceBot to answer 200, got {status} \
             {answered:?}"
        );
        assert_eq!(
            answered["AppInstanceBotArn"].as_str(),
            Some(target.as_str()),
            "case {label:?}: expected the update to answer with {target:?}, got {answered:?}"
        );
        if let Some(configuration) = configuration {
            expected_configuration = configuration.clone();
        }

        let (status, after) = describe_bot(&emulator, &target).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected the updated bot to describe, got {status} {after:?}"
        );
        assert_eq!(
            member(&after, "Name").as_str(),
            Some(name.as_str()),
            "case {label:?}: expected Name {name:?} after the update, got {after:?}"
        );
        assert_eq!(
            member(&after, "Metadata").as_str(),
            Some(metadata.as_str()),
            "case {label:?}: expected Metadata {metadata:?} after the update, got {after:?}"
        );
        assert_eq!(
            member(&after, "Configuration"),
            expected_configuration,
            "case {label:?}: expected the Configuration {expected_configuration:?}, got \
             {after:?}"
        );
        assert_eq!(
            member(&after, "CreatedTimestamp").as_f64(),
            Some(created),
            "case {label:?}: an update must not move the created instant {created}, got \
             {after:?}"
        );
        let updated = member(&after, "LastUpdatedTimestamp").as_f64();
        assert!(
            updated.is_some_and(|at| at >= created && at >= previous_update),
            "case {label:?}: expected a last-updated instant at or after both the created \
             instant {created} and the previous stamp {previous_update}, got {updated:?}"
        );
        previous_update = updated.unwrap_or(previous_update);
    }

    // The listing reports the pair the LAST update wrote, so the update persisted to the
    // one store every reader of this bot reads.
    let (_, final_name, final_metadata, _) = rows.last().expect("a non-empty table");
    let summary = listed_bot(&emulator, &instance, &target).await;
    assert_eq!(
        summary["Name"].as_str(),
        Some(final_name.as_str()),
        "expected the listing to report the last Name written, got {summary:?}"
    );
    assert_eq!(
        summary["Metadata"].as_str(),
        Some(final_metadata.as_str()),
        "expected the listing to report the last Metadata written, got {summary:?}"
    );

    // Not one of those updates touched the other bot of the same AppInstance.
    let (status, bystander_after) = describe_bot(&emulator, &bystander).await;
    assert_eq!(
        (status, &bystander_after),
        (200, &bystander_before),
        "expected the bystander bot to be exactly what its create left, got \
         {bystander_after:?}"
    );
}

/// RULE: an `UpdateAppInstanceBot` addressed to an `AppInstanceBotArn` this service
/// resolves no bot for persists nothing and is answered by the crate's one rule for a call
/// addressed by a bot's ARN — the permanent 403 refusal for an ARN in an `AppInstance`'s bot
/// space or at or under a DELETED `AppInstance`, and otherwise the absence class ITS model
/// declares, which is the modelled 400 `BadRequestException` carrying the `NotFound` code and
/// the sentence naming the absent resource, since it declares no 404 shape.
#[tokio::test]
async fn updating_an_arn_this_service_holds_no_bot_for_writes_nothing() {
    let emulator = Emulator::new();
    let instance = emulator
        .app_instance("unwritable-bots", "tok-update-absent")
        .await;
    let user = emulator
        .user(&instance, "update-absent-user", "tok-update-absent-user")
        .await;
    let kept = create_bot(
        &emulator,
        &instance,
        "tok-update-kept",
        Some("kept"),
        Some("kept-metadata"),
        &responds_to_configuration("BOTIDKEPTU", "en_US"),
    )
    .await;
    let (status, kept_before) = describe_bot(&emulator, &kept).await;
    assert_eq!(
        status, 200,
        "expected the kept bot to describe, got {status} {kept_before:?}"
    );

    let deleted = create_bot(
        &emulator,
        &instance,
        "tok-update-deleted",
        Some("deleted"),
        None,
        &responds_to_configuration("BOTIDDELEU", "en_US"),
    )
    .await;
    delete_bot(&emulator, &deleted).await;

    let doomed_instance = emulator
        .app_instance("update-doomed", "tok-update-doomed")
        .await;
    let cascaded = create_bot(
        &emulator,
        &doomed_instance,
        "tok-update-cascaded",
        Some("cascaded"),
        None,
        &responds_to_configuration("BOTIDCASCU", "en_US"),
    )
    .await;
    delete_app_instance(&emulator, &doomed_instance).await;

    // Rows span every way a well-formed `ChimeArn` can fail to name a bot this service
    // holds, each with the class it earns.
    let rows: Vec<(&str, String, Unresolved)> = vec![
        (
            "a bot never minted under a live AppInstance",
            format!("{instance}/bot/never-minted"),
            Unresolved::Absent,
        ),
        (
            "a bot under an AppInstance that never existed",
            format!("{instance}-absent/bot/orphan"),
            Unresolved::Absent,
        ),
        ("a bot that was deleted", deleted.clone(), Unresolved::Absent),
        (
            "a live AppInstanceUser's ARN in the bot space",
            user.clone(),
            Unresolved::Absent,
        ),
        (
            "the live parent AppInstance's own ARN",
            instance.clone(),
            Unresolved::Absent,
        ),
        (
            "a live bot's ARN in another account",
            in_another_account(&kept),
            Unresolved::Absent,
        ),
        (
            "a live bot's ARN in another region",
            in_another_region(&kept),
            Unresolved::Absent,
        ),
        (
            "a bot whose parent AppInstance was deleted",
            cascaded.clone(),
            Unresolved::UnderDeletedParent,
        ),
        (
            "the deleted AppInstance's own ARN",
            doomed_instance.clone(),
            Unresolved::UnderDeletedParent,
        ),
    ];

    for (label, arn, class) in &rows {
        let (expected_status, expected_shape, expected_code, expected_message) =
            expected_answer(WRITE_ANSWER, *class, arn);
        let (status, body) = update_bot(&emulator, arn, "written", "written", None).await;
        assert_eq!(
            (
                status,
                body["__type"].as_str(),
                body["Code"].as_str(),
                body["Message"].as_str()
            ),
            (
                expected_status,
                Some(expected_shape.as_str()),
                Some(expected_code.as_str()),
                Some(expected_message.as_str())
            ),
            "case {label:?}: expected the {expected_shape} answer, got {status} {body:?}"
        );
        assert!(
            body.get("AppInstanceBotArn").is_none(),
            "case {label:?}: expected the failure to report no ARN, got {body:?}"
        );
    }

    // None of the refused writes landed anywhere: the one live bot is byte for byte what
    // its create left, last-updated instant included, and the deleted bot's ARN still
    // resolves to nothing, so the read still refuses it.
    let (status, kept_after) = describe_bot(&emulator, &kept).await;
    assert_eq!(
        (status, &kept_after),
        (200, &kept_before),
        "expected the live bot to be untouched by the refusals, got {kept_after:?}"
    );
    let (status, body) = describe_bot(&emulator, &deleted).await;
    assert_eq!(
        (status, body["Code"].as_str(), body["Message"].as_str()),
        (403, Some(FORBIDDEN_CODE), Some(FORBIDDEN_MESSAGE)),
        "expected the deleted bot's ARN to stay unresolvable after the refused update, got \
         {status} {body:?}"
    );
}

/// RULE: the describe's answer tracks whether the addressed bot is in the system — it
/// reports the bot while it is stored and stops answering about the very same ARN once it is
/// not, whatever the bot carried: the modelled 403 `ForbiddenException`, `Code` `Forbidden`
/// and the fixed forbidden-request sentence, naming neither the ARN nor the bot it held,
/// exactly as for an ARN the live parent never minted.
#[tokio::test]
async fn the_answer_tracks_whether_the_bot_is_in_the_system() {
    let emulator = Emulator::new();
    let instance = emulator.app_instance("absent-bots", "tok-absent").await;
    let neighbour = emulator
        .app_instance("absent-bots-neighbour", "tok-absent-neighbour")
        .await;

    // Rows differ in what the bot carries while it exists — which optional members
    // (none, a `Name`, a `Name` and non-ASCII `Metadata`) and which `Configuration` shape
    // (the deprecated `RespondsTo`, or `InvokedBy` with and without a welcome intent) —
    // and in which of the two live `AppInstance`s owns it, so the answer after the delete
    // is asserted over the class and not over one stored bot.
    let rows: Vec<(&str, Option<&str>, Option<&str>, Value)> = vec![
        (
            "a bot carrying neither Name nor Metadata",
            None,
            None,
            responds_to_configuration("BOTIDBAREA", "en_US"),
        ),
        (
            "a bot carrying only a Name",
            Some("named"),
            None,
            invoked_by_configuration("BOTIDNAMED", "en_GB", "ALL", "NONE", None),
        ),
        (
            "a bot carrying a Name and non-ASCII Metadata",
            Some("rich"),
            Some("メタデータ"),
            invoked_by_configuration("BOTIDRICHA", "de_DE", "MENTIONS", "ALL", Some("Welcome")),
        ),
    ];

    for (owner_index, (owner_label, owner)) in [
        ("the first AppInstance", &instance),
        ("another AppInstance", &neighbour),
    ]
    .iter()
    .enumerate()
    {
        for (row_index, (label, name, metadata, configuration)) in rows.iter().enumerate() {
            let case = format!("{label} under {owner_label}");
            // `ClientRequestToken` is len 2..64, pattern `^[-_a-zA-Z0-9]*$`
            // (`smithy_query(query="shape",shape="ClientRequestToken")`), so each row's
            // token is built from the two indices rather than from its label.
            let token = format!("tok-absent-{owner_index}-{row_index}");
            let arn = create_bot(&emulator, owner, &token, *name, *metadata, configuration).await;

            // While the bot is in the system the describe reports it, so the refusal
            // below is about the bot leaving the store and not about an ARN the service
            // never served.
            let (status, body) = describe_bot(&emulator, &arn).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the stored bot to be described, got {status} {body:?}"
            );
            assert_eq!(
                member(&body, "Name").as_str(),
                *name,
                "case {case:?}: expected the stored Name, got {body:?}"
            );
            assert_eq!(
                &member(&body, "Configuration"),
                configuration,
                "case {case:?}: expected the stored Configuration, got {body:?}"
            );

            delete_bot(&emulator, &arn).await;

            // Out of the system: the read stops answering about the ARN it was serving a bot
            // under a moment ago, and reports nothing of that bot or of the reason.
            let (status, body) = describe_bot(&emulator, &arn).await;
            assert_eq!(
                (
                    status,
                    body["__type"].as_str(),
                    body["Code"].as_str(),
                    body["Message"].as_str()
                ),
                (
                    403,
                    Some(FORBIDDEN_SHAPE),
                    Some(FORBIDDEN_CODE),
                    Some(FORBIDDEN_MESSAGE)
                ),
                "case {case:?}: expected the deleted bot's ARN to be refused, got \
                 {status} {body:?}"
            );
            assert!(
                body.get("AppInstanceBot").is_none(),
                "case {case:?}: expected the failure to report no bot, got {body:?}"
            );
            assert!(
                !body.to_string().contains("Configuration"),
                "case {case:?}: expected the absence to report nothing of the bot it held, \
                 got {body:?}"
            );

            // A second ARN the service resolves no bot for earns the same answer, naming
            // itself nowhere in it: the answer is the store's verdict about the bot space the
            // ARN addresses, and not something only a deleted bot earns.
            let other = format!("{owner}/bot/{token}-never-minted");
            let (other_status, other_body) = describe_bot(&emulator, &other).await;
            assert_eq!(
                (
                    other_status,
                    other_body["__type"].as_str(),
                    other_body["Code"].as_str(),
                    other_body["Message"].as_str()
                ),
                (
                    403,
                    Some(FORBIDDEN_SHAPE),
                    Some(FORBIDDEN_CODE),
                    Some(FORBIDDEN_MESSAGE)
                ),
                "case {case:?}: expected {other:?} to earn the same refusal, got \
                 {other_status} {other_body:?}"
            );
        }
    }
}

/// Which operations are addressed BY an `AppInstanceBotArn`, each with the method it
/// answers on and the shape it reports an ARN it DOES report absent through
/// (`smithy_query(query="digest")` on this crate's model lists the three paths under
/// `/app-instance-bots/{AppInstanceBotArn}`, and
/// `smithy_query(query="operation",operation="DescribeAppInstanceBot,UpdateAppInstanceBot,DeleteAppInstanceBot")`
/// their errors: all three declare `BadRequestException` (400) and `ForbiddenException`
/// (403), and the describe ALONE also declares `NotFoundException` (404), the most specific
/// absence shape any operation of this service declares).
const BOT_ADDRESSED_OPERATIONS: [(&str, &str, AbsenceAnswer); 3] = [
    ("DescribeAppInstanceBot", "GET", DESCRIBE_ANSWER),
    ("UpdateAppInstanceBot", "PUT", WRITE_ANSWER),
    ("DeleteAppInstanceBot", "DELETE", WRITE_ANSWER),
];

/// RULE: every operation addressed by an `AppInstanceBotArn` answers an ARN this service
/// holds no bot under from the one shared decision — all three refuse an ARN in an
/// `AppInstance`'s bot space, and an ARN at or under a DELETED `AppInstance`, with the one
/// permanent refusal, and all three report an ARN naming no bot at all absent through the
/// shape ITS own model declares (the read's 404 `NotFoundException`, the two writes' 400
/// `BadRequestException`), carrying the one `NotFound` code and the one sentence naming the
/// absent bot; the control is the live bot, which every one of those operations serves.
#[tokio::test]
async fn every_operation_addressed_by_a_bot_arn_answers_an_unresolvable_one_by_its_class() {
    let emulator = Emulator::new();
    let instance = emulator.app_instance("bot-arn-class", "tok-arn-class").await;
    let user = emulator
        .user(&instance, "arn-class-user", "tok-arn-class-user")
        .await;

    let deleted = create_bot(
        &emulator,
        &instance,
        "tok-arn-class-deleted",
        Some("deleted"),
        None,
        &responds_to_configuration("BOTIDCLASA", "en_US"),
    )
    .await;
    delete_bot(&emulator, &deleted).await;

    let doomed_instance = emulator
        .app_instance("arn-class-doomed", "tok-arn-class-doomed")
        .await;
    let cascaded = create_bot(
        &emulator,
        &doomed_instance,
        "tok-arn-class-cascaded",
        Some("cascaded"),
        None,
        &responds_to_configuration("BOTIDCLASB", "en_US"),
    )
    .await;
    delete_app_instance(&emulator, &doomed_instance).await;

    // The ways a well-formed `ChimeArn` fails to resolve to a bot: never minted, minted and
    // deleted, cascaded away with its parent `AppInstance`, another account's, another
    // region's, and a live ARN of another resource kind.
    let unresolvable: Vec<(&str, String, Unresolved)> = vec![
        (
            "a bot never minted under a live AppInstance",
            format!("{instance}/bot/never-minted"),
            Unresolved::Absent,
        ),
        (
            "a bot under an AppInstance that never existed",
            format!("{instance}-absent/bot/orphan"),
            Unresolved::Absent,
        ),
        ("a bot that was deleted", deleted.clone(), Unresolved::Absent),
        (
            "a bot whose parent AppInstance was deleted",
            cascaded.clone(),
            Unresolved::UnderDeletedParent,
        ),
        (
            "a deleted bot's ARN in another account",
            in_another_account(&deleted),
            Unresolved::Absent,
        ),
        (
            "a deleted bot's ARN in another region",
            in_another_region(&deleted),
            Unresolved::Absent,
        ),
        (
            "a live AppInstanceUser's ARN",
            user.clone(),
            Unresolved::Absent,
        ),
        (
            "the live parent AppInstance's own ARN",
            instance.clone(),
            Unresolved::Absent,
        ),
        (
            "the deleted parent AppInstance's own ARN",
            doomed_instance.clone(),
            Unresolved::UnderDeletedParent,
        ),
    ];

    for (operation, method, answer) in BOT_ADDRESSED_OPERATIONS {
        for (label, arn, class) in &unresolvable {
            let case = format!("{operation} on {label}");
            let (expected_status, expected_shape, expected_code, expected_message) =
                expected_answer(answer, *class, arn);
            // `UpdateAppInstanceBot` is the one of the three with a body, and its
            // `Name`/`Metadata` pair is `@required`.
            let body = (operation == "UpdateAppInstanceBot")
                .then(|| json!({ "Name": "written", "Metadata": "written" }));
            let (status, answered) = emulator
                .call(
                    method,
                    &format!("/app-instance-bots/{}", uri_encode(arn)),
                    body,
                )
                .await;
            assert_eq!(
                (
                    status,
                    answered["__type"].as_str(),
                    answered["Code"].as_str(),
                    answered["Message"].as_str()
                ),
                (
                    expected_status,
                    Some(expected_shape.as_str()),
                    Some(expected_code.as_str()),
                    Some(expected_message.as_str())
                ),
                "case {case:?}: expected the {expected_shape} answer, got {status} {answered:?}"
            );
        }
    }

    // The control: a bot that IS there is served by every one of those operations, so the
    // refusals above are about the ARN resolving to nothing and not a blanket answer.
    let live = create_bot(
        &emulator,
        &instance,
        "tok-arn-class-live",
        Some("live"),
        Some("still here"),
        &responds_to_configuration("BOTIDCLASC", "en_US"),
    )
    .await;
    let (status, described) = describe_bot(&emulator, &live).await;
    assert_eq!(
        status, 200,
        "expected the live bot to be described, got {status} {described:?}"
    );
    let (status, updated) = update_bot(&emulator, &live, "written", "written", None).await;
    assert_eq!(
        status, 200,
        "expected the live bot to take the update, got {status} {updated:?}"
    );
    let (status, removed) = emulator
        .call(
            "DELETE",
            &format!("/app-instance-bots/{}", uri_encode(&live)),
            None,
        )
        .await;
    assert_eq!(
        status, 204,
        "expected the live bot to be deleted, got {status} {removed:?}"
    );
    // And once it is gone its own ARN is one the read no longer answers about, as the rule
    // states.
    let (status, after) = describe_bot(&emulator, &live).await;
    assert_eq!(
        (status, after["Code"].as_str(), after["Message"].as_str()),
        (403, Some(FORBIDDEN_CODE), Some(FORBIDDEN_MESSAGE)),
        "expected the deleted bot's own ARN to be refused by the read, got {status} \
         {after:?}"
    );
}

/// RULE: the describe's answer for an unresolvable `AppInstanceBotArn` is PER-RESOURCE and
/// not a refusal of the caller — the same caller still reads the bot's parent `AppInstance`
/// (200) and still lists that instance's bots (200, with no row for the addressed ARN) —
/// while the ARN it addressed, which is in that instance's bot space, earns the one modelled
/// permanent refusal (403 `Forbidden`, identical for every row and naming no ARN), under a
/// LIVE parent and once that parent has been deleted under them alike: the answer discloses
/// neither whether a bot is there nor why it is not.
#[tokio::test]
async fn the_bot_read_answer_leaves_the_parent_instance_readable() {
    let emulator = Emulator::new();
    let instance = emulator
        .app_instance("per-resource-refusal", "tok-per-resource")
        .await;
    let sibling = create_bot(
        &emulator,
        &instance,
        "tok-per-resource-sibling",
        Some("sibling"),
        Some("listed"),
        &responds_to_configuration("BOTIDSIBLI", "en_US"),
    )
    .await;

    // Rows differ in the SHAPE of the bot id the unresolvable ARN carries under the live
    // parent — a uuid, a decimal id, one long enough to leave the uuid shape far behind,
    // and one carrying the separators a resource path uses — so the answer is asserted
    // over the class and not over one id. Every ARN here stays inside the modelled
    // `ChimeArn` bounds (`smithy_query(query="shape",shape="ChimeArn")`: len 5..1600,
    // pattern `^arn:...:[^/].{0,1023}$`), so what is under test is the answer and not
    // input validation.
    let long_tail = "b".repeat(64);
    let unresolvable: Vec<(&str, String)> = vec![
        (
            "a uuid-shaped bot id",
            format!("{instance}/bot/3f9c1c7e-2b5a-4f8e-9f1a-26a2f7c0d111"),
        ),
        ("a decimal bot id", format!("{instance}/bot/42")),
        ("a long bot id", format!("{instance}/bot/{long_tail}")),
        (
            "a bot id carrying its own path separators",
            format!("{instance}/bot/team/alpha/assistant"),
        ),
    ];

    for (label, arn) in &unresolvable {
        let (status, body) = describe_bot(&emulator, arn).await;
        assert_eq!(
            (status, body["Code"].as_str(), body["Message"].as_str()),
            (403, Some(FORBIDDEN_CODE), Some(FORBIDDEN_MESSAGE)),
            "case {label:?}: expected {arn:?} to be refused, got {status} {body:?}"
        );

        // The controls: the caller that was just refused the bot still reads the
        // parent instance and still lists its bots, so the answer is about the addressed
        // resource and not about the caller.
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
            "case {label:?}: expected the parent AppInstance to stay readable, got \
             {status} {described:?}"
        );
        assert_eq!(
            listed_bot(&emulator, &instance, arn).await,
            Value::Null,
            "case {label:?}: expected the listing to hold no row for {arn:?}"
        );
        assert_ne!(
            listed_bot(&emulator, &instance, &sibling).await,
            Value::Null,
            "case {label:?}: expected the listing to still report the sibling bot \
             {sibling:?}"
        );
    }

    // And the answer does not move when the parent instance is deleted under them: the ARNs
    // resolved to no bot before and resolve to no bot now, and the refusal says neither which
    // ARN it was asked about nor what became of it — so the row the caller probed under a live
    // parent, every other row, and the sibling bot the delete cascaded away all carry one and
    // the same body.
    let under_live_parent = describe_bot(&emulator, &unresolvable[0].1).await;
    assert_eq!(
        (
            under_live_parent.0,
            under_live_parent.1["Code"].as_str()
        ),
        (403, Some(FORBIDDEN_CODE)),
        "expected the refusal under the live parent, got {under_live_parent:?}"
    );
    delete_app_instance(&emulator, &instance).await;
    let first_refusal = describe_bot(&emulator, &unresolvable[0].1).await;
    assert_eq!(
        (
            first_refusal.0,
            without_request_id(&first_refusal.1)
        ),
        (
            under_live_parent.0,
            without_request_id(&under_live_parent.1)
        ),
        "expected the read under a deleted parent to answer exactly what it answered under \
         the live one ({under_live_parent:?}), got {first_refusal:?}"
    );
    assert_eq!(
        (
            first_refusal.0,
            first_refusal.1["Code"].as_str(),
            first_refusal.1["Message"].as_str()
        ),
        (403, Some(FORBIDDEN_CODE), Some(FORBIDDEN_MESSAGE)),
        "expected the read under a deleted parent to be refused, got {first_refusal:?}"
    );
    for (label, arn) in &unresolvable {
        let refusal = describe_bot(&emulator, arn).await;
        assert_eq!(
            (refusal.0, without_request_id(&refusal.1)),
            (first_refusal.0, without_request_id(&first_refusal.1)),
            "case {label:?}: expected the refusal under a deleted parent to match the \
             first ({first_refusal:?}), got {refusal:?}"
        );
    }
    let refusal = describe_bot(&emulator, &sibling).await;
    assert_eq!(
        (refusal.0, without_request_id(&refusal.1)),
        (first_refusal.0, without_request_id(&first_refusal.1)),
        "expected the cascaded sibling bot to earn the same refusal \
         ({first_refusal:?}), got {refusal:?}"
    );
}

/// RULE: the read's answer for an `AppInstanceBotArn` this service holds no live bot under is
/// an ANSWER and nothing else — it writes nothing, so the parent `AppInstance` stays readable,
/// its listing keeps exactly the bots it held and gains no row for the ARN just answered, a bot
/// it does hold still reads back byte for byte, and a bot minted under that parent after the
/// refusals is served by the very same read.
///
/// The rows span the forms an unresolvable bot id takes under a LIVE parent (a uuid, a
/// decimal id, a non-ASCII id, one carrying its own path separators) beside an ARN naming a
/// bot of an `AppInstance` that never existed; every `ChimeArn` here satisfies the modelled
/// input (`smithy_query(query="shape",shape="ChimeArn")`: len 5..1600, pattern
/// `^arn:...:[^/].{0,1023}$`), so what is under test is the answer and not input validation.
#[tokio::test]
async fn an_unresolved_bot_read_answers_without_changing_what_a_later_caller_sees() {
    let emulator = Emulator::new();
    let instance = emulator.app_instance("probed-bots", "tok-probed").await;
    let held = create_bot(
        &emulator,
        &instance,
        "tok-probed-held",
        Some("held"),
        Some("listed"),
        &responds_to_configuration("BOTIDPROBE", "en_US"),
    )
    .await;
    let (status, held_before) = describe_bot(&emulator, &held).await;
    assert_eq!(
        status, 200,
        "expected the held bot to describe, got {status} {held_before:?}"
    );
    let listed_before = listed_bot(&emulator, &instance, &held).await;

    let rows: Vec<(&str, String)> = vec![
        (
            "a uuid-shaped bot id the live parent never minted",
            format!("{instance}/bot/5f2b8d41-7c03-4a19-9d6e-1b84f0c7a255"),
        ),
        ("a decimal bot id", format!("{instance}/bot/13")),
        (
            "a bot id carrying non-ASCII characters",
            format!("{instance}/bot/ロボット"),
        ),
        (
            "a bot id carrying its own path separators",
            format!("{instance}/bot/team/beta/assistant"),
        ),
        (
            "a bot of an AppInstance that never existed",
            format!("{instance}-absent/bot/orphan"),
        ),
    ];

    // One answer for every row, whatever the ARN: the answers are collected with the
    // addressed ARN written out and counted, so the assertion shows they are one body and
    // not merely one status each.
    let mut refusals: BTreeSet<String> = BTreeSet::new();
    for (label, arn) in &rows {
        let (status, body) = describe_bot(&emulator, arn).await;
        assert_eq!(
            (status, body["Code"].as_str(), body["Message"].as_str()),
            (403, Some(FORBIDDEN_CODE), Some(FORBIDDEN_MESSAGE)),
            "case {label:?}: expected {arn:?} to be refused, got {status} {body:?}"
        );
        refusals.insert(
            without_request_id(&body)
                .to_string()
                .replace(arn.as_str(), "<the addressed ARN>"),
        );

        // Nothing the answer touched: the parent reads, the listing holds no row for the
        // ARN just answered and the same row for the bot that is there, and that bot is byte
        // for byte what its create left.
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
            "case {label:?}: expected the parent AppInstance to stay readable, got \
             {status} {described:?}"
        );
        assert_eq!(
            listed_bot(&emulator, &instance, arn).await,
            Value::Null,
            "case {label:?}: expected the listing to hold no row for {arn:?}"
        );
        assert_eq!(
            listed_bot(&emulator, &instance, &held).await,
            listed_before,
            "case {label:?}: expected the listing to still report the held bot as it was \
             ({listed_before:?})"
        );
        let (status, held_after) = describe_bot(&emulator, &held).await;
        assert_eq!(
            (status, &held_after),
            (200, &held_before),
            "case {label:?}: expected the held bot to be untouched, got {held_after:?}"
        );
    }
    assert_eq!(
        refusals.len(),
        1,
        "expected one answer for every unresolvable bot ARN, got {refusals:?}"
    );

    // The parent still mints, and the read that answered those ARNs serves the bot it minted:
    // the refusals were answers about the store and left nothing behind.
    let minted = create_bot(
        &emulator,
        &instance,
        "tok-probed-after",
        Some("after"),
        None,
        &invoked_by_configuration("BOTIDAFTER", "en_GB", "ALL", "NONE", None),
    )
    .await;
    let (status, described) = describe_bot(&emulator, &minted).await;
    assert_eq!(
        (
            status,
            member(&described, "AppInstanceBotArn").as_str(),
            member(&described, "Name").as_str()
        ),
        (200, Some(minted.as_str()), Some("after")),
        "expected the bot minted after the absences to be reported, got {status} \
         {described:?}"
    );
}

/// The response header a REST+JSON client resolves a failure's error SHAPE from.
///
/// The shape name is what an SDK reports as the error class, in this header and in the
/// body's `__type`; the body's `Code` member is this service's own narrower enum
/// (`smithy_query(query="shape",shape="ErrorCode")`: `Forbidden`, `NotFound`, …), so the
/// class a caller branches on cannot be asserted from `Code` alone.
const ERROR_SHAPE_HEADER: &str = "x-amzn-errortype";

/// The shape name `ForbiddenException` carries on the wire.
const FORBIDDEN_SHAPE: &str = "ForbiddenException";

/// The shape name `DescribeAppInstanceBot` reports an absence through: the modelled
/// `NotFoundException`, the only 404 shape in this model and the most specific absence shape
/// any operation of this service declares.
const ABSENCE_SHAPE_404: &str = "NotFoundException";

/// The shape name the absence the two WRITE operations report carries on the wire: neither
/// declares a 404 shape, so each reports it through the modelled `BadRequestException`.
const ABSENCE_SHAPE_400: &str = "BadRequestException";

/// `GET /app-instance-bots/{AppInstanceBotArn}`, with the error shape the wire named.
async fn describe_bot_with_shape(
    emulator: &Emulator,
    app_instance_bot_arn: &str,
) -> (u16, Option<String>, Value) {
    let (status, headers, body) = emulator
        .call_with_headers(
            "GET",
            &format!("/app-instance-bots/{}", uri_encode(app_instance_bot_arn)),
            None,
        )
        .await;
    let shape = headers.get(ERROR_SHAPE_HEADER).map(|value| {
        value
            .to_str()
            .expect("the error-shape header is a shape name")
            .to_string()
    });
    (status, shape, body)
}

/// RULE: the CLASS an SDK reads off the wire for a `DescribeAppInstanceBot` addressed to an
/// `AppInstanceBotArn` this service holds no bot under is the most specific shape this
/// operation's own model declares for the answer it serves — `ForbiddenException` (403, `Code`
/// `Forbidden`, the fixed forbidden-request sentence naming no ARN) for an ARN in an
/// `AppInstance`'s bot space or at or under a deleted `AppInstance`, and `NotFoundException`
/// (404, `Code` `NotFound`, the sentence naming the addressed `AppInstanceBot`) for an ARN
/// naming no bot at all — named in `x-amzn-errortype` and in the body's `__type`, and never
/// the 400 `BadRequestException` the two writes report an absence through.
///
/// The rows span every way a well-formed `ChimeArn` reaches this read without resolving to
/// a bot (a bot id the live parent never minted, at several shapes and sizes; a bot deleted
/// from it; a bot cascaded away with its parent; the same ARN in another region or
/// account; an ARN naming another resource kind), and the live bot beside them is the
/// control that the read still serves what it holds.
#[tokio::test]
async fn the_bot_read_names_the_modelled_class_an_sdk_reads() {
    let emulator = Emulator::new();
    let instance = emulator.app_instance("wire-class", "tok-wire-class").await;
    let user = emulator
        .user(&instance, "wire-class-user", "tok-wire-class-user")
        .await;
    let live = create_bot(
        &emulator,
        &instance,
        "tok-wire-class-live",
        Some("live"),
        Some("held"),
        &responds_to_configuration("BOTIDLIVEA", "en_US"),
    )
    .await;
    let deleted = create_bot(
        &emulator,
        &instance,
        "tok-wire-class-deleted",
        Some("deleted"),
        None,
        &invoked_by_configuration("BOTIDDELEB", "de_DE", "ALL", "NONE", None),
    )
    .await;
    delete_bot(&emulator, &deleted).await;

    let doomed = emulator
        .app_instance("wire-class-doomed", "tok-wire-class-doomed")
        .await;
    let cascaded = create_bot(
        &emulator,
        &doomed,
        "tok-wire-class-cascaded",
        None,
        None,
        &responds_to_configuration("BOTIDCASCB", "ja_JP"),
    )
    .await;
    delete_app_instance(&emulator, &doomed).await;

    // Bot ids of several shapes and sizes under the LIVE parent, so the answer is pinned
    // over the class of unresolvable ARNs rather than over one id. Each ARN stays inside
    // the modelled bounds of the input (`smithy_query(query="shape",shape="ChimeArn")`:
    // len 5..1600, pattern `^arn:...:[^/].{0,1023}$`), so what is under test is the
    // answer and not input validation.
    let long_id = "9".repeat(128);
    let unresolvable: Vec<(&str, String, Unresolved)> = vec![
        (
            "a uuid-shaped bot id the parent never minted",
            format!("{instance}/bot/7c4a1f20-9d3b-4e55-8a01-5c2d9b7e4f30"),
            Unresolved::Absent,
        ),
        (
            "a single-character bot id",
            format!("{instance}/bot/z"),
            Unresolved::Absent,
        ),
        (
            "a long numeric bot id",
            format!("{instance}/bot/{long_id}"),
            Unresolved::Absent,
        ),
        (
            "a bot id carrying non-ASCII characters",
            format!("{instance}/bot/ロボット"),
            Unresolved::Absent,
        ),
        (
            "a bot deleted from the live parent",
            deleted.clone(),
            Unresolved::Absent,
        ),
        (
            "a bot cascaded away with its parent",
            cascaded.clone(),
            Unresolved::UnderDeletedParent,
        ),
        (
            "the live bot's ARN in another region",
            in_another_region(&live),
            Unresolved::Absent,
        ),
        (
            "the live bot's ARN in another account",
            in_another_account(&live),
            Unresolved::Absent,
        ),
        (
            "an AppInstanceUser ARN",
            user.clone(),
            Unresolved::Absent,
        ),
    ];

    for (label, arn, class) in &unresolvable {
        let (expected_status, expected_shape, expected_code, expected_message) =
            expected_answer(DESCRIBE_ANSWER, *class, arn);
        let (status, shape, body) = describe_bot_with_shape(&emulator, arn).await;
        assert_eq!(
            (status, shape.as_deref()),
            (expected_status, Some(expected_shape.as_str())),
            "case {label:?}: expected {arn:?} to carry the {expected_shape} class, got \
             {status} {shape:?} {body:?}"
        );
        assert_eq!(
            (
                body["__type"].as_str(),
                body["Code"].as_str(),
                body["Message"].as_str()
            ),
            (
                Some(expected_shape.as_str()),
                Some(expected_code.as_str()),
                Some(expected_message.as_str())
            ),
            "case {label:?}: expected the body to name the {expected_shape} class and \
             carry its sentence, got {body:?}"
        );
        let rendered = body.to_string();
        // The answer names the one class this read serves for its cause and never the 400
        // shape the two writes report an absence through — which this read does not declare.
        assert!(
            rendered.contains(expected_shape.as_str()) && !rendered.contains(ABSENCE_SHAPE_400),
            "case {label:?}: expected the answer to name the {expected_shape} class and not \
             {ABSENCE_SHAPE_400}, got {rendered}"
        );
        // An absence carries the `NotFound` code and names the ARN the caller addressed; the
        // permanent refusal discloses neither.
        assert_eq!(
            (
                rendered.contains(NOT_FOUND_CODE),
                rendered.contains(arn.as_str())
            ),
            (
                reports_absence(*class, arn),
                reports_absence(*class, arn)
            ),
            "case {label:?}: expected an absence to report {NOT_FOUND_CODE} and name {arn:?}, \
             and the permanent refusal to report neither, got {rendered}"
        );
        assert!(
            body.get("AppInstanceBot").is_none(),
            "case {label:?}: expected the failure to report no bot, got {body:?}"
        );

        // The controls that make this a per-resource answer: the same caller still reads
        // the parent instance and still lists its bots, which hold no row for the ARN just
        // answered.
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
            "case {label:?}: expected the parent AppInstance to stay readable, got \
             {status} {described:?}"
        );
        assert_eq!(
            listed_bot(&emulator, &instance, arn).await,
            Value::Null,
            "case {label:?}: expected the listing to hold no row for {arn:?}"
        );
    }

    // The control: the bot this service DOES hold is still reported, with no error shape
    // on the wire at all, so the refusal above is the answer for an unresolvable ARN and
    // not for every read.
    let (status, shape, body) = describe_bot_with_shape(&emulator, &live).await;
    assert_eq!(
        (status, shape.as_deref(), member(&body, "Name").as_str()),
        (200, None, Some("live")),
        "expected the live bot to be reported with no error shape, got {status} {shape:?} \
         {body:?}"
    );
}

/// RULE: the describe's answer follows the STORE and not the shape of the ARN — the same
/// read reports a bot while this service holds it and stops answering about the very same ARN
/// once it does not — and that answer is itself a READ: repeating it answers exactly the same,
/// and leaves every other bot of the instance where it was.
///
/// The rows differ in what the bot carried while it was stored (which optional members, and
/// which `Configuration` shape), so what is pinned is the class and not one stored bot.
#[tokio::test]
async fn the_bot_read_follows_the_store_and_changes_nothing() {
    let emulator = Emulator::new();
    let instance = emulator.app_instance("absence-store", "tok-absence").await;
    let bystander = create_bot(
        &emulator,
        &instance,
        "tok-absence-bystander",
        Some("bystander"),
        Some("still here"),
        &responds_to_configuration("BOTIDBYSTA", "en_US"),
    )
    .await;
    let (status, bystander_before) = describe_bot(&emulator, &bystander).await;
    assert_eq!(
        status, 200,
        "expected the bystander bot to describe, got {status} {bystander_before:?}"
    );

    let rows: Vec<(&str, Option<&str>, Option<&str>, Value)> = vec![
        (
            "a bot carrying neither Name nor Metadata",
            None,
            None,
            responds_to_configuration("BOTIDSTORA", "en_US"),
        ),
        (
            "a bot carrying only a Name",
            Some("named"),
            None,
            invoked_by_configuration("BOTIDSTORB", "en_GB", "AUTO", "ALL", None),
        ),
        (
            "a bot carrying a Name and non-ASCII Metadata",
            Some("rich"),
            Some("メタデータ"),
            invoked_by_configuration("BOTIDSTORC", "ja_JP", "MENTIONS", "NONE", Some("Welcome")),
        ),
    ];

    for (row_index, (label, name, metadata, configuration)) in rows.iter().enumerate() {
        // `ClientRequestToken` is len 2..64, pattern `^[-_a-zA-Z0-9]*$`
        // (`smithy_query(query="shape",shape="ClientRequestToken")`), so the row's token is
        // built from its index rather than from its label.
        let token = format!("tok-absence-store-{row_index}");
        let arn = create_bot(&emulator, &instance, &token, *name, *metadata, configuration).await;

        // Held: the read reports the bot, so the absence below is the store's answer and
        // not something the ARN's shape earns.
        let (status, held) = describe_bot(&emulator, &arn).await;
        assert_eq!(
            (status, member(&held, "AppInstanceBotArn").as_str()),
            (200, Some(arn.as_str())),
            "case {label:?}: expected the stored bot to be reported, got {status} {held:?}"
        );

        delete_bot(&emulator, &arn).await;

        // Not held: the read stops answering about the very same ARN, through the
        // `ForbiddenException` its model declares, and reports nothing of the bot it held a
        // moment ago.
        let first = describe_bot_with_shape(&emulator, &arn).await;
        assert_eq!(
            (
                first.0,
                first.1.as_deref(),
                first.2["Code"].as_str(),
                first.2["Message"].as_str()
            ),
            (
                403,
                Some(FORBIDDEN_SHAPE),
                Some(FORBIDDEN_CODE),
                Some(FORBIDDEN_MESSAGE)
            ),
            "case {label:?}: expected the one refusal, got {first:?}"
        );
        assert!(
            first.2.get("AppInstanceBot").is_none(),
            "case {label:?}: expected the failure to report no bot, got {first:?}"
        );

        // The answer is a READ: asked again, it answers the same (but for the per-run
        // request id its envelope names), and the bot beside it is byte for byte what its
        // create left.
        let again = describe_bot_with_shape(&emulator, &arn).await;
        assert_eq!(
            (again.0, again.1.clone(), without_request_id(&again.2)),
            (first.0, first.1.clone(), without_request_id(&first.2)),
            "case {label:?}: expected the second read to answer exactly what the first \
             did, got {again:?}"
        );
        let (status, bystander_after) = describe_bot(&emulator, &bystander).await;
        assert_eq!(
            (status, &bystander_after),
            (200, &bystander_before),
            "case {label:?}: expected the bystander bot to be untouched, got \
             {bystander_after:?}"
        );
    }
}

/// RULE: the answer every operation addressed by an `AppInstanceBotArn` gives one it holds no
/// bot under is ONE decision — the same `Code` and the same sentence from all three — with only
/// the SHAPE each operation's own model declares differing where they report an absence: the
/// read's 404 `NotFoundException` and the two writes' 400 `BadRequestException`, both carrying
/// the `NotFound` code and the one sentence naming the addressed bot. All three refuse an ARN
/// in an `AppInstance`'s bot space, and one at or under a DELETED `AppInstance`, with the one
/// permanent refusal instead.
///
/// The rows differ along what the rule generalises over: WHY the ARN resolves to no bot, and
/// the FORM of the bot id it carries.
#[tokio::test]
async fn the_bot_operations_report_one_absence_through_the_shape_each_model_declares() {
    let emulator = Emulator::new();
    let instance = emulator.app_instance("one-absence", "tok-one-absence").await;
    let user = emulator
        .user(&instance, "one-absence-user", "tok-one-absence-user")
        .await;

    // A bot that WAS real and was deleted, beside ids nothing here ever carried.
    let deleted = create_bot(
        &emulator,
        &instance,
        "tok-one-absence-deleted",
        Some("deleted"),
        None,
        &responds_to_configuration("BOTIDONEAB", "en_US"),
    )
    .await;
    delete_bot(&emulator, &deleted).await;

    // An `AppInstance` deleted with a bot under it: the other cause the rule distinguishes.
    let doomed = emulator
        .app_instance("one-absence-doomed", "tok-one-absence-doomed")
        .await;
    let cascaded = create_bot(
        &emulator,
        &doomed,
        "tok-one-absence-cascaded",
        None,
        None,
        &invoked_by_configuration("BOTIDONECA", "ja_JP", "ALL", "NONE", None),
    )
    .await;
    delete_app_instance(&emulator, &doomed).await;

    // Every ARN below satisfies the modelled input pattern
    // (`smithy_query(query="shape",shape="ChimeArn")`: len 5..1600, pattern
    // `^arn:[a-z0-9-\.]{1,63}:[a-z0-9-\.]{0,63}:[a-z0-9-\.]{0,63}:[a-z0-9-\.]{0,63}:[^/].{0,1023}$`),
    // so what is under test is the answer and not input validation.
    let rows: Vec<(&str, String, Unresolved)> = vec![
        (
            "a uuid-shaped bot id the live parent never minted",
            format!("{instance}/bot/00000000-0000-4000-8000-000000000000"),
            Unresolved::Absent,
        ),
        (
            "a decimal bot id the live parent never minted",
            format!("{instance}/bot/7"),
            Unresolved::Absent,
        ),
        (
            "a bot id carrying non-ASCII characters",
            format!("{instance}/bot/ロボット"),
            Unresolved::Absent,
        ),
        (
            "a bot id carrying its own path separators",
            format!("{instance}/bot/team/alpha"),
            Unresolved::Absent,
        ),
        (
            "a bot the live parent minted and then deleted",
            deleted.clone(),
            Unresolved::Absent,
        ),
        (
            "a live AppInstanceUser's ARN",
            user.clone(),
            Unresolved::Absent,
        ),
        (
            "a bot cascaded away with its parent AppInstance",
            cascaded.clone(),
            Unresolved::UnderDeletedParent,
        ),
        (
            "the deleted parent AppInstance's own ARN",
            doomed.clone(),
            Unresolved::UnderDeletedParent,
        ),
    ];

    for (label, arn, class) in &rows {
        // What every operation addressed by one ARN must agree on: the `Code` a client
        // branches on and the sentence. Read off the wire rather than assumed, so the
        // agreement is what the assertion shows; only the SHAPE is each operation's own.
        let mut agreed: Option<(&str, String)> = None;
        for (operation, method, answer) in BOT_ADDRESSED_OPERATIONS {
            let case = format!("{operation} on {label}");
            let (expected_status, expected_shape, expected_code, expected_message) =
                expected_answer(answer, *class, arn);
            // `UpdateAppInstanceBot` is the one of the three with a body, and its
            // `Name`/`Metadata` pair is `@required`.
            let body = (operation == "UpdateAppInstanceBot")
                .then(|| json!({ "Name": "written", "Metadata": "" }));
            let (status, answered) = emulator
                .call(
                    method,
                    &format!("/app-instance-bots/{}", uri_encode(arn)),
                    body,
                )
                .await;
            assert_eq!(
                (
                    status,
                    answered["__type"].as_str(),
                    answered["Code"].as_str(),
                    answered["Message"].as_str()
                ),
                (
                    expected_status,
                    Some(expected_shape.as_str()),
                    Some(expected_code.as_str()),
                    Some(expected_message.as_str())
                ),
                "case {case:?}: expected the {expected_shape} answer, got {status} {answered:?}"
            );
            let reported = format!(
                "Code={:?}, Message={:?}",
                answered["Code"].as_str(),
                answered["Message"].as_str()
            );
            match &agreed {
                None => agreed = Some((operation, reported)),
                Some((first_operation, first_reported)) => assert_eq!(
                    &reported, first_reported,
                    "case {case:?}: expected the same Code and sentence as \
                     {first_operation:?} ({first_reported}), got {reported}"
                ),
            }
        }
    }

    // The control, round-tripped through the reader: a bot this service holds is reported,
    // and the very same ARN stops being answered about once the delete has taken it out of
    // the store — so the answers above follow the store and are not a blanket answer.
    let live = create_bot(
        &emulator,
        &instance,
        "tok-one-absence-live",
        Some("live"),
        Some("held"),
        &responds_to_configuration("BOTIDONELI", "en_US"),
    )
    .await;
    let (status, described) = describe_bot(&emulator, &live).await;
    assert_eq!(
        (status, member(&described, "AppInstanceBotArn").as_str()),
        (200, Some(live.as_str())),
        "expected the live bot to be reported, got {status} {described:?}"
    );
    delete_bot(&emulator, &live).await;
    let (status, after) = describe_bot(&emulator, &live).await;
    assert_eq!(
        (
            status,
            after["__type"].as_str(),
            after["Code"].as_str(),
            after["Message"].as_str()
        ),
        (
            403,
            Some(FORBIDDEN_SHAPE),
            Some(FORBIDDEN_CODE),
            Some(FORBIDDEN_MESSAGE)
        ),
        "expected the deleted bot's ARN to be refused by the read, got {status} {after:?}"
    );
}

/// RULE: a `DescribeAppInstanceBot` addressed to an `AppInstanceBotArn` that names no bot of
/// an `AppInstance` at all reports that absence through the most specific absence shape its
/// own model declares — the modelled `NotFoundException`, HTTP 404, `Code` `NotFound`, the one
/// sentence naming the addressed `AppInstanceBot` — named in `x-amzn-errortype` and in the
/// body's `__type`; an ARN in an `AppInstance`'s bot space, and one at or under a DELETED
/// `AppInstance`, are answered by the permanent 403 refusal instead, and neither answer ever
/// carries the 400 shape this operation's model does not declare for an absence.
///
/// This is the 404 arm of the crate's one unresolved-ARN rule, reachable through the one
/// operation whose model declares a 404 shape
/// (`smithy_query(query="operation",operation="DescribeAppInstanceBot")` lists
/// `{"shape": "NotFoundException", "errorKind": "client", "httpError": 404}`, and
/// `smithy_query(query="doc",shape="NotFoundException")` gives its trigger: "One or more of
/// the resources in the request does not exist in the system.").
///
/// The rows span what the rule generalises over: what the ARN addresses and the CAUSE it
/// resolves to nothing for — a bot id a live parent never minted (uuid-shaped, decimal,
/// non-ASCII, carrying its own path separators), one it minted and deleted, one under an
/// `AppInstance` that never existed, a live bot's ARN in another account or region, and a live
/// ARN of another resource kind entirely.
#[tokio::test]
async fn an_arn_naming_no_bot_is_reported_through_the_only_404_shape_this_model_declares() {
    let emulator = Emulator::new();
    let instance = emulator.app_instance("absent-404", "tok-absent-404").await;
    let user = emulator
        .user(&instance, "absent-404-user", "tok-absent-404-user")
        .await;
    let live = create_bot(
        &emulator,
        &instance,
        "tok-absent-404-live",
        Some("live"),
        Some("held"),
        &responds_to_configuration("BOTID404LI", "en_US"),
    )
    .await;
    let deleted = create_bot(
        &emulator,
        &instance,
        "tok-absent-404-deleted",
        Some("deleted"),
        None,
        &responds_to_configuration("BOTID404DE", "en_US"),
    )
    .await;
    delete_bot(&emulator, &deleted).await;

    let doomed = emulator
        .app_instance("absent-404-doomed", "tok-absent-404-doomed")
        .await;
    let cascaded = create_bot(
        &emulator,
        &doomed,
        "tok-absent-404-cascaded",
        None,
        None,
        &responds_to_configuration("BOTID404CA", "ja_JP"),
    )
    .await;
    delete_app_instance(&emulator, &doomed).await;

    // Every ARN below satisfies the modelled input
    // (`smithy_query(query="shape",shape="ChimeArn")`: len 5..1600, pattern
    // `^arn:[a-z0-9-\.]{1,63}:[a-z0-9-\.]{0,63}:[a-z0-9-\.]{0,63}:[a-z0-9-\.]{0,63}:[^/].{0,1023}$`),
    // so what is under test is the answer and not input validation.
    let rows: Vec<(&str, String, Unresolved)> = vec![
        (
            "a uuid-shaped bot id the live parent never minted",
            format!("{instance}/bot/00000000-0000-4000-8000-000000000000"),
            Unresolved::Absent,
        ),
        (
            "a decimal bot id the live parent never minted",
            format!("{instance}/bot/404"),
            Unresolved::Absent,
        ),
        (
            "a bot id carrying non-ASCII characters",
            format!("{instance}/bot/ロボット"),
            Unresolved::Absent,
        ),
        (
            "a bot id carrying its own path separators",
            format!("{instance}/bot/team/gamma/assistant"),
            Unresolved::Absent,
        ),
        (
            "a bot the live parent minted and then deleted",
            deleted.clone(),
            Unresolved::Absent,
        ),
        (
            "a bot under an AppInstance that never existed",
            format!("{instance}-absent/bot/orphan"),
            Unresolved::Absent,
        ),
        (
            "the live bot's ARN in another account",
            in_another_account(&live),
            Unresolved::Absent,
        ),
        (
            "the live bot's ARN in another region",
            in_another_region(&live),
            Unresolved::Absent,
        ),
        (
            "a live AppInstanceUser's ARN",
            user.clone(),
            Unresolved::Absent,
        ),
        (
            "a bot cascaded away with its parent AppInstance",
            cascaded.clone(),
            Unresolved::UnderDeletedParent,
        ),
        (
            "the deleted parent AppInstance's own ARN",
            doomed.clone(),
            Unresolved::UnderDeletedParent,
        ),
    ];

    for (label, arn, class) in &rows {
        let (expected_status, expected_shape, expected_code, expected_message) =
            expected_answer(DESCRIBE_ANSWER, *class, arn);
        let (status, shape, body) = describe_bot_with_shape(&emulator, arn).await;
        assert_eq!(
            (
                status,
                shape.as_deref(),
                body["__type"].as_str(),
                body["Code"].as_str(),
                body["Message"].as_str()
            ),
            (
                expected_status,
                Some(expected_shape.as_str()),
                Some(expected_shape.as_str()),
                Some(expected_code.as_str()),
                Some(expected_message.as_str())
            ),
            "case {label:?}: expected the {expected_shape} answer ({expected_status}), got \
             {status} {shape:?} {body:?}"
        );
        // The 404 shape is served for an absence and for nothing else, and the 400 shape this
        // operation's model does not declare for an absence is never on the wire.
        let rendered = body.to_string();
        assert_eq!(
            (
                shape.as_deref() == Some(ABSENCE_SHAPE_404),
                rendered.contains(ABSENCE_SHAPE_400)
            ),
            (reports_absence(*class, arn), false),
            "case {label:?}: expected {ABSENCE_SHAPE_404} for an absence alone and \
             {ABSENCE_SHAPE_400} nowhere, got {shape:?} {rendered}"
        );
        assert!(
            body.get("AppInstanceBot").is_none(),
            "case {label:?}: expected the failure to report no bot, got {body:?}"
        );
    }

    // The control, round-tripped through this same reader: the bot this service holds is
    // reported with no error shape at all, and the very same ARN stops being answered about
    // once the delete has taken it out of the store.
    let (status, shape, body) = describe_bot_with_shape(&emulator, &live).await;
    assert_eq!(
        (status, shape.as_deref(), member(&body, "Name").as_str()),
        (200, None, Some("live")),
        "expected the live bot to be reported with no error shape, got {status} {shape:?} \
         {body:?}"
    );
    delete_bot(&emulator, &live).await;
    let (status, shape, body) = describe_bot_with_shape(&emulator, &live).await;
    assert_eq!(
        (
            status,
            shape.as_deref(),
            body["Code"].as_str(),
            body["Message"].as_str()
        ),
        (
            403,
            Some(FORBIDDEN_SHAPE),
            Some(FORBIDDEN_CODE),
            Some(FORBIDDEN_MESSAGE)
        ),
        "expected the deleted bot's own ARN to be refused, got {status} {shape:?} {body:?}"
    );
}
