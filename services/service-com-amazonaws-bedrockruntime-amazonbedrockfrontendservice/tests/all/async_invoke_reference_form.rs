// SPDX-License-Identifier: CC0-1.0

//! How the async-invoke surfaces word a REFERENCE they cannot serve, end to end over the
//! router.
//!
//! Two rules, one per surface, both about the words a refusal carries:
//!
//! * **an `invocationArn` outside the form its member publishes (`InvocationArn`:
//!   `@pattern ^arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:async-invoke/[a-z0-9]{12}$`,
//!   `@length 1..2048`, `smithy_query(query="shape",shape="InvocationArn")`) names no
//!   invocation this endpoint reports on, so it is refused with the service's fixed
//!   invalid-ARN sentence BEFORE any record is looked up** — the not-found sentence is
//!   what a reference this endpoint can read earns, and the two cannot be swapped;
//! * **a `statusEquals` outside the modelled enum is refused with the per-member
//!   constraint envelope whose value set is quoted in the order this service lists those
//!   statuses in** (`state::ASYNC_INVOKE_STATUS_ORDER`), which is not the order the model
//!   declares them in.
//!
//! The rows span what each rule generalises over: for the ARN, WHICH field of the form
//! the value breaks (the partition, the separator between the resource type and the id,
//! the published length) and how far it is from a readable one, with a readable reference
//! and a round trip through a minted one beside them; for the filter, several values
//! outside the set, including one differing from a member of it only in case.

use serde_json::json;
use service_com_amazonaws_bedrockruntime_amazonbedrockfrontendservice::state;

use crate::bedrock_runtime_inference::{emulator, encode_path, get, post_json};

/// The account every ARN this emulator mints names.
const OWN_ACCOUNT: &str = "000000000000";

/// The Region the harness's own credential scope names, which is the Region every
/// request below is served in.
const REGION: &str = "us-east-1";

