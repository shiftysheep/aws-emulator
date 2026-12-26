// SPDX-License-Identifier: CC0-1.0

//! The expression a `@pattern` refusal of an ARN-VALUED member quotes, end to end over the
//! wire (`awsJson1_1`, `POST /` with `X-Amz-Target: AWSEvents.<Operation>`) through the real
//! `MultiServiceRouter`.
//!
//! The RULE asserted here: a constraint clause quotes the expression this service PUBLISHES
//! for the shape the violating member targets, and the shape an event bus's and an archive's
//! own ARN are declared with is published exactly as the model declares it — the whole-value
//! `^`/`$` pair included. What is published belongs to the SHAPE, so every member targeting
//! that shape is quoted the same way whatever operation carries it; a shape this service
//! publishes WITHOUT that pair (an archive's name, a replay's name) keeps being quoted
//! without it, which is why the form cannot be read off the text and is not a property of
//! ARNs as a class.
//!
//! The expressions below are the model's own
//! (`smithy_query(query="shape", shape="EventBusArn,ArchiveArn,ArchiveName,ReplayName")`),
//! written out here rather than imported, so a wrong constant in the implementation cannot
//! make a row pass; so is the drop of the pair the control rows expect, which they spell out
//! themselves.
//!
//! The rows span what the rule generalises over: the operation (an archive create, two
//! listings and a replay start), the published form (as declared, and without the pair), and
//! what makes the submitted value violate its expression (a resource part carrying no `/`
//! separator, an ARN of another service, text that is no ARN at all, an empty resource part).
//! One row is no refusal at all: an acceptable ARN of the same shape is ACCEPTED, so the
//! clause is about the quoting rather than about refusing every ARN.

use serde_json::{json, Value};

use crate::api_destination_update::{emulator, error_code, events, message};

/// The region the shared call helper signs for.
const REGION: &str = "us-west-2";

/// The error code every refused input member of this service answers under.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The expression an event bus's and an archive's own ARN are declared with, as the model
/// spells it (`smithy_query(query="shape", shape="EventBusArn,ArchiveArn")`): the shape every
/// `EventSourceArn` member targets.
const EVENT_BUS_ARN_PATTERN: &str =
    r"^arn:aws([a-z]|\-)*:events:([a-z]|\d|\-)*:([0-9]{12})?:.+\/.+$";

/// `ArchiveName`'s own expression, as the model spells it.
const ARCHIVE_NAME_PATTERN: &str = r"^[\.\-_A-Za-z0-9]+$";

/// `ReplayName`'s own expression, as the model spells it.
const REPLAY_NAME_PATTERN: &str = r"^[\.\-_A-Za-z0-9]+$";

/// Which of the two forms this service publishes an expression in.
#[derive(Debug, Clone, Copy)]
enum Quoting {
    /// The model's own text, the whole-value anchoring pair included.
    AsDeclared,
    /// The expression inside the whole-value pair the model writes around it.
    WithoutTheWholeValuePair,
}

/// The expression a clause must quote for `model_pattern`, in the form this service publishes
/// it in. The drop of the pair is spelled out here rather than imported, and it panics on a
/// constant that is no whole-value expression.
fn published_expression(model_pattern: &str, quoting: Quoting) -> &str {
    let body = model_pattern
        .strip_prefix('^')
        .and_then(|inside| inside.strip_suffix('$'))
        .unwrap_or_else(|| {
            panic!("the modelled pattern {model_pattern:?} must wrap the whole value")
        });
    match quoting {
        Quoting::AsDeclared => model_pattern,
        Quoting::WithoutTheWholeValuePair => body,
    }
}

/// The whole message a `@pattern` violation must answer with.
fn expected_message(value: &str, path: &str, model_pattern: &str, quoting: Quoting) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{path}' failed to satisfy \
         constraint: Member must satisfy regular expression pattern: {}",
        published_expression(model_pattern, quoting)
    )
}

/// `arn:aws:events:<region>:<account>:event-bus/<name>` — an ARN of the shape under test, in
/// the form the expression admits.
fn event_bus_arn(name: &str) -> String {
    format!(
        "arn:aws:events:{REGION}:{}:event-bus/{name}",
        engine::emulator_account_id()
    )
}

/// An event-bus ARN whose `event-bus` segment runs into the bus name, so the resource part
/// carries no `/` separator at all.
fn event_bus_arn_without_a_separator(name: &str) -> String {
    format!(
        "arn:aws:events:{REGION}:{}:event-bus{name}",
        engine::emulator_account_id()
    )
}

