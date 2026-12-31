// SPDX-License-Identifier: CC0-1.0

//! The clause the family's shared `/tags` routes state for a TAG KEY outside its declared
//! bounds, end to end over HTTP.
//!
//! The wire harness is the lifecycle suite's ([`crate::app_instance_lifecycle::Emulator`]):
//! this service mounted on the production router over one shared engine, so what is pinned is
//! the emulator's HTTP behaviour rather than an internal helper.
//!
//! The RULE pinned here, one level above the recorded case (one key on one operation):
//!
//! > A constraint broken by one ELEMENT of a list is stated at the LIST the model declares:
//! > the member path carries no position and no collection step, the value half is the whole
//! > collection as the request carried it — every key, `@sensitive` or not — and the
//! > requirement is EVERY constraint the element shape declares, nested inside
//! > `Member must satisfy constraint: [ … ]`. So one offending key and two are ONE validation
//! > error about one member, and a clause of any other class on the same refusal is untouched.
//!
//! This service is the family's declared owner of those routes for a request that names no
//! family endpoint host, so the refusal a caller of ANY Chime member gets for such a key is
//! the one pinned here.
//!
//! The rows span what the rule generalises over: how many keys the list held and how many of
//! them were at fault, where the offending key sat in the list, whose resource the call
//! addressed (this service's own resource space and a sibling member's), and whether the
//! refusal carries that clause alone or beside another class.

use serde_json::{json, Value};

use crate::app_instance_lifecycle::Emulator;

/// The removal direction of the shared tagging routes. Source: `smithy_query(query="digest")`
/// — `UntagResource` `POST /tags?operation=untag-resource`.
const UNTAG_RESOURCE: &str = "/tags?operation=untag-resource";

/// `TagKey`'s declared bounds (`smithy_query(query="shape", shape="TagKeyList")`: the element
/// carries `length 1..128`), as the nested set lists them.
const TAG_KEY_SET: &str = "Member must satisfy constraint: [Member must have length less than \
                           or equal to 128, Member must have length greater than or equal to 1]";

/// The `message` of an error answer, whichever casing the layer that produced it spells.
fn message_of(body: &Value) -> String {
    body.pointer("/message")
        .or_else(|| body.pointer("/Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// A key one character past the element's declared maximum.
fn over_long_key(label: &str) -> String {
    format!("{label}-{}", "k".repeat(129 - label.len() - 1))
}

/// RULE: a tag key outside the element shape's declared bounds is refused with ONE clause at
/// `tagKeys`, quoting every key the request sent and nesting the element shape's whole set.
#[tokio::test]
async fn a_tag_key_outside_its_bounds_is_stated_at_the_key_list() {
    let emulator = Emulator::new();
    let held = emulator.app_instance("tag-key-clause", "token-tag-key").await;
    // A resource of a SIBLING member: these routes serve the whole family.
    let sibling = "arn:aws:chime:us-east-1:000000000000:media-pipeline/\
                   8f14e45f-ceea-467a-9ba1-3d1e2b3c4d5e";

    let long = over_long_key("first");
    let other_long = over_long_key("second");
    // (case, the resource addressed, the keys the request sent)
    let rows: Vec<(String, &str, Vec<String>)> = vec![
        (
            "one offending key alone".to_string(),
            held.as_str(),
            vec![long.clone()],
        ),
        (
            "an offending key after one the element shape admits".to_string(),
            held.as_str(),
            vec!["kept".to_string(), long.clone()],
        ),
        (
            "two offending keys in one list, which is still one validation error".to_string(),
            held.as_str(),
            vec![long.clone(), other_long.clone()],
        ),
        (
            "an offending key at a sibling member's resource".to_string(),
            sibling,
            vec![long.clone(), "kept".to_string()],
        ),
    ];

    for (case, resource, keys) in rows {
        let (status, payload) = emulator
            .call(
                "POST",
                UNTAG_RESOURCE,
                Some(json!({ "ResourceARN": resource, "TagKeys": keys })),
            )
            .await;
        let expected = format!(
            "1 validation error detected: Value '[{}]' at 'tagKeys' failed to satisfy \
             constraint: {TAG_KEY_SET}",
            keys.join(", ")
        );
        assert_eq!(
            (status, message_of(&payload)),
            (400, expected.clone()),
            "case {case:?}: expected HTTP 400 {expected:?}, got {status} with {payload}"
        );
        // Never the element path the validating walk reports, and never a value it elided.
        let message = message_of(&payload);
        for unwanted in ["tagKeys.1.member", "tagKeys.2.member", " bytes]"] {
            assert!(
                !message.contains(unwanted),
                "case {case:?}: expected no trace of {unwanted:?}, got {message:?}"
            );
        }
    }
}

/// RULE (the other half): a clause of another class on the same refusal keeps the value half
/// that class states, and the count in the envelope is the count of the violations.
#[tokio::test]
async fn another_class_on_the_same_refusal_keeps_its_own_clause() {
    let emulator = Emulator::new();
    let case = "an over-long key beside an ARN outside its expression";
    let long = over_long_key("first");
    let (status, payload) = emulator
        .call(
            "POST",
            UNTAG_RESOURCE,
            Some(json!({ "ResourceARN": "not an arn", "TagKeys": [long.clone()] })),
        )
        .await;
    let message = message_of(&payload);
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400, got {status} with {payload}"
    );
    assert!(
        message.starts_with("2 validation errors detected: "),
        "case {case:?}: expected AWS's plural envelope, got {message:?}"
    );
    assert!(
        message.contains(&format!(
            "Value '[{long}]' at 'tagKeys' failed to satisfy constraint: {TAG_KEY_SET}"
        )),
        "case {case:?}: expected the key list stated at its member, got {message:?}"
    );
    assert!(
        message.contains("Value 'not an arn' at 'resourceARN' failed to satisfy constraint: "),
        "case {case:?}: expected the other clause to keep its own value half, got {message:?}"
    );
}