/// `value` percent-encoded for the query string it is carried in: everything outside the
/// unreserved set is escaped, as an SDK escapes a query value.
fn encode_query(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.as_bytes() {
        let character = char::from(*byte);
        if character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.' | '~') {
            encoded.push(character);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// The message a refusal carries, under either spelling the error shapes of this service
/// name it with.
fn message_of(call: &crate::bedrock_runtime_inference::Call) -> String {
    let body = call.json();
    body["message"]
        .as_str()
        .or_else(|| body["Message"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// RULE: an `invocationArn` outside the form the model publishes names no invocation this
/// endpoint reports on, so `GetAsyncInvoke` refuses it with the fixed invalid-ARN sentence
/// before it looks for a record; a reference inside that form, of this Region and this
/// account, reaches the lookup and earns the not-found sentence instead.
#[tokio::test]
async fn an_invocation_arn_outside_the_published_form_is_refused_before_the_lookup() {
    let router = emulator();
    let readable = format!("arn:aws:bedrock:{REGION}:{OWN_ACCOUNT}:async-invoke/abcdef123456");
    // A value at the published length maximum whose padding sits in the one field of the
    // form that is otherwise unbounded: the partition.
    let padded_partition = {
        let tail = format!(":bedrock:{REGION}:{OWN_ACCOUNT}:async-invoke/abcdef123456");
        let padding = state::MAX_RESOURCE_ARN_LENGTH - "arn:aws-".len() - tail.len();
        format!("arn:aws-{}{tail}", "p".repeat(padding))
    };
    assert_eq!(
        padded_partition.chars().count(),
        state::MAX_RESOURCE_ARN_LENGTH,
        "the padded case is meant to sit exactly at the published length, got {}",
        padded_partition.chars().count()
    );

    // (case, the invocationArn, the sentence the refusal has to carry)
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "a reference of this Region and account, naming no invocation",
            readable,
            state::ASYNC_INVOKE_NOT_FOUND_MESSAGE,
        ),
        (
            "another AWS partition",
            format!("arn:aws-cn:bedrock:{REGION}:{OWN_ACCOUNT}:async-invoke/abcdef123456"),
            state::INVALID_ASYNC_INVOKE_ARN_MESSAGE,
        ),
        (
            "a partition padded to the published length",
            padded_partition,
            state::INVALID_ASYNC_INVOKE_ARN_MESSAGE,
        ),
        (
            "the resource type and the id separated by a colon",
            format!("arn:aws:bedrock:{REGION}:{OWN_ACCOUNT}:async-invoke:abcdef123456"),
            state::INVALID_ASYNC_INVOKE_ARN_MESSAGE,
        ),
        (
            "one character past the published length",
            format!(
                "arn:aws:bedrock:{REGION}:{OWN_ACCOUNT}:async-invoke/{}",
                "a".repeat(state::MAX_RESOURCE_ARN_LENGTH)
            ),
            state::INVALID_ASYNC_INVOKE_ARN_MESSAGE,
        ),
        (
            "no ARN at all",
            "abcdef123456".to_string(),
            state::INVALID_ASYNC_INVOKE_ARN_MESSAGE,
        ),
    ];

    for (case, invocation_arn, expected) in rows {
        let call = get(
            &router,
            &format!("/async-invoke/{}", encode_path(&invocation_arn)),
        )
        .await;
        assert_eq!(
            call.status,
            400,
            "case {case:?}: expected HTTP 400, got {} / {}",
            call.status,
            String::from_utf8_lossy(&call.body)
        );
        assert_eq!(
            call.error_code(),
            "ValidationException",
            "case {case:?}: expected the refusal to name ValidationException, got {:?}",
            call.error_code()
        );
        assert_eq!(
            message_of(&call),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            message_of(&call)
        );
    }
}

/// RULE (the readable half of the same one): a reference this endpoint MINTED is read
/// back by the very surface that refuses the forms above, so the stricter reading refuses
/// nothing the service itself hands out.
#[tokio::test]
async fn an_invocation_arn_this_service_minted_is_read_back() {
    let router = emulator();
    let submitted = post_json(
        &router,
        "/async-invoke",
        &json!({
            "modelId": "luma.ray-v2:0",
            "modelInput": { "prompt": "a kite over the sea" },
            "outputDataConfig": { "s3OutputDataConfig": { "s3Uri": "s3://bucket/async-out" } },
        }),
    )
    .await;
    assert_eq!(
        submitted.status,
        200,
        "expected the submission to be accepted, got {} / {}",
        submitted.status,
        String::from_utf8_lossy(&submitted.body)
    );
    let invocation_arn = submitted.json()["invocationArn"]
        .as_str()
        .expect("the minted invocation ARN")
        .to_string();

    let read = get(
        &router,
        &format!("/async-invoke/{}", encode_path(&invocation_arn)),
    )
    .await;
    assert_eq!(
        read.status,
        200,
        "case {invocation_arn:?}: expected the minted reference to resolve, got {} / {}",
        read.status,
        String::from_utf8_lossy(&read.body)
    );
    assert_eq!(
        read.json()["invocationArn"].as_str(),
        Some(invocation_arn.as_str()),
        "case {invocation_arn:?}: expected the record of the reference asked about, got {}",
        read.json()
    );
}

/// RULE: a `statusEquals` outside the modelled enum is refused with the per-member
/// constraint envelope, whose value set is quoted in the order this service lists the
/// statuses in — the membership stays the model's, the order is the service's.
#[tokio::test]
async fn a_status_filter_outside_the_enum_quotes_the_set_in_the_services_order() {
    let router = emulator();
    // The membership is the model's own
    // (`smithy_query(query="shape",shape="AsyncInvokeStatus")`, as the generated
    // `ASYNC_INVOKE_STATUS_VALUES` carries it), so a value the model adds or drops cannot
    // go unreported by this suite.
    let mut declared: Vec<&str> =
        service_com_amazonaws_bedrockruntime_amazonbedrockfrontendservice::ops::types::ASYNC_INVOKE_STATUS_VALUES
            .to_vec();
    declared.sort_unstable();
    let mut ordered: Vec<&str> = state::ASYNC_INVOKE_STATUS_ORDER.to_vec();
    ordered.sort_unstable();
    assert_eq!(
        ordered, declared,
        "expected the order this service quotes to carry exactly the modelled values, got \
         {ordered:?} against {declared:?}"
    );

    let set = state::ASYNC_INVOKE_STATUS_ORDER.join(", ");
    // (case, the statusEquals as the caller spells it)
    for (case, value) in [
        ("a status no model declares", "Stopped"),
        ("another one", "Cancelled"),
        ("a member of the set in another case", "completed"),
        ("a member of the set with a trailing space", "Failed "),
        ("the empty value", ""),
    ] {
        let call = get(
            &router,
            &format!("/async-invoke?statusEquals={}", encode_query(value)),
        )
        .await;
        assert_eq!(
            call.status,
            400,
            "case {case:?}: expected HTTP 400, got {} / {}",
            call.status,
            String::from_utf8_lossy(&call.body)
        );
        let expected = format!(
            "1 validation error detected: Value '{value}' at 'statusEquals' failed to satisfy \
             constraint: Member must satisfy enum value set: [{set}]"
        );
        assert_eq!(
            message_of(&call),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            message_of(&call)
        );
    }
}
