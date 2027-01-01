// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH MEMBERS a `RedrivePolicy` document may carry, driven over the
//! wire (`POST /` with `X-Amz-Target: AmazonSQS.<Operation>`) through the shared harness in
//! [`super::support`].
//!
//! The rule under test: **a `RedrivePolicy` carries the two members the attribute's own
//! documentation defines and no others, so a document naming any further member is refused
//! HTTP 400 `InvalidParameterValue` — quoting the document as submitted and stating the
//! members the attribute supports — and the write leaves nothing behind.** A redrive setting
//! the attribute does not have configures nothing: a typo'd key (`retryLimit` for
//! `maxReceiveCount`) kept silently leaves the queue with no working redrive at all and
//! nothing in the API to reveal it, so the write is refused instead of stored.
//!
//! The rows span what the rule generalises over: WHERE the unsupported member sits (before
//! the documented pair, between them, after them, several at once), WHAT it carries (a
//! number, a string, a nested object, a list, a null), whether it is a near miss of a
//! documented member (a case variant, a plural, a trailing space) and whether the documented
//! pair is complete beside it — each driven through BOTH calls that can leave a queue carrying
//! the attribute, and each checked against the queue the refused call must not have left
//! behind (`CreateQueue`) or changed (`SetQueueAttributes`).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::support::{
    all_attributes, call, create, create_ok, emulator, error_code, expected_arn, message_of, ok,
};

/// The two members the attribute documents, in the order its documentation lists them:
/// `maxReceiveCount` ("the number of times a message is delivered to the source queue before
/// being moved to the dead-letter queue") and `deadLetterTargetArn` ("the Amazon Resource Name
/// (ARN) of the dead-letter queue to which Amazon SQS moves messages after the value of
/// maxReceiveCount is exceeded") — from
/// `smithy_query(query="doc", shape="SetQueueAttributesRequest", member="Attributes",
/// model_path="services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json")`.
/// Spelled out here rather than imported, so a wrong constant in the service cannot make a row
/// pass.
const SUPPORTED_MEMBERS: &str = "[maxReceiveCount, deadLetterTargetArn]";

/// The refusal class and status a parameter value this service will not take carries.
const REFUSED: (u16, &str) = (400, "InvalidParameterValue");

/// The dead-letter queue every row's policy names, so no row is refused for naming a target
/// that is not there.
const DEAD_LETTER: &str = "supported-members-dlq";

/// How Amazon SQS words the refusal of a `RedrivePolicy` carrying a member the attribute does
/// not have: the template every refused parameter value rides in, with the document as
/// submitted and the `Reason:` clause listing the members the attribute supports.
fn unsupported_member_message(policy: &str) -> String {
    format!(
        "Value {policy} for parameter RedrivePolicy is invalid. Reason: Only following \
         attributes are supported: {SUPPORTED_MEMBERS}."
    )
}

/// The documented pair, as a row writes it beside whatever it is testing.
fn documented_pair() -> Vec<(String, Value)> {
    vec![
        (
            "deadLetterTargetArn".to_string(),
            json!(expected_arn(DEAD_LETTER)),
        ),
        ("maxReceiveCount".to_string(), json!(3)),
    ]
}

/// One row: a `RedrivePolicy` document written out member by member, in the order the row
/// writes them, and whether the attribute has every member it names.
struct Row {
    /// What the row is about, for the assertion messages.
    case: &'static str,
    /// The members the document carries, in order.
    members: fn() -> Vec<(String, Value)>,
    /// Whether the write is accepted: `true` only where every member is one the attribute
    /// documents.
    accepted: bool,
}

/// Every row of the table.
const ROWS: &[Row] = &[
    Row {
        case: "the documented pair alone",
        members: documented_pair,
        accepted: true,
    },
    Row {
        case: "a further member after the pair, carrying a number",
        members: || with_member("retryLimit", json!(3), After::Pair),
        accepted: false,
    },
    Row {
        case: "a further member before the pair",
        members: || with_member("retryLimit", json!(3), After::Nothing),
        accepted: false,
    },
    Row {
        case: "a further member between the two documented ones",
        members: || with_member("retryLimit", json!(3), After::FirstOfThePair),
        accepted: false,
    },
    Row {
        case: "a further member carrying a string",
        members: || with_member("deadLetterTargetQueue", json!("some-queue"), After::Pair),
        accepted: false,
    },
    Row {
        case: "a further member carrying a nested object",
        members: || with_member("redriveSettings", json!({"enabled": true}), After::Pair),
        accepted: false,
    },
    Row {
        case: "a further member carrying a list",
        members: || with_member("targets", json!(["a", "b"]), After::Pair),
        accepted: false,
    },
    Row {
        case: "a further member carrying a null",
        members: || with_member("maxReceives", Value::Null, After::Pair),
        accepted: false,
    },
    Row {
        case: "a case variant of a documented member, beside the pair",
        members: || with_member("MaxReceiveCount", json!(3), After::Pair),
        accepted: false,
    },
    Row {
        case: "a pluralised documented member, beside the pair",
        members: || with_member("deadLetterTargetArns", json!("arn"), After::Pair),
        accepted: false,
    },
    Row {
        case: "a documented member with a trailing space in its name",
        members: || with_member("maxReceiveCount ", json!(3), After::Pair),
        accepted: false,
    },
    Row {
        case: "two further members at once",
        members: || {
            let mut members = documented_pair();
            members.push(("retryLimit".to_string(), json!(3)));
            members.push(("backoffSeconds".to_string(), json!(30)));
            members
        },
        accepted: false,
    },
    Row {
        case: "a further member and no documented member at all",
        members: || vec![("retryLimit".to_string(), json!(3))],
        accepted: false,
    },
];

