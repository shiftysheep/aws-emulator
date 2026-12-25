// SPDX-License-Identifier: CC0-1.0

//! WHICH ERROR a request past the user-tag ceiling is answered under, over both layers that
//! take a tag map — driven end to end over the restJson1 wire this service speaks.
//!
//! The RULE asserted here: **a refusal of a `tags` map is answered by the LAYER the call was
//! made to, in that layer's own error and its own words. An operation of Batch's own control
//! plane declares exactly `ClientException` (HTTP 400) and `ServerException` (HTTP 500)
//! (`smithy_query(query="operation",operation="CreateComputeEnvironment")`), and its own
//! frontend counts the entries the REQUEST carried, so a map past the ceiling is refused
//! `ClientException` stating `Number of tags exceeds <the maximum>.` inside that frontend's
//! envelope. The tagging endpoint bound to `/v1/tags/{resourceArn}` is a layer in front of that
//! plane: it owns the RESULTANT tag set of the resource, and refuses one past the ceiling under
//! its own `BadRequestException` with its own sentence about that set, bare.** Recorded
//! evidence: `CreateComputeEnvironment` carrying 51 tags answers `ClientException` with
//! `Error executing request, Exception : Number of tags exceeds 50., RequestId: <id>`, while a
//! `CreateConsumableResource` carrying 51 answers the TAGGING layer's `BadRequestException`
//! over the resultant-set sentence: that plane's create hands its map to the tagging layer, so
//! which layer judges a create's map is a fact of the plane the create belongs to
//! (`src/service.rs`'s `TAG_LAYER_JUDGED_OPERATIONS`). The layer's classification reaches the
//! client in BOTH places this protocol carries it — the document's `__type` and the response's
//! `x-amzn-errortype` header — and its sentence is stated BARE: the layer that owns the
//! resultant set carries no request envelope and no request id in it. The ACCEPT side of the
//! same ceiling belongs to the same rule: a map within the declared bound is stored whole and
//! read back by both that plane's own reader and `ListTagsForResource`.
//!
//! Why it matters: a client branches on the code, and an SDK built from this model cannot match
//! a shape the operation's error set does not declare — a `BadRequestException` from a create
//! reaches such a client as an unmodelled failure rather than as the client fault it is. A
//! client that keys off the SENTENCE to learn which constraint it violated — trim the tag set
//! and retry — reads nothing it can match if the refusal is worded in another layer's envelope,
//! and a per-run request id inside that sentence breaks every message assertion written against
//! AWS.
//!
//! The rows differ along what the rule generalises over: how far past the ceiling the map goes,
//! which layer the map was handed to, and — on the accept side — how many entries a map within
//! the bound carries, over the whole declared range.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use service_com_amazonaws_batch_awsbatchv20160810::state::{self, limits};

use crate::job_lifecycle::{
    batch_service_role, compute_environment, error_code, error_message, Batch,
};
use crate::refusal_classification::TAG_SET_LIMIT_DETAIL;
use crate::refusal_contract::enveloped;
use crate::resource_tags::{listed, tags_body, tags_uri};

/// The modelled client fault of every operation of Batch's own plane, written out as the
/// literal a client sees rather than taken from the crate's constant.
const CLIENT_EXCEPTION: &str = "ClientException";

/// The code the TAGGING endpoint answers its own refusals under, written out the same way.
const TAGGING_BAD_REQUEST: &str = "BadRequestException";

/// The header this protocol reports a refusal's error SHAPE in, which is what a client that
/// dispatches on the failure reads ahead of the document.
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";

/// `count` distinct tags, as the pairs a request's map is built from.
fn tag_pairs(count: usize) -> Vec<(String, String)> {
    (0..count)
        .map(|index| (format!("key-{index}"), index.to_string()))
        .collect()
}

/// `count` distinct tags, as the `tags` member of a request.
fn many_tags(count: usize) -> Value {
    tags_body(&tag_pairs(count))
}

