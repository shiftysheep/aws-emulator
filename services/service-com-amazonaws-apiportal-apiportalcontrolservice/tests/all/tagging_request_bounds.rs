// SPDX-License-Identifier: CC0-1.0

//! What the TAGGING surface of this control plane does with the bounds its own request members
//! declare, end to end over HTTP through the same router the emulator serves with.
//!
//! Two rules, both about the request the surface accepts rather than about where a tag is
//! stored (`resource_tags.rs` owns that):
//!
//! 1. A write naming NO TAG AT ALL is refused with that surface's own fixed sentence —
//!    `Invalid request input, expected non-empty tags map` — and not with the constraint
//!    envelope a value outside a bound earns: the whole message is fixed text, naming no member
//!    path and echoing nothing of the request.
//! 2. The `@length` the model declares on the tag-key list is NOT applied: that list is bound to
//!    the query string, and a removal is served however many keys the request line carries —
//!    HTTP 204 with an empty body, every key the request named removed. Every other requirement
//!    of that member still holds: a constraint one of its ELEMENTS breaks is still refused, and
//!    that refusal states only the requirements this endpoint applies.
//!
//! The rows span each class rather than one recorded request: the empty-map rows differ in which
//! kind of resource the write addresses (a product, one of its pages, the sharing policy it
//! carries); the removal rows differ in how far past the declared maximum the list goes (on it,
//! one past it, well past it) and in how many of the named keys the resource carries.

use serde_json::{json, Value};

use crate::product_harness::{encode, Emulator, ACCOUNT_ID, REGION};

/// The error code this service's model declares for an invalid request
/// (`smithy_query(query="shape", shape="BadRequestException")`, `@httpError 400`).
const BAD_REQUEST: &str = "BadRequestException";

/// `TagKeys`' modelled `@length` ceiling — the bound this endpoint declares and does not apply
/// (`smithy_query(query="operation", operation="UntagResource")`).
const TAG_KEYS_MAX: usize = 50;

/// `Tags`' modelled `@length` ceiling, which is also the most tags one resource carries
/// (`smithy_query(query="shape", shape="Tags")`).
const TAGS_MAX: usize = 50;

/// The status `UntagResource` answers a served removal with, and the body it carries: none
/// (`smithy_query(query="operation", operation="UntagResource")`, `http code 204`).
const NO_CONTENT: u16 = 204;

/// `count` tag keys (`TagKey`: `@length 1..128`).
fn tag_keys(count: usize) -> Vec<String> {
    (0..count).map(|at| format!("tag{at:03}")).collect()
}

/// A tag per key in `keys`, so a resource can be given exactly the set a removal names.
fn tags_for(keys: &[String]) -> Value {
    let mut map = serde_json::Map::new();
    for key in keys {
        map.insert(key.clone(), Value::String(format!("value of {key}")));
    }
    Value::Object(map)
}

/// A valid resource policy, the document a sharing-policy put must carry.
fn sharing_policy_document() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"AWS": "arn:aws:iam::111122223333:root"},
            "Action": "apiportal:GetProduct",
        }],
    })
    .to_string()
}

/// A write that names no tag at all is the tagging surface's own fixed sentence, on every kind
/// of resource that surface addresses — and it writes nothing.
#[tokio::test]
async fn an_empty_tags_map_is_refused_with_the_tagging_surfaces_own_sentence() {
    let emulator = Emulator::new();
    let create = emulator
        .create_product(&json!({"displayName": "empty tag map", "tags": {"team": "payments"}}))
        .await;
    assert_eq!(
        create.status, 201,
        "the fixture product must be created, got {} with {:?}",
        create.status, create.body
    );
    let product_id = create.string("productId").to_string();
    let product_arn = create.string("productArn").to_string();
    let (_page_id, page_arn) = emulator.page_with_title(&product_id, "Overview").await;
    assert_eq!(
        emulator
            .tag_resource(&page_arn, &json!({"team": "docs"}))
            .await
            .status,
        NO_CONTENT,
        "the page's fixture tag must be written"
    );
    assert_eq!(
        emulator
            .put_product_sharing_policy(
                &product_id,
                &json!({"policyDocument": sharing_policy_document(), "tags": {"tier": "gold"}}),
            )
            .await
            .status,
        200,
        "the policy's fixture tag must be written"
    );
    let policy_arn = format!("{product_arn}/sharingpolicy");

    // (case, the ARN the write is addressed at, the tag set the resource carries)
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "a product",
            &product_arn,
            json!({"team": "payments"}),
        ),
        ("one of its pages", &page_arn, json!({"team": "docs"})),
        (
            "the sharing policy it carries",
            &policy_arn,
            json!({"tier": "gold"}),
        ),
    ];

    for (case, resource_arn, stored) in &rows {
        let answer = emulator.tag_resource(resource_arn, &json!({})).await;
        assert_eq!(
            (answer.status, answer.error_code(), answer.message()),
            (400, BAD_REQUEST, EMPTY_TAGS_MAP),
            "case {case:?}: an empty tags map must be refused with the tagging surface's own \
             sentence, got {} {:?}",
            answer.status,
            answer.body
        );
        assert!(
            !answer.message().contains("validation error")
                && !answer.message().contains("at 'tags'")
                && !answer.message().contains("{}"),
            "case {case:?}: the sentence names no member and echoes no value, got {:?}",
            answer.message()
        );

        // The refusal wrote nothing: the resource still carries exactly the tags it had.
        let listed = emulator.list_tags_for_resource(resource_arn).await;
        assert_eq!(
            listed.body["tags"], *stored,
            "case {case:?}: the refused write must leave the tag set as it was, got {:?}",
            listed.body["tags"]
        );
    }
}