/// Where a row writes its further member, relative to the documented pair.
enum After {
    /// Before every documented member.
    Nothing,
    /// Between the two documented members.
    FirstOfThePair,
    /// After both of them.
    Pair,
}

/// The documented pair with `member` written in at `position`.
fn with_member(member: &str, value: Value, position: After) -> Vec<(String, Value)> {
    let pair = documented_pair();
    let entry = (member.to_string(), value);
    match position {
        After::Nothing => std::iter::once(entry).chain(pair).collect(),
        After::FirstOfThePair => {
            let mut members = vec![pair[0].clone(), entry];
            members.push(pair[1].clone());
            members
        }
        After::Pair => {
            let mut members = pair;
            members.push(entry);
            members
        }
    }
}

/// The document a row submits, written in the row's own member order — the JSON text a client
/// sends, which is what the refusal quotes back.
fn document(members: &[(String, Value)]) -> String {
    let written: Vec<String> = members
        .iter()
        .map(|(member, value)| format!("{}:{value}", json!(member)))
        .collect();
    format!("{{{}}}", written.join(","))
}

/// A `CreateQueue` carrying a `RedrivePolicy` the attribute cannot hold is refused, and the
/// queue it would have created does not exist afterwards.
#[tokio::test]
async fn a_create_takes_only_the_members_the_redrive_policy_documents() {
    let router = emulator();
    let _ = create_ok(&router, DEAD_LETTER, &json!({})).await;

    for (index, row) in ROWS.iter().enumerate() {
        let policy = document(&(row.members)());
        let name = format!("supported-members-create-{index}");
        let (status, answer) = create(
            &router,
            &name,
            &json!({"RedrivePolicy": policy.clone()}),
        )
        .await;
        if row.accepted {
            assert_eq!(
                status, 200,
                "case {}: expected the create to be served, got {status} with {answer}",
                row.case
            );
            let url = answer["QueueUrl"].as_str().unwrap_or_default().to_string();
            let reported = all_attributes(&router, &url).await;
            assert!(
                reported.contains_key("RedrivePolicy"),
                "case {}: the created queue must carry the policy, got {reported:?}",
                row.case
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&answer).as_str(), message_of(&answer)),
            (REFUSED.0, REFUSED.1, unsupported_member_message(&policy)),
            "case {} ({policy}): expected the unsupported-member refusal, got {status} with \
             {answer}",
            row.case
        );
        // Nothing was written: the name resolves to no queue at all.
        let (status, answer) = call(&router, "GetQueueUrl", &json!({"QueueName": &name})).await;
        assert_eq!(
            (status, error_code(&answer).as_str()),
            (400, "QueueDoesNotExist"),
            "case {}: a refused create must leave no queue behind, got {status} with {answer}",
            row.case
        );
        assert_eq!(
            message_of(&answer),
            "The specified queue does not exist.",
            "case {}: expected the sentence for a queue that is not there, got {answer}",
            row.case
        );
    }
}

/// The same rule on the other call that can leave a queue carrying the attribute: a refused
/// `SetQueueAttributes` leaves the queue with the policy it already had.
#[tokio::test]
async fn a_write_takes_only_the_members_the_redrive_policy_documents() {
    let router = emulator();
    let _ = create_ok(&router, DEAD_LETTER, &json!({})).await;

    for (index, row) in ROWS.iter().enumerate() {
        let policy = document(&(row.members)());
        let url = create_ok(
            &router,
            &format!("supported-members-write-{index}"),
            &json!({}),
        )
        .await;
        // The policy the queue already carries, so a refused write is observable as the
        // value that stayed.
        let held = document(&documented_pair());
        let _ = ok(
            &router,
            "SetQueueAttributes",
            json!({"QueueUrl": &url, "Attributes": {"RedrivePolicy": &held}}),
        )
        .await;
        let before = stored_policy(&router, &url).await;
        assert!(
            before.is_some(),
            "case {}: the queue must carry the policy the write is judged against",
            row.case
        );

        let (status, answer) = call(
            &router,
            "SetQueueAttributes",
            &json!({"QueueUrl": &url, "Attributes": {"RedrivePolicy": policy.clone()}}),
        )
        .await;
        if row.accepted {
            assert_eq!(
                status, 200,
                "case {}: expected the write to be served, got {status} with {answer}",
                row.case
            );
        } else {
            assert_eq!(
                (status, error_code(&answer).as_str(), message_of(&answer)),
                (REFUSED.0, REFUSED.1, unsupported_member_message(&policy)),
                "case {} ({policy}): expected the unsupported-member refusal, got {status} \
                 with {answer}",
                row.case
            );
        }
        assert_eq!(
            stored_policy(&router, &url).await,
            before,
            "case {}: the queue must still carry the policy it had",
            row.case
        );
    }
}

/// The `RedrivePolicy` the queue at `url` carries, or `None` when it carries none.
async fn stored_policy(router: &MultiServiceRouter, url: &str) -> Option<String> {
    all_attributes(router, url).await.get("RedrivePolicy").cloned()
}
