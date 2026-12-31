// SPDX-License-Identifier: CC0-1.0

//! The per-resource tag ceiling, end to end over the awsJson1_0 wire.
//!
//! One rule: a request that would leave a resource holding more tags than the
//! per-resource maximum is refused with the quota error the operation models,
//! and attaches nothing; a request that leaves the stored set at or below that
//! maximum is served, whether it adds keys or only replaces keys the resource
//! already holds.
//!
//! Source: `smithy_query(query="operation", operation="TagResource")` — the
//! operation declares `ServiceQuotaExceededException` (HTTP 402, "You've reached
//! the limit of resources you can create, or exceeded the size of an individual
//! resource"), and `smithy_query(query="shape",
//! shape="ServiceQuotaExceededException")` makes `message`, `resourceId`,
//! `resourceType`, `serviceCode` and `quotaCode` all `@required`. The ceiling
//! itself is `state::MAX_TAGS_PER_RESOURCE`.
//!
//! The rows span what the rule generalises over: how many tags the resource
//! already holds (none, one below the ceiling, exactly at it), how many a
//! request adds, whether the request only replaces keys or also brings fresh
//! ones, and how far past the ceiling it reaches — each published bound of the
//! ceiling and one past it.
//!
//! The harness (`call`, `error_code`, …) is the one `billing_views.rs` owns.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_billing_awsbilling::state::MAX_TAGS_PER_RESOURCE;
use smithy_server_runtime::MultiServiceRouter;

use crate::billing_views::{call, emulator, error_code, PRIMARY_ARN};
use crate::rejection_fidelity::message;

/// `resourceTags` entries `count` keys wide, named from `prefix` so two groups
/// never collide.
fn tags(prefix: &str, count: usize) -> Vec<Value> {
    (0..count)
        .map(|index| json!({ "key": format!("{prefix}-{index:03}"), "value": "v" }))
        .collect()
}

/// One row of the table: how many tags the resource already holds, how many of
/// those keys the request re-states, how many FRESH keys it brings, and the
/// stored tag count the call must leave behind — `None` when the request must be
/// refused as over the ceiling.
struct Row {
    case: &'static str,
    held: usize,
    replaced: usize,
    fresh: usize,
    stored: Option<usize>,
}

fn rows() -> Vec<Row> {
    let cap = MAX_TAGS_PER_RESOURCE;
    vec![
        Row {
            case: "an untagged resource takes one tag",
            held: 0,
            replaced: 0,
            fresh: 1,
            stored: Some(1),
        },
        Row {
            case: "a request that stops one below the ceiling",
            held: 0,
            replaced: 0,
            fresh: cap - 1,
            stored: Some(cap - 1),
        },
        Row {
            case: "a request that lands exactly on the ceiling",
            held: 0,
            replaced: 0,
            fresh: cap,
            stored: Some(cap),
        },
        Row {
            case: "one key past the ceiling, in a single request",
            held: cap - 1,
            replaced: 0,
            fresh: 2,
            stored: None,
        },
        Row {
            case: "one key past the ceiling, across two requests",
            held: cap,
            replaced: 0,
            fresh: 1,
            stored: None,
        },
        Row {
            case: "far past the ceiling",
            held: cap,
            replaced: 0,
            fresh: cap,
            stored: None,
        },
        Row {
            case: "only replacements, at the ceiling",
            held: cap,
            replaced: cap,
            fresh: 0,
            stored: Some(cap),
        },
        Row {
            case: "replacements plus one fresh key, at the ceiling",
            held: cap,
            replaced: 5,
            fresh: 1,
            stored: None,
        },
        Row {
            case: "replacements plus the one fresh key that still fits",
            held: cap - 1,
            replaced: 10,
            fresh: 1,
            stored: Some(cap),
        },
    ]
}