/// The sentence that surface states, written out here rather than imported, so an assertion
/// cannot agree with a constant that is wrong.
const EMPTY_TAGS_MAP: &str = "Invalid request input, expected non-empty tags map";

/// A removal naming more keys than the declared maximum admits is SERVED: 204 with an empty
/// body, and every key the request named removed from the resource.
#[tokio::test]
async fn a_removal_past_the_declared_key_maximum_is_served() {
    let emulator = Emulator::new();

    // (case, how many keys the removal names, how many of them the resource carries)
    let rows: Vec<(&str, usize, usize)> = vec![
        ("exactly as many keys as the bound admits", TAG_KEYS_MAX, TAG_KEYS_MAX),
        ("one key past the bound", TAG_KEYS_MAX + 1, TAG_KEYS_MAX),
        ("well past the bound", TAG_KEYS_MAX * 3, TAG_KEYS_MAX),
        (
            "past the bound, naming keys the resource does not carry",
            TAG_KEYS_MAX + 7,
            1,
        ),
    ];

    for (case, named, carried) in rows {
        let create = emulator
            .create_product(&json!({"displayName": case}))
            .await;
        assert_eq!(
            create.status, 201,
            "case {case:?}: the fixture product must be created, got {} with {:?}",
            create.status, create.body
        );
        let resource_arn = create.string("productArn").to_string();

        // The keys the removal names, and the ones the resource actually carries: `Tags` admits
        // at most `TAGS_MAX` per write, so a resource never carries more than that however many
        // keys a removal names.
        let keys = tag_keys(named);
        let held: Vec<String> = keys.iter().take(carried.min(TAGS_MAX)).cloned().collect();
        let kept = "kept-by-every-removal";
        let mut fixture = tags_for(&held);
        if held.len() < TAGS_MAX {
            fixture[kept] = Value::String("yes".to_string());
        }
        assert_eq!(
            emulator.tag_resource(&resource_arn, &fixture).await.status,
            NO_CONTENT,
            "case {case:?}: the fixture tags must be written"
        );

        let removal = emulator
            .untag_resource(
                &resource_arn,
                &keys.iter().map(String::as_str).collect::<Vec<&str>>(),
            )
            .await;
        assert_eq!(
            removal.status, NO_CONTENT,
            "case {case:?}: a removal naming {named} keys must be served, got {} with {:?}",
            removal.status, removal.body
        );
        assert_eq!(
            removal.body,
            json!({}),
            "case {case:?}: the answer carries no member, got {:?}",
            removal.body
        );

        // Every key the request named is gone, and a key it did not name is untouched. A
        // resource left with no tags reports the empty map, which is how every read of this
        // service reports an untagged resource (`crate::state::reported_tags`).
        let listed = emulator.list_tags_for_resource(&resource_arn).await;
        let expected = if held.len() < TAGS_MAX {
            json!({kept: "yes"})
        } else {
            json!({})
        };
        assert_eq!(
            listed.body["tags"], expected,
            "case {case:?}: the resource must keep exactly the keys the removal did not name, \
             got {:?}",
            listed.body["tags"]
        );
    }
}

/// Every other requirement of that member still holds: a key that breaks the ELEMENT bound is
/// refused even in a list far past the declared maximum, and the refusal states only the
/// requirements this endpoint applies — never the maximum it serves.
#[tokio::test]
async fn an_element_bound_still_refuses_a_list_past_the_served_maximum() {
    let emulator = Emulator::new();
    let product_id = emulator.product_with_name("element bounds").await;
    let resource_arn = format!("arn:aws:apiportal:{REGION}:{ACCOUNT_ID}:products/{product_id}");

    // One empty key — below `TagKey`'s `@length(min: 1)` — among more keys than the declared
    // maximum admits.
    let mut keys = tag_keys(TAG_KEYS_MAX + 1);
    keys.push(String::new());
    let query = keys
        .iter()
        .map(|key| format!("tagKeys={}", encode(key)))
        .collect::<Vec<String>>()
        .join("&");

    let answer = emulator
        .call(
            "DELETE",
            &format!("/tags/{}?{query}", encode(&resource_arn)),
            &Value::Null,
        )
        .await;
    assert_eq!(
        (answer.status, answer.error_code()),
        (400, BAD_REQUEST),
        "an element outside its own bound must still be refused, got {} with {:?}",
        answer.status,
        answer.body
    );
    assert!(
        answer
            .message()
            .contains("Member must have length greater than or equal to 1"),
        "the clause must state the element requirement, got {:?}",
        answer.message()
    );
    assert!(
        !answer
            .message()
            .contains(&format!("length less than or equal to {TAG_KEYS_MAX}")),
        "the refusal must not state the bound this endpoint serves, got {:?}",
        answer.message()
    );
    assert_eq!(
        answer.message().matches("failed to satisfy").count(),
        1,
        "one offending collection is one validation error, got {:?}",
        answer.message()
    );
}
