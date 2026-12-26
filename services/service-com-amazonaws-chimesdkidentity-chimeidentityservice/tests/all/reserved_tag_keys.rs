// SPDX-License-Identifier: CC0-1.0

//! The reserved tag-key namespace on the family's shared tagging routes, which THIS service
//! serves for every Chime resource when a request names no family endpoint host, end to end
//! over HTTP.
//!
//! The RULE under test, one level above the recorded case (one key, one call):
//!
//! > The `aws:` tag-key namespace belongs to the tags the platform itself sets, so a
//! > `TagResource` call asking for a key in it is refused `400 BadRequestException` with the
//! > message "Caller is an end user and not allowed to mutate system tags" — as a WHOLE, before
//! > anything is written, so an ordinary key sent in the same list is not applied either. The
//! > namespace is where a key BEGINS and is matched without regard to case, so a key that
//! > merely carries the prefix further along is an ordinary key and is stored.
//!
//! The table spans what the rule generalises over: the CASING of the prefix, the prefix alone,
//! where in the key it sits, where in the `Tags` list the reserved entry sits beside ordinary
//! ones, and which resource of this service is addressed.
//!
//! The harness is the lifecycle suite's ([`crate::app_instance_lifecycle`]), so every assertion
//! here is about the emulator's HTTP behaviour rather than an internal helper.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_common::chime_tags::SYSTEM_TAG_MUTATION_REFUSED;

use crate::app_instance_lifecycle::{uri_encode, Emulator};

/// The wire error-shape name restJson1 resolves from `x-amzn-errortype`, and the `ErrorCode`
/// value that shape carries in its body `Code` member. Source:
/// `smithy_query(query="shape",shape="ErrorCode")`.
const BAD_REQUEST_EXCEPTION: &str = "BadRequestException";
const ERROR_CODE_BAD_REQUEST: &str = "BadRequest";

/// `POST /tags?operation=tag-resource` with `pairs`, answered with the status, the wire error
/// shape and the body.
async fn tag(
    emulator: &Emulator,
    arn: &str,
    pairs: &[(&str, &str)],
) -> (u16, String, Value) {
    let tags: Vec<Value> = pairs
        .iter()
        .map(|(key, value)| json!({ "Key": key, "Value": value }))
        .collect();
    let (status, headers, body) = emulator
        .call_with_headers(
            "POST",
            "/tags?operation=tag-resource",
            Some(json!({ "ResourceARN": arn, "Tags": tags })),
        )
        .await;
    let error_shape = headers
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    (status, error_shape, body)
}

/// The tags `ListTagsForResource` reports for `arn`.
async fn tags_of(emulator: &Emulator, arn: &str) -> BTreeMap<String, String> {
    let (status, body) = emulator
        .call("GET", &format!("/tags?arn={}", uri_encode(arn)), None)
        .await;
    assert_eq!(
        status, 200,
        "ListTagsForResource({arn}) must serve, got {status} with {body}"
    );
    body["Tags"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| {
                    Some((
                        entry["Key"].as_str()?.to_string(),
                        entry["Value"].as_str()?.to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The `Tags` lists a tagging call is refused for: a reserved key alone, and beside ordinary
/// ones on either side of it, over the spellings of the prefix.
fn refused_lists() -> Vec<(String, Vec<(&'static str, &'static str)>)> {
    let reserved: &[&str] = &["aws:costcenter", "AWS:costcenter", "aWs:costcenter", "aws:"];
    let mut rows = Vec::new();
    for key in reserved {
        rows.push((format!("{key:?} alone"), vec![(*key, "x")]));
        rows.push((
            format!("{key:?} after an ordinary key"),
            vec![("team", "identity"), (*key, "x")],
        ));
        rows.push((
            format!("{key:?} before an ordinary key"),
            vec![(*key, "x"), ("team", "identity")],
        ));
    }
    rows
}

/// RULE: a tagging call naming a key in the reserved namespace is refused as a whole and
/// changes nothing, on every resource this service resolves.
#[tokio::test]
async fn a_tagging_call_naming_a_reserved_key_writes_nothing() {
    let emulator = Emulator::new();
    let app_instance = emulator.app_instance("reserved-keys", "token-reserved").await;
    let user = emulator
        .user(&app_instance, "reserved-keys-user", "token-reserved-user")
        .await;

    for (resource_kind, arn) in [
        ("an AppInstance", &app_instance),
        ("an AppInstanceUser", &user),
    ] {
        let before = tags_of(&emulator, arn).await;
        for (row, pairs) in refused_lists() {
            let case = format!("{resource_kind} / {row}");
            let (status, error_shape, body) = tag(&emulator, arn, &pairs).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected the modelled 400, got {status} with {body}"
            );
            assert_eq!(
                error_shape, BAD_REQUEST_EXCEPTION,
                "case {case:?}: expected the modelled error shape, got {error_shape:?} with {body}"
            );
            assert_eq!(
                body.pointer("/Code").and_then(Value::as_str),
                Some(ERROR_CODE_BAD_REQUEST),
                "case {case:?}: expected the modelled ErrorCode, got {body}"
            );
            assert_eq!(
                body.pointer("/Message").and_then(Value::as_str),
                Some(SYSTEM_TAG_MUTATION_REFUSED),
                "case {case:?}: expected the system-tag sentence, got {body}"
            );
            let after = tags_of(&emulator, arn).await;
            assert_eq!(
                after, before,
                "case {case:?}: a refused tagging call must leave the tags as they were, got \
                 {after:?}"
            );
        }
    }
}

/// RULE (the other half): the namespace is where a key BEGINS, so a key that merely carries the
/// prefix further along — or opens with the letters and no colon — is an ordinary key and is
/// stored.
#[tokio::test]
async fn a_key_carrying_the_prefix_further_along_is_stored() {
    let emulator = Emulator::new();
    let app_instance = emulator.app_instance("ordinary-keys", "token-ordinary").await;

    let admitted: &[(&str, &str)] = &[
        ("team:aws:owner", "platform"),
        ("_aws:owner", "platform"),
        ("awsome", "yes"),
        ("aws", "no-colon"),
    ];
    for (key, value) in admitted {
        let case = format!("the ordinary key {key:?}");
        let (status, _shape, body) = tag(&emulator, &app_instance, &[(key, value)]).await;
        assert_eq!(
            status, 204,
            "case {case:?}: expected the modelled 204, got {status} with {body}"
        );
    }
    let stored = tags_of(&emulator, &app_instance).await;
    for (key, value) in admitted {
        assert_eq!(
            stored.get(*key).map(String::as_str),
            Some(*value),
            "case {key:?}: expected the stored tag to be reported, got {stored:?}"
        );
    }
}
