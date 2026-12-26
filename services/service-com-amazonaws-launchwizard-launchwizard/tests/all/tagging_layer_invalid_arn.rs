// SPDX-License-Identifier: CC0-1.0

//! Cover for the error IDENTITY a resource-tagging call gets when its `resourceArn`
//! cannot be parsed as a resource of this service at all, driven over HTTP through the
//! same router the production emulator serves with.
//!
//! The rule under test: the three resource-tagging operations are served by the shared
//! tagging layer in front of this service, and that layer READS the `resourceArn` before
//! anything is looked up — so an ARN it cannot parse is refused in its OWN vocabulary,
//! HTTP 400 with the wire code `BadRequestException` and the fixed sentence `Invalid
//! input resource arn`, rather than through the modelled input error this service's own
//! validation uses. That code is DISTINCT from the `NotFoundException` the same layer
//! answers an ARN that parses but resolves nothing with (`tagging_layer_not_found`), and
//! from the modelled `ValidationException` a tag map or tag-key list the service cannot
//! use is still refused under. The message names no kind of resource and echoes nothing
//! the caller sent.
//!
//! Every assertion runs over a TABLE whose rows differ along what the rule generalises
//! over: the operation making the call (all three tagging APIs, each with its own HTTP
//! method and protocol binding), WHICH field of the ARN is unusable (the scheme, the
//! field count, the service, the resource type, the partition, the region, the account,
//! the form of the deployment id), and the payload the call carries beside the ARN (one
//! tag, a tag set the model admits, a set far past its ceiling, and a key the model
//! itself would refuse). Nothing about the row may change the identity of the answer,
//! because the ARN is read first.

use crate::deployment_lifecycle::ACCOUNT;
use crate::deployment_update::error_message;
use crate::harness::{Harness, Reply, REGION};
use crate::resource_tagging::{deployment_arn, deployment_to_tag, listed_tags, tags_path};
use crate::tagging_layer_not_found::{
    absent_deployment_ids, call, NOT_FOUND, NOT_FOUND_STATUS, TAGGING_OPERATIONS,
};
use serde_json::json;

/// The wire code the shared tagging layer answers an ARN it cannot parse with, which this
/// service's model declares no shape for — written out here rather than imported from the
/// crate, so an assertion cannot agree with a constant that is wrong.
pub(crate) const BAD_REQUEST: &str = "BadRequestException";

/// The status that answer carries.
pub(crate) const BAD_REQUEST_STATUS: u16 = 400;

/// And the whole sentence it states.
pub(crate) const BAD_REQUEST_MESSAGE: &str = "Invalid input resource arn";

/// The modelled error the SERVICE refuses a tag map or tag-key list it cannot use with
/// (`smithy_query(query="shape",shape="ValidationException")`: `errorKind: client`,
/// `httpError: 400`), which the ARN refusal above must not be collapsed into.
const VALIDATION: &str = "ValidationException";

/// `resourceArn`s that cannot name a Launch Wizard deployment, each labelled by what is
/// unusable about it. `live` is a deployment id that EXISTS, so most rows differ from a
/// usable ARN in nothing but the one field named — the refusal is therefore about that
/// field and not about the store.
fn unparseable_arns(live: &str) -> Vec<(String, String)> {
    vec![
        ("not an ARN at all".to_string(), live.to_string()),
        (
            "no arn scheme".to_string(),
            format!("urn:aws:launchwizard:{REGION}:{ACCOUNT}:deployment/{live}"),
        ),
        (
            "too few ARN fields".to_string(),
            format!("arn:aws:launchwizard:{REGION}:deployment/{live}"),
        ),
        (
            "another service's ARN".to_string(),
            format!("arn:aws:ec2:{REGION}:{ACCOUNT}:deployment/{live}"),
        ),
        (
            "another resource type".to_string(),
            format!("arn:aws:launchwizard:{REGION}:{ACCOUNT}:workload/{live}"),
        ),
        (
            "no resource type".to_string(),
            format!("arn:aws:launchwizard:{REGION}:{ACCOUNT}:{live}"),
        ),
        (
            "an empty partition".to_string(),
            format!("arn::launchwizard:{REGION}:{ACCOUNT}:deployment/{live}"),
        ),
        (
            "an empty region".to_string(),
            format!("arn:aws:launchwizard::{ACCOUNT}:deployment/{live}"),
        ),
        (
            "an empty account".to_string(),
            format!("arn:aws:launchwizard:{REGION}::deployment/{live}"),
        ),
        (
            "a deployment id in no deployment-id form".to_string(),
            deployment_arn("sim2real0000000nosuch"),
        ),
        (
            "a deployment id with a UUID's digits but not its layout".to_string(),
            deployment_arn("7c6b5a4938214f0e9d1c2b3a4958677f"),
        ),
        ("an empty deployment id".to_string(), deployment_arn("")),
    ]
}

/// The payloads a call carries beside the ARN, each labelled: one tag, a set well inside
/// the modelled `Tags` bound, a set one entry PAST it, and a key the model itself would
/// refuse (from `smithy_query(query="shape", shape="Tags,TagKey")`: `Tags` is
/// `@length(min: 1, max: 200)` and `TagKey` is `@length(min: 1, max: 128)` with
/// `@pattern("^[a-zA-Z0-9 _.:/=+@-]+$")`). None of them may change the answer, because
/// the ARN is read before the payload is judged.
fn payloads() -> Vec<(&'static str, Vec<(String, String)>)> {
    vec![
        ("one tag", vec![("Owner".to_string(), "team".to_string())]),
        (
            "a set inside the modelled ceiling",
            (0..8)
                .map(|index| (format!("Key{index}"), format!("value{index}")))
                .collect(),
        ),
        (
            "a set one entry past the modelled ceiling",
            (0..201)
                .map(|index| (format!("Key{index}"), format!("value{index}")))
                .collect(),
        ),
        (
            "a key outside its modelled pattern",
            vec![("no\u{a3}good".to_string(), "v".to_string())],
        ),
    ]
}