/// The error shape `headers` reports, with any namespace prefix dropped the way an SDK client
/// drops it.
fn reported_shape(headers: &http::HeaderMap) -> String {
    let raw = headers
        .get(ERROR_TYPE_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("<none>");
    raw.rsplit(['#', '/']).next().unwrap_or(raw).to_string()
}

/// Assert the answer is the tag-ceiling refusal the TAGGING endpoint words: its own code — in the
/// document AND in the header this protocol reports the error shape in — over the sentence it
/// states the resultant set's rule in, bare.
fn assert_tagging_refusal(case: &str, status: u16, headers: &http::HeaderMap, body: &Value) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} {body}"
    );
    assert_eq!(
        error_code(body),
        TAGGING_BAD_REQUEST,
        "case {case:?}: expected {TAGGING_BAD_REQUEST}, got {body}"
    );
    assert_eq!(
        reported_shape(headers),
        TAGGING_BAD_REQUEST,
        "case {case:?}: expected {ERROR_TYPE_HEADER} to report {TAGGING_BAD_REQUEST}, got {:?}",
        reported_shape(headers)
    );
    // The sentence is the layer's own fixed text, carrying the ceiling and nothing else: not the
    // count the call sent, and not the envelope — with its per-run request id — that Batch's own
    // frontend wraps its refusals in.
    assert_eq!(
        error_message(body),
        TAG_SET_LIMIT_DETAIL,
        "case {case:?}: expected the resultant-set sentence {TAG_SET_LIMIT_DETAIL:?}, got {:?}",
        error_message(body)
    );
    assert_eq!(
        state::tag_set_limit_message(),
        TAG_SET_LIMIT_DETAIL,
        "case {case:?}: the sentence the crate words the rule in must be {TAG_SET_LIMIT_DETAIL:?}, \
         got {:?}",
        state::tag_set_limit_message()
    );
}

/// Assert the answer is the tag-ceiling refusal Batch's OWN frontend words: the modelled
/// `ClientException`, over the count sentence, inside that frontend's envelope.
fn assert_control_plane_refusal(case: &str, status: u16, body: &Value) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} {body}"
    );
    assert_eq!(
        error_code(body),
        CLIENT_EXCEPTION,
        "case {case:?}: expected the modelled {CLIENT_EXCEPTION}, got {body}"
    );
    let stated = error_message(body);
    let (detail, _request_id) = enveloped(case, &stated);
    assert_eq!(
        detail,
        state::tag_count_message(),
        "case {case:?}: expected the envelope to state {:?}, got {stated:?}",
        state::tag_count_message()
    );
}

