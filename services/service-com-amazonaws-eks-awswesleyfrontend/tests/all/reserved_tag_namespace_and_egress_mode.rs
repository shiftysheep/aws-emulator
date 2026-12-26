// SPDX-License-Identifier: CC0-1.0

//! Two rules this API decides about a request's own members, driven over the wire
//! through the same `MultiServiceRouter` the production binary mounts.
//!
//! RULE 1 — the `aws:` tag-key namespace is Amazon Web Services' own: a key in it is a
//! SYSTEM tag, which a caller may neither set nor remove, so a request naming one is
//! refused by the tagging front end in that front end's class (`BadRequestException`,
//! HTTP 400) with its fixed sentence, whichever operation carried the key, and nothing
//! of the map lands — not even the ordinary keys sent beside it. The rule is the
//! PREFIX, so a key that merely begins with the letters `aws` is an ordinary key.
//!
//! RULE 2 — a `resourcesVpcConfig.controlPlaneEgressMode` this API does not offer is
//! refused `InvalidParameterException` (HTTP 400) with the sentence that ECHOES the
//! rejected value and names the two modes the member documents ("If the cluster is set
//! to `AWS_MANAGED` … If the cluster is set to `CUSTOMER_ROUTED` …",
//! `smithy_query(query="shape", shape="VpcConfigRequest")`), on every operation that
//! takes that member — the create and the update — and nothing is written.
//!
//! Each suite asserts its rule over a TABLE whose rows differ along what the rule
//! generalises over — which operation carried the member, how the value misses the set
//! or the namespace, whether it arrives alone or beside a value this API accepts — and
//! closes with the accepted side of the same rule.
//!
//! The request harness is the crate's shared one (`tests/all/wire.rs`); the cluster
//! request builders are `cluster_lifecycle`'s.

use smithy_server_runtime::MultiServiceRouter;

use crate::cluster_lifecycle::{create, describe, describe_when_active, minimal_request, REGION};
use crate::wire::{call, emulator, encode_label, error_code, Answer};

/// The class the tagging front end of this service refuses a tag request in: the only
/// 400 its two tag operations declare.
const BAD_REQUEST: &str = "BadRequestException";

/// The class a bad parameter of every other operation is refused in.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The whole sentence a request that would write or remove a system tag earns —
/// FIXED TEXT, naming neither the key, nor the member, nor the resource.
const SYSTEM_TAG: &str = "Caller is an end user and not allowed to mutate system tags";

/// The sentence a `controlPlaneEgressMode` this API does not offer earns: fixed text
/// around the rejected value, echoed from the request.
fn invalid_egress_mode(value: &str) -> String {
    format!(
        "Invalid controlPlaneEgressMode \"{value}\" specified. Valid options are \
         \"AWS_MANAGED\" and \"CUSTOMER_ROUTED\""
    )
}

/// `TagResource` for `resource_arn` with `tags` as the map to add.
async fn tag_resource(
    router: &MultiServiceRouter,
    resource_arn: &str,
    tags: serde_json::Value,
) -> Answer {
    call(
        router,
        REGION,
        "POST",
        &format!("/tags/{}", encode_label(resource_arn)),
        &serde_json::json!({ "tags": tags }).to_string(),
    )
    .await
}

/// `UntagResource` for `resource_arn`, removing `keys`.
async fn untag_resource(router: &MultiServiceRouter, resource_arn: &str, keys: &[&str]) -> Answer {
    let query = keys
        .iter()
        .map(|key| format!("tagKeys={}", encode_label(key)))
        .collect::<Vec<String>>()
        .join("&");
    call(
        router,
        REGION,
        "DELETE",
        &format!("/tags/{}?{query}", encode_label(resource_arn)),
        "",
    )
    .await
}

/// `ListTagsForResource` for `resource_arn`.
async fn list_tags(router: &MultiServiceRouter, resource_arn: &str) -> Answer {
    call(
        router,
        REGION,
        "GET",
        &format!("/tags/{}", encode_label(resource_arn)),
        "",
    )
    .await
}

/// A `CreateCluster` body with `members` merged into the smallest one this API accepts.
fn request(name: &str, members: serde_json::Value) -> serde_json::Value {
    let mut body = minimal_request(name);
    let (Some(body_members), Some(extra)) = (body.as_object_mut(), members.as_object()) else {
        panic!("both the request and the members merged into it must be objects");
    };
    for (key, value) in extra {
        body_members.insert(key.clone(), value.clone());
    }
    body
}