/// Require `reply` to be the tagging layer's own malformed-ARN refusal: its wire code,
/// its status and its fixed sentence, with nothing the caller sent echoed back.
pub(crate) fn assert_bad_request(case: &str, reply: &Reply, probe: &str) {
    let actual = error_message(&reply.body);
    assert_eq!(
        (reply.status, reply.error_code.as_deref(), actual.as_str()),
        (BAD_REQUEST_STATUS, Some(BAD_REQUEST), BAD_REQUEST_MESSAGE),
        "case {case:?}: expected HTTP {BAD_REQUEST_STATUS} {BAD_REQUEST} \
         {BAD_REQUEST_MESSAGE:?}, got {} {:?} with body {}",
        reply.status,
        reply.error_code,
        reply.body
    );
    assert!(
        probe.is_empty() || !actual.contains(probe),
        "case {case:?}: the message must not render the requested identifier {probe:?}, \
         got {actual:?}"
    );
}

#[tokio::test]
async fn every_tagging_operation_answers_the_tagging_layers_bad_request() {
    let harness = Harness::new();
    // A deployment exists throughout, so a refusal below is about the ARN that was sent
    // and not about an empty store.
    let live = deployment_to_tag(&harness, "invalid-arn-neighbour").await;

    for (reason, arn) in unparseable_arns(&live) {
        for operation in TAGGING_OPERATIONS {
            for (payload_label, payload) in payloads() {
                let case = format!("{operation} with {reason} and {payload_label}");
                let reply = call(&harness, operation, &arn, &payload).await;
                assert_bad_request(&case, &reply, &live);
            }
        }
    }

    // The deployment that does exist is still served by all three operations, so this is
    // the answer to an ARN that cannot be parsed and not to every call.
    let arn = deployment_arn(&live);
    for operation in TAGGING_OPERATIONS {
        let payload = vec![("Owner".to_string(), "team".to_string())];
        let reply = call(&harness, operation, &arn, &payload).await;
        assert_eq!(
            reply.status, 200,
            "case {operation:?}: the deployment that exists must still be served, got {} \
             with body {}",
            reply.status, reply.body
        );
    }
}

#[tokio::test]
async fn the_three_tagging_refusals_carry_three_different_codes() {
    let harness = Harness::new();
    let live = deployment_to_tag(&harness, "invalid-arn-contrast").await;
    let unparseable = format!("arn:aws:launchwizard:{REGION}:{ACCOUNT}:workload/{live}");
    let payload = vec![("Owner".to_string(), "team".to_string())];
    let before = listed_tags(&harness, "before the refusals", &deployment_arn(&live)).await;
    let (label, absent) = absent_deployment_ids()
        .into_iter()
        .next()
        .expect("the absent-id table names at least one id");

    for operation in TAGGING_OPERATIONS {
        // 1. The ARN cannot be parsed: the tagging layer's malformed-ARN refusal.
        let case = format!("{operation} on an unparseable ARN");
        let malformed = call(&harness, operation, &unparseable, &payload).await;
        assert_bad_request(&case, &malformed, &live);

        // 2. The ARN parses but names no resource: the same layer's not-found refusal,
        //    which is a DIFFERENT code at a different status — the distinction a client
        //    telling a programming error from a missing resource branches on.
        let absent_reply =
            call(&harness, operation, &deployment_arn(&absent), &payload).await;
        let absent_case = format!("{operation} on {label}");
        assert_eq!(
            (absent_reply.status, absent_reply.error_code.as_deref()),
            (NOT_FOUND_STATUS, Some(NOT_FOUND)),
            "case {absent_case:?}: expected HTTP {NOT_FOUND_STATUS} {NOT_FOUND}, got {} {:?} \
             with body {}",
            absent_reply.status,
            absent_reply.error_code,
            absent_reply.body
        );
        assert_ne!(
            malformed.error_code.as_deref(),
            absent_reply.error_code.as_deref(),
            "case {case:?}: an unparseable ARN and an absent resource must not answer the \
             same code, got {:?} for both",
            malformed.error_code
        );
    }

    // 3. For the resource that EXISTS, a tag map the service cannot use is still the
    //    modelled input error — so the layer's two codes replaced neither it nor each
    //    other.
    let long_key = "k".repeat(129);
    for (case, tags) in [
        ("an empty tag map", json!({})),
        ("a key past its modelled length bound", json!({ long_key: "v" })),
    ] {
        let reply = harness
            .send(
                "POST",
                &tags_path(&deployment_arn(&live)),
                Some(&json!({ "tags": tags })),
            )
            .await;
        assert_eq!(
            (reply.status, reply.error_code.as_deref()),
            (400, Some(VALIDATION)),
            "case {case:?}: expected HTTP 400 {VALIDATION}, got {} {:?} with body {}",
            reply.status,
            reply.error_code,
            reply.body
        );
        let message = error_message(&reply.body);
        assert_ne!(
            message, BAD_REQUEST_MESSAGE,
            "case {case:?}: a usable ARN must not be refused as an ARN, got {message:?}"
        );
    }

    // And none of the refusals above wrote anything: the live deployment still carries
    // exactly the tags it carried before them.
    let after = listed_tags(&harness, "after the refusals", &deployment_arn(&live)).await;
    assert_eq!(
        after, before,
        "a refused tagging call must not write: expected {before:?}, got {after:?}"
    );
}