/// The tags `ListTagsForResource` reports for `arn`, as a key -> value map.
async fn stored_tags(router: &MultiServiceRouter, arn: &str) -> BTreeMap<String, String> {
    let (status, body) = call(router, "ListTagsForResource", &json!({ "resourceArn": arn })).await;
    assert_eq!(
        status, 200,
        "ListTagsForResource({arn}) must answer 200, got {status} {body:?}"
    );
    body["resourceTags"]
        .as_array()
        .unwrap_or_else(|| panic!("ListTagsForResource({arn}) answered no resourceTags: {body:?}"))
        .iter()
        .map(|tag| {
            (
                tag["key"].as_str().unwrap_or_default().to_string(),
                tag["value"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// Create one CUSTOM billing view and return its ARN.
async fn create_view(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = call(
        router,
        "CreateBillingView",
        &json!({ "name": name, "sourceViews": [PRIMARY_ARN], "clientToken": name }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {name:?}: CreateBillingView must answer 200, got {status} {body:?}"
    );
    body["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {name:?}: CreateBillingView answered no arn: {body:?}"))
        .to_string()
}

#[tokio::test]
async fn the_per_resource_tag_ceiling_is_the_modeled_quota_refusal() {
    let router = emulator();

    for (index, row) in rows().into_iter().enumerate() {
        // One fresh view per row: the create is idempotent under its
        // `clientToken`, so a row that reused one would be handed the view the
        // row before it filled with tags.
        let arn = create_view(&router, &format!("tag-ceiling-{index}")).await;

        // What the resource already holds. One request may carry at most the
        // modelled `ResourceTagList` length, which is the ceiling itself, so a
        // single call is enough to set any row up.
        if row.held > 0 {
            let (status, body) = call(
                &router,
                "TagResource",
                &json!({ "resourceArn": arn, "resourceTags": tags("held", row.held) }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {:?}: the setup must answer 200, got {status} {body:?}",
                row.case
            );
        }

        // The request under test: the keys it re-states carry a new value, so an
        // accepted replacement is visible in the stored set and a refused one is
        // not.
        let mut requested: Vec<Value> = (0..row.replaced)
            .map(|index| json!({ "key": format!("held-{index:03}"), "value": "replaced" }))
            .collect();
        requested.extend(tags("fresh", row.fresh));
        let (status, body) = call(
            &router,
            "TagResource",
            &json!({ "resourceArn": arn, "resourceTags": requested }),
        )
        .await;

        match row.stored {
            Some(expected) => {
                assert_eq!(
                    status, 200,
                    "case {:?}: expected HTTP 200, got {status} {body:?}",
                    row.case
                );
                let stored = stored_tags(&router, &arn).await;
                assert_eq!(
                    stored.len(),
                    expected,
                    "case {:?}: expected {expected} stored tags, got {}",
                    row.case,
                    stored.len()
                );
                for index in 0..row.replaced {
                    let key = format!("held-{index:03}");
                    assert_eq!(
                        stored.get(&key).map(String::as_str),
                        Some("replaced"),
                        "case {:?}: expected {key} to carry the new value, got {:?}",
                        row.case,
                        stored.get(&key)
                    );
                }
                for index in 0..row.fresh {
                    let key = format!("fresh-{index:03}");
                    assert!(
                        stored.contains_key(&key),
                        "case {:?}: expected {key} to be stored, got {} tags",
                        row.case,
                        stored.len()
                    );
                }
            }
            None => {
                assert_eq!(
                    status, 402,
                    "case {:?}: expected HTTP 402, got {status} {body:?}",
                    row.case
                );
                assert_eq!(
                    error_code(&body),
                    "ServiceQuotaExceededException",
                    "case {:?}: expected ServiceQuotaExceededException, got {body:?}",
                    row.case
                );
                // The refusal states the ceiling it is about, and names the
                // resource and the quota in the members the shape requires.
                assert_eq!(
                    message(&body),
                    format!("A resource can hold at most {MAX_TAGS_PER_RESOURCE} tags"),
                    "case {:?}: unexpected refusal sentence, got {body:?}",
                    row.case
                );
                assert_eq!(
                    body["resourceId"].as_str(),
                    Some(arn.as_str()),
                    "case {:?}: the refusal must name the resource, got {body:?}",
                    row.case
                );
                for member in ["resourceType", "serviceCode", "quotaCode"] {
                    let value = body[member].as_str().unwrap_or_default();
                    assert!(
                        !value.is_empty(),
                        "case {:?}: the refusal must carry {member}, got {body:?}",
                        row.case
                    );
                }

                // Nothing is attached, and nothing already held is changed.
                let stored = stored_tags(&router, &arn).await;
                assert_eq!(
                    stored.len(),
                    row.held,
                    "case {:?}: the refusal must attach nothing, got {} tags",
                    row.case,
                    stored.len()
                );
                for index in 0..row.fresh {
                    let key = format!("fresh-{index:03}");
                    assert!(
                        !stored.contains_key(&key),
                        "case {:?}: the refused key {key} must not be stored, got {} tags",
                        row.case,
                        stored.len()
                    );
                }
                for index in 0..row.replaced {
                    let key = format!("held-{index:03}");
                    assert_eq!(
                        stored.get(&key).map(String::as_str),
                        Some("v"),
                        "case {:?}: the refusal must leave {key} as it was, got {:?}",
                        row.case,
                        stored.get(&key)
                    );
                }
            }
        }
    }
}