/// RULE: the create refuses an oversized tag map with the `ClientException` it declares over its
/// own count sentence, and the tagging endpoint with its own `BadRequestException` over the
/// resultant-set sentence.
#[tokio::test]
async fn the_tag_ceiling_is_refused_by_the_layer_that_was_called() {
    let batch = Batch::new();
    // A resource for the tagging endpoint's half of each row to write to.
    let environment = compute_environment(&batch, "tag-layer-env").await;

    for over in [1, 2, limits::MAX_TAGS_PER_RESOURCE] {
        let count = limits::MAX_TAGS_PER_RESOURCE + over;

        // Batch's own plane: the map arrives beside the resource the create describes.
        let name = format!("tag-layer-created-{count}");
        let case = format!("CreateComputeEnvironment carrying {count} tags");
        let (status, refused) = batch
            .call(
                "/v1/createcomputeenvironment",
                json!({
                    "computeEnvironmentName": &name,
                    "type": "UNMANAGED",
                    "state": "ENABLED",
                    "serviceRole": batch_service_role(),
                    "tags": many_tags(count),
                }),
            )
            .await;
        assert_control_plane_refusal(&case, status, &refused);
        let described = batch
            .ok(
                "/v1/describecomputeenvironments",
                json!({"computeEnvironments": [&name]}),
            )
            .await;
        assert!(
            described["computeEnvironments"]
                .as_array()
                .is_none_or(|found| found.is_empty()),
            "case {case:?}: a refused create must store no environment, got {described}"
        );

        // The tagging endpoint's own write of the same map.
        let case = format!("TagResource carrying {count} tags");
        let (status, headers, refused) = batch
            .send_reported(
                "POST",
                &tags_uri(&environment),
                Some(json!({"tags": many_tags(count)})),
            )
            .await;
        assert_tagging_refusal(&case, status, &headers, &refused);

        // The consumable-resource plane's create, whose map that same layer judges: the
        // ceiling is one rule, and which layer weighs a create's map is the plane's.
        let name = format!("tag-layer-resource-{count}");
        let case = format!("CreateConsumableResource carrying {count} tags");
        let (status, headers, refused) = batch
            .send_reported(
                "POST",
                "/v1/createconsumableresource",
                Some(json!({
                    "consumableResourceName": &name,
                    "totalQuantity": 1,
                    "tags": many_tags(count),
                })),
            )
            .await;
        assert_tagging_refusal(&case, status, &headers, &refused);
        let (status, described) = batch
            .call(
                "/v1/describeconsumableresource",
                json!({"consumableResource": &name}),
            )
            .await;
        assert_ne!(
            status, 200,
            "case {case:?}: a refused create must store no consumable resource, got {status} \
             {described}"
        );
    }

    // The other side of the rule: a map AT the ceiling is accepted by the create, so what is
    // refused above is the ceiling and not the member.
    let at_the_ceiling = many_tags(limits::MAX_TAGS_PER_RESOURCE);
    let (status, accepted) = batch
        .call(
            "/v1/createcomputeenvironment",
            json!({
                "computeEnvironmentName": "tag-layer-at-the-ceiling",
                "type": "UNMANAGED",
                "state": "ENABLED",
                "serviceRole": batch_service_role(),
                "tags": at_the_ceiling,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case at the ceiling: {} tags must be accepted, got {status} {accepted}",
        limits::MAX_TAGS_PER_RESOURCE
    );
}

/// RULE (the accept side of the ceiling the tagging layer holds the consumable-resource plane's
/// create to): a `tags` map WITHIN the declared bound is accepted by that create, stored whole,
/// and reported back by both that plane's own reader and `ListTagsForResource` — so what the
/// layer refuses above is the ceiling, not the member, and the map it accepts is kept entire
/// rather than truncated to the bound.
///
/// The rows differ along what the rule generalises over: how many entries the map carries, over
/// the whole range `TagrisTagsMap` declares — the minimum `@length(min: 1)` admits, a count
/// between, and the maximum `@length(max: 50)` admits, which is the entry the refusal above sits
/// one past.
#[tokio::test]
async fn a_tag_map_within_the_bound_is_stored_whole_by_the_consumable_resource_create() {
    let batch = Batch::new();

    for count in [
        1,
        limits::MAX_TAGS_PER_RESOURCE / 2,
        limits::MAX_TAGS_PER_RESOURCE,
    ] {
        let case = format!("CreateConsumableResource carrying {count} tags");
        let name = format!("tag-layer-accepted-{count}");
        let submitted = many_tags(count);
        let created = batch
            .ok(
                "/v1/createconsumableresource",
                json!({
                    "consumableResourceName": &name,
                    "totalQuantity": 1,
                    "resourceType": "REPLENISHABLE",
                    "tags": submitted.clone(),
                }),
            )
            .await;
        let resource_arn = created["consumableResourceArn"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the minted consumableResourceArn, got {created}")
            })
            .to_string();

        // The plane's own reader reports the map the create carried, entry for entry.
        let described = batch
            .ok(
                "/v1/describeconsumableresource",
                json!({"consumableResource": &name}),
            )
            .await;
        assert_eq!(
            described["tags"], submitted,
            "case {case:?}: expected DescribeConsumableResource to report the submitted tags, \
             got {described}"
        );

        // And so does the tagging layer that judged the map on the way in.
        let expected: BTreeMap<String, String> = tag_pairs(count).into_iter().collect();
        let stored = listed(&batch, &case, &resource_arn).await;
        assert_eq!(
            stored, expected,
            "case {case:?}: expected ListTagsForResource to report {count} stored tags, got \
             {stored:?}"
        );
    }
}