/// The members of a replay start other than the one a row is about, so a row violates the one
/// member it names and nothing else.
fn replay_members(destination_bus: &str) -> Value {
    json!({
        "ReplayName": "a-replay",
        "EventStartTime": 1_700_000_000,
        "EventEndTime": 1_700_003_600,
        "Destination": { "Arn": event_bus_arn(destination_bus) },
    })
}

/// RULE: every member targeting the ARN shape is refused quoting that shape's expression as
/// the model declares it, and a member targeting a shape published without the whole-value
/// pair keeps being quoted without it.
#[tokio::test]
async fn an_arn_members_pattern_clause_quotes_the_expression_as_declared() {
    let router = emulator();

    let run_together = event_bus_arn_without_a_separator("some-bus");
    let another_service = format!("arn:aws:sqs:{REGION}:000000000000:a-queue");
    let no_arn_at_all = "event-bus/default".to_string();
    let empty_resource = format!(
        "arn:aws:events:{REGION}:{}:event-bus/",
        engine::emulator_account_id()
    );

    let mut start_replay = replay_members("default");
    start_replay["EventSourceArn"] = json!(run_together.clone());

    // (case, operation, request, the rejected value, the member path, the modelled
    // expression, the form this service publishes it in)
    let rows: Vec<(&str, &str, Value, String, &str, &str, Quoting)> = vec![
        (
            "an archive listing's EventSourceArn, its resource part carrying no separator",
            "ListArchives",
            json!({ "EventSourceArn": run_together.clone() }),
            run_together.clone(),
            "eventSourceArn",
            EVENT_BUS_ARN_PATTERN,
            Quoting::AsDeclared,
        ),
        (
            "an archive create's EventSourceArn, an ARN of another service",
            "CreateArchive",
            json!({ "ArchiveName": "an-archive", "EventSourceArn": another_service.clone() }),
            another_service.clone(),
            "eventSourceArn",
            EVENT_BUS_ARN_PATTERN,
            Quoting::AsDeclared,
        ),
        (
            "a replay listing's EventSourceArn, text that is no ARN at all",
            "ListReplays",
            json!({ "EventSourceArn": no_arn_at_all.clone() }),
            no_arn_at_all.clone(),
            "eventSourceArn",
            EVENT_BUS_ARN_PATTERN,
            Quoting::AsDeclared,
        ),
        (
            "an archive listing's EventSourceArn, an empty resource part",
            "ListArchives",
            json!({ "EventSourceArn": empty_resource.clone() }),
            empty_resource.clone(),
            "eventSourceArn",
            EVENT_BUS_ARN_PATTERN,
            Quoting::AsDeclared,
        ),
        (
            "a replay start's EventSourceArn, its resource part carrying no separator",
            "StartReplay",
            start_replay.clone(),
            run_together.clone(),
            "eventSourceArn",
            EVENT_BUS_ARN_PATTERN,
            Quoting::AsDeclared,
        ),
        // The control: a shape this service publishes WITHOUT the whole-value pair is still
        // quoted without it, in the very operations the rows above are made against.
        (
            "an archive listing's NamePrefix, a shape published without the pair",
            "ListArchives",
            json!({ "NamePrefix": "not an archive name!" }),
            "not an archive name!".to_string(),
            "namePrefix",
            ARCHIVE_NAME_PATTERN,
            Quoting::WithoutTheWholeValuePair,
        ),
        (
            "a replay listing's NamePrefix, a shape published without the pair",
            "ListReplays",
            json!({ "NamePrefix": "not a replay name!" }),
            "not a replay name!".to_string(),
            "namePrefix",
            REPLAY_NAME_PATTERN,
            Quoting::WithoutTheWholeValuePair,
        ),
    ];

    for (case, operation, request, value, path, pattern, quoting) in &rows {
        let (status, refused) = events(&router, operation, request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} {refused}"
        );
        let code = error_code(&refused);
        assert_eq!(
            code, VALIDATION_EXCEPTION,
            "case {case:?}: expected {VALIDATION_EXCEPTION}, got {code:?} in {refused}"
        );
        let expected = expected_message(value, path, pattern, *quoting);
        let actual = message(&refused);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }

    // An ARN the same expression ADMITS is accepted: the clause is about how the expression is
    // quoted, not about refusing every ARN-valued member.
    let (status, created) = events(
        &router,
        "CreateArchive",
        &json!({ "ArchiveName": "an-archive", "EventSourceArn": event_bus_arn("default") }),
    )
    .await;
    assert_eq!(
        status, 200,
        "an acceptable event-bus ARN answered {status} {created}"
    );
}