/// Assert one refusal: the status, the class and the whole sentence.
fn refused_as(answer: &Answer, case: &str, code: &str, message: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {answer:?}"
    );
    assert_eq!(
        error_code(answer),
        code,
        "case {case:?}: expected the {code} class, got {answer:?}"
    );
    assert_eq!(
        answer.message(),
        message,
        "case {case:?}: expected the sentence {message:?}, got {:?}",
        answer.message()
    );
}

/// The keys the reserved namespace holds, each missing it a different way: the
/// documented prefix, a key deeper in the namespace (one this emulator itself writes on
/// the EC2 resources a cluster owns), and the prefix spelled in another case — a key
/// cannot leave the namespace by changing the case of the prefix alone.
const RESERVED_KEYS: &[(&str, &str)] = &[
    ("the documented prefix", "aws:cost-center"),
    ("a key deeper in the namespace", "aws:eks:cluster-name"),
    ("the prefix in upper case", "AWS:Created-By"),
    ("the prefix in mixed case", "Aws:owner"),
];

// ---------------------------------------------------------------------------
// RULE 1: a tag key in the reserved namespace is refused by the tagging front end,
// whichever operation carried it, and nothing of the map lands.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_reserved_tag_key_is_refused_wherever_a_request_carries_it() {
    let router = emulator();

    // On the CREATE, which merely CARRIES a tags map: the key is judged before the
    // cluster is minted, so the refused create leaves no cluster at all.
    for (why, key) in RESERVED_KEYS {
        for (shape, tags) in [
            ("alone", serde_json::json!({ *key: "x" })),
            (
                "beside an ordinary key",
                serde_json::json!({ *key: "x", "team": "platform" }),
            ),
        ] {
            let case = format!("CreateCluster tags: {why}, {shape}");
            let name = "reserved-tag-create";
            let answer = create(&router, &request(name, serde_json::json!({ "tags": tags }))).await;
            refused_as(&answer, &case, BAD_REQUEST, SYSTEM_TAG);
            let read = describe(&router, name).await;
            assert_eq!(
                read.status, 404,
                "case {case:?}: a refused create must leave no cluster, got {read:?}"
            );
        }
    }

    // On the TAG PLANE's own two operations, against a cluster that exists: the same
    // namespace, the same class and the same sentence, and the resource's tags are
    // unchanged afterwards.
    let cluster = "reserved-tag-host";
    let created = create(
        &router,
        &request(cluster, serde_json::json!({ "tags": { "team": "platform" } })),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "setup: creating {cluster:?} must succeed, got {created:?}"
    );
    let arn = created.cluster()["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: the created cluster must report an ARN, got {created:?}"))
        .to_string();
    let held = list_tags(&router, &arn).await;
    assert_eq!(
        held.body["tags"],
        serde_json::json!({ "team": "platform" }),
        "setup: the cluster must hold the tag it was created with, got {held:?}"
    );

    for (why, key) in RESERVED_KEYS {
        let case = format!("TagResource tags: {why}");
        let answer = tag_resource(&router, &arn, serde_json::json!({ *key: "x" })).await;
        refused_as(&answer, &case, BAD_REQUEST, SYSTEM_TAG);

        let case = format!("TagResource tags: {why}, beside an ordinary key");
        let answer = tag_resource(
            &router,
            &arn,
            serde_json::json!({ *key: "x", "owner": "sre" }),
        )
        .await;
        refused_as(&answer, &case, BAD_REQUEST, SYSTEM_TAG);

        let case = format!("UntagResource tagKeys: {why}");
        let answer = untag_resource(&router, &arn, &[key]).await;
        refused_as(&answer, &case, BAD_REQUEST, SYSTEM_TAG);

        let case = format!("UntagResource tagKeys: {why}, beside a key the resource holds");
        let answer = untag_resource(&router, &arn, &[key, "team"]).await;
        refused_as(&answer, &case, BAD_REQUEST, SYSTEM_TAG);

        let after = list_tags(&router, &arn).await;
        assert_eq!(
            after.body["tags"],
            serde_json::json!({ "team": "platform" }),
            "case {why:?}: a refused tag request must change nothing, got {after:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// POSITIVE CONTROL: the rule is the `aws:` PREFIX, so a key that merely begins with
// those letters is an ordinary key and is assigned.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_key_that_only_looks_reserved_is_an_ordinary_tag() {
    let router = emulator();
    let cluster = "ordinary-tag-host";
    let tags = serde_json::json!({
        "awsome": "yes",
        "aws-owner": "sre",
        "team:aws:owner": "platform",
    });
    let created = create(
        &router,
        &request(cluster, serde_json::json!({ "tags": tags.clone() })),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case \"keys outside the reserved namespace\": expected the create to be served, \
         got {created:?}"
    );
    let arn = created.cluster()["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("the created cluster must report an ARN, got {created:?}"))
        .to_string();
    let held = list_tags(&router, &arn).await;
    assert_eq!(
        held.body["tags"],
        tags,
        "case \"keys outside the reserved namespace\": the cluster must hold every key it \
         was created with, got {held:?}"
    );
}

/// The values the control-plane egress mode can miss the modes this API offers by: a
/// mode AWS does not have, the right words in the wrong case, a declared value with
/// padding, and the empty string.
const UNOFFERED_EGRESS_MODES: &[(&str, &str)] = &[
    ("a mode this API does not offer", "CUSTOMER_MANAGED"),
    ("the default mode in lower case", "aws_managed"),
    ("a declared mode with padding", " CUSTOMER_ROUTED"),
    ("the empty string", ""),
];

// ---------------------------------------------------------------------------
// RULE 2: an egress mode this API does not offer is refused with the sentence that
// echoes it and names the modes it does offer, on the create and on the update, and
// nothing is written.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn an_egress_mode_this_api_does_not_offer_is_refused_with_the_modes_it_offers() {
    let router = emulator();

    for (why, mode) in UNOFFERED_EGRESS_MODES {
        let case = format!("CreateCluster controlPlaneEgressMode: {why}");
        let name = "egress-mode-create";
        let answer = create(
            &router,
            &request(
                name,
                serde_json::json!({
                    "resourcesVpcConfig": {
                        "subnetIds": ["subnet-aaaa1111", "subnet-bbbb2222"],
                        "controlPlaneEgressMode": mode,
                    },
                }),
            ),
        )
        .await;
        refused_as(&answer, &case, INVALID_PARAMETER, &invalid_egress_mode(mode));
        let read = describe(&router, name).await;
        assert_eq!(
            read.status, 404,
            "case {case:?}: a refused create must leave no cluster, got {read:?}"
        );
    }

    // The SAME member on the operation that CHANGES a cluster's network: the value
    // names no mode there either.
    let cluster = "egress-mode-host";
    let created = create(&router, &minimal_request(cluster)).await;
    assert_eq!(
        created.status, 200,
        "setup: creating {cluster:?} must succeed, got {created:?}"
    );
    describe_when_active(&router, cluster).await;
    let update_uri = format!("/clusters/{}/update-config", encode_label(cluster));

    for (why, mode) in UNOFFERED_EGRESS_MODES {
        let case = format!("UpdateClusterConfig controlPlaneEgressMode: {why}");
        let answer = call(
            &router,
            REGION,
            "POST",
            &update_uri,
            &serde_json::json!({
                "resourcesVpcConfig": { "controlPlaneEgressMode": mode },
            })
            .to_string(),
        )
        .await;
        refused_as(&answer, &case, INVALID_PARAMETER, &invalid_egress_mode(mode));
    }

    // And the accepted side of the same rule: a mode the member documents is served,
    // and the cluster reports it.
    let answer = call(
        &router,
        REGION,
        "POST",
        &update_uri,
        &serde_json::json!({
            "resourcesVpcConfig": { "controlPlaneEgressMode": "CUSTOMER_ROUTED" },
        })
        .to_string(),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case \"UpdateClusterConfig onto a mode this API offers\": expected it to be \
         served, got {answer:?} ({})",
        answer.message()
    );
}

// ---------------------------------------------------------------------------
// POSITIVE CONTROL: the modes the member documents are the ones a create takes.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_documented_egress_modes_are_served_on_a_create() {
    let router = emulator();

    for mode in ["AWS_MANAGED", "CUSTOMER_ROUTED"] {
        let name = format!("egress-{}", mode.to_ascii_lowercase().replace('_', "-"));
        let answer = create(
            &router,
            &request(
                &name,
                serde_json::json!({
                    "resourcesVpcConfig": {
                        "subnetIds": ["subnet-aaaa1111", "subnet-bbbb2222"],
                        "controlPlaneEgressMode": mode,
                    },
                }),
            ),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {mode:?}: a documented egress mode must be served, got {answer:?} ({})",
            answer.message()
        );
        assert_eq!(
            answer.cluster()["resourcesVpcConfig"]["controlPlaneEgressMode"],
            serde_json::json!(mode),
            "case {mode:?}: the cluster must report the mode it was created with, got {}",
            answer.cluster()
        );
    }
}
