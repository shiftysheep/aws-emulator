// SPDX-License-Identifier: CC0-1.0

//! The optional `ClusterId` a tag operation carries, on a request that NAMES the resource it
//! is about.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the router's
//! `dispatch`, using the harness `tests/all/job_flow_lifecycle.rs` owns and the tag helpers
//! `tests/all/resource_tags.rs` owns, so these are the same bytes an SDK client sends.
//! Nothing reaches into the service's state struct: a tag set is only ever written through
//! `AddTags`/`RemoveTags` and read back through `DescribeCluster` or `DescribeStudio`, which
//! is what makes these tests evidence that the responses are computed from persisted state.
//!
//! THE RULE: `ClusterId` is "the ID of the cluster that scopes the tag operation"
//! (`AddTags$ClusterId` / `RemoveTags$ClusterId` doc) — an OPTIONAL member whose target is
//! bounded by `@length {min: 0, max: 256}` and by nothing else
//! (`smithy_query(query="shape", shape="com.amazonaws.emr#ClusterId")`: no `@pattern`) —
//! while `ResourceId` is "the Amazon EMR resource identifier to which tags will be added"
//! (`AddTags$ResourceId` doc). So while the request NAMES a resource this account holds, the
//! scoping member is a hint and not a lookup key: it is neither resolved against the clusters
//! this service holds nor held to the bound its target declares, the call is SERVED with the
//! operation's empty output, and the tags land on — or come off — the resource `ResourceId`
//! names and no other, which the read of each resource reports. Neither operation models any
//! refusal tied to the scoping member resolving.
//!
//! WHERE THE RULE STOPS: the member decides the target only for a `ResourceId` that names
//! neither a cluster nor a Studio, where the session of the scoping cluster is what is looked
//! for — and a call that names no resource at all scopes nothing, so the member is then the
//! only resource id the call carries and is judged as one.
//!
//! WHAT ALREADY PINS PART OF THIS, so the overlap here is deliberate rather than a second
//! copy: `tests/all/identifier_class_refusals.rs` pins the unscoped side of that boundary and,
//! beside it, `AddTags` on a CLUSTER scoped by a value at the member's bound, one past it and
//! far past it; `tests/all/resource_tags.rs` and `tests/all/resource_tag_removal.rs` pin the
//! scoping member on a cluster for the id forms a caller sends. What these two tables add is
//! the rest of the class: `RemoveTags` over the whole span of widths, the STUDIO target on
//! both operations, the forms no cluster id could take (the bare prefix, no identifier form at
//! all, a character no minted id carries, a multi-byte value counted in characters), and the
//! other half of the rule — that a scoped call writes to the resource `ResourceId` names and
//! to NO other resource this account holds, including the cluster a row names as the scope.

use serde_json::{json, Value};

use crate::job_flow_lifecycle::{kept_alive_request, Emr};
use crate::resource_tags::{
    add_tags_ok, assert_tags, create_studio, pair, tag_list, Pair, CLUSTER, STUDIO,
};

/// The widest value the scoping member's target admits, from
/// `smithy_query(query="shape", shape="com.amazonaws.emr#ClusterId")` (`@length` max 256).
const MODELLED_BOUND: usize = 256;

/// The baseline tag every resource below carries before a scoped call is made, so each case
/// also shows the scoped call MERGING beside what the resource already held.
fn baseline() -> Pair {
    pair("owner", Some("data-team"))
}

/// The scoping values a caller sends, each with the case that names it.
///
/// The rows differ along what the rule generalises over: whether the value names a cluster
/// this account holds, the FORM of the value (a minted id, the bare prefix, no identifier
/// form at all, a value carrying a character no minted id carries), its WIDTH either side of
/// the bound the member's target declares and far past it, whether it is empty, and whether
/// its characters are counted the way the modelled constraint counts them.
fn scoping_values(held_cluster: &str) -> Vec<(String, String)> {
    let padded = |width: usize| {
        format!(
            "{held_cluster}{}",
            "Z".repeat(width - held_cluster.chars().count())
        )
    };
    vec![
        (
            "the id of the cluster this account holds".to_string(),
            held_cluster.to_string(),
        ),
        (
            "an id of the minted form no cluster answers to".to_string(),
            "j-ZZZZZZZZZZZZZ".to_string(),
        ),
        ("the bare id prefix".to_string(), "j-".to_string()),
        (
            "a value of no identifier form at all".to_string(),
            "not-a-cluster-id".to_string(),
        ),
        ("an empty value".to_string(), String::new()),
        (
            format!("a value at the modelled bound of {MODELLED_BOUND}"),
            padded(MODELLED_BOUND),
        ),
        (
            "a value one character past the modelled bound".to_string(),
            padded(MODELLED_BOUND + 1),
        ),
        (
            "a value far past the modelled bound".to_string(),
            padded(4_096),
        ),
        (
            "a value carrying a character no minted id carries".to_string(),
            "j-ABCDEF\tGHIJ".to_string(),
        ),
        (
            // 256 three-byte characters: 256 CHARACTERS and 768 bytes, so the value sits AT
            // the bound when it is counted the way the modelled constraint counts it.
            "a multi-byte value the bound counts in characters".to_string(),
            "\u{4e2d}".repeat(MODELLED_BOUND),
        ),
    ]
}

/// Assert `operation` was SERVED: HTTP 200 and the empty output the model declares for it.
fn assert_served(case: &str, operation: &str, status: u16, payload: &Value) {
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to be served with HTTP 200, got {status} with \
         {payload}"
    );
    assert!(
        payload.as_object().is_some_and(serde_json::Map::is_empty),
        "case {case:?}: expected {operation} to answer a body with no members, got {payload}"
    );
}

/// One resource a tag call's `ResourceId` names, and the tag set it must be carrying.
struct Target {
    /// Which read reports this resource's tags, as `tests/all/resource_tags.rs` names it.
    kind: &'static str,
    /// The id the request names the resource by.
    id: String,
    /// The tags the resource carries once the calls made so far have been made.
    expected: Vec<Pair>,
}

/// The two resource kinds a tag call's `ResourceId` names — "a cluster identifier or an
/// Amazon EMR Studio ID" (`AddTags$ResourceId` doc) — each already holding [`baseline`].
async fn targets(emr: &Emr, label: &str) -> Vec<Target> {
    let cluster = emr.run_job_flow(kept_alive_request(label)).await;
    let studio = create_studio(emr, &format!("{label}-studio")).await;
    let mut targets = Vec::new();
    for (kind, id) in [(CLUSTER, cluster), (STUDIO, studio)] {
        add_tags_ok(emr, &format!("{kind} before the scoped calls"), &id, &[baseline()]).await;
        targets.push(Target {
            kind,
            id,
            expected: vec![baseline()],
        });
    }
    targets
}

/// Every resource this account holds carries exactly the tags the calls made so far put on
/// it — the half of the rule that says a scoped call writes to the resource `ResourceId`
/// names and to no other, the cluster a row names as the SCOPE included.
async fn assert_every_target(emr: &Emr, after: &str, targets: &[Target]) {
    for target in targets {
        let case = format!("the {} after {after}", target.kind);
        assert_tags(emr, &case, target.kind, &target.id, &target.expected).await;
    }
}

/// THE RULE on `AddTags`: whatever the scoping `ClusterId` carries, a call whose `ResourceId`
/// names a resource this account holds is served with the empty output and the tag is then
/// listed on that resource — and on that resource only — beside the tags it already carried.
#[tokio::test]
async fn a_scoping_cluster_id_never_decides_a_tag_add_that_names_its_resource() {
    let emr = Emr::new();
    let mut targets = targets(&emr, "scoped-add").await;
    let held_cluster = targets[0].id.clone();
    let rows = scoping_values(&held_cluster);

    for position in 0..targets.len() {
        let kind = targets[position].kind;
        let resource = targets[position].id.clone();
        for (index, (label, scoping)) in rows.iter().enumerate() {
            let case = format!("AddTags on a {kind} scoped by {label}");
            // Key and value differ per resource, so a tag written onto the WRONG resource
            // cannot be mistaken for the one that belongs there.
            let key = format!("{kind}-scope-{index:02}");
            let value = format!("{kind}-{index:02}");
            let (status, payload) = emr
                .call(
                    "AddTags",
                    json!({
                        "ClusterId": scoping,
                        "ResourceId": &resource,
                        "Tags": tag_list(&[pair(&key, Some(value.as_str()))]),
                    }),
                )
                .await;
            assert_served(&case, "AddTags", status, &payload);

            targets[position]
                .expected
                .push(pair(&key, Some(value.as_str())));
            targets[position].expected.sort();
            assert_tags(&emr, &case, kind, &resource, &targets[position].expected).await;
        }
        assert_every_target(&emr, &format!("the scoped adds on the {kind}"), &targets).await;
    }
}

/// THE RULE on `RemoveTags`, the other tag operation carrying the same pair of members: the
/// scoping value decides nothing there either, so each key named by a scoped call comes off
/// the resource `ResourceId` names, every other tag of that resource keeps its value, and no
/// other resource is touched.
#[tokio::test]
async fn a_scoping_cluster_id_never_decides_a_tag_removal_that_names_its_resource() {
    let emr = Emr::new();
    let mut targets = targets(&emr, "scoped-removal").await;
    let held_cluster = targets[0].id.clone();
    let rows = scoping_values(&held_cluster);

    // One tag per row on each resource, so every scoped removal has a key of its own to take
    // off, and the keys of one resource are no keys of the other.
    for target in &mut targets {
        let kind = target.kind;
        let held: Vec<Pair> = (0..rows.len())
            .map(|index| {
                pair(
                    &format!("{kind}-scope-{index:02}"),
                    Some(format!("{kind}-{index:02}").as_str()),
                )
            })
            .collect();
        add_tags_ok(
            &emr,
            &format!("the {kind} before its removals"),
            &target.id,
            &held,
        )
        .await;
        target.expected.extend(held.iter().cloned());
        target.expected.sort();
    }
    assert_every_target(&emr, "the tags to be removed were added", &targets).await;

    for position in 0..targets.len() {
        let kind = targets[position].kind;
        let resource = targets[position].id.clone();
        for (index, (label, scoping)) in rows.iter().enumerate() {
            let case = format!("RemoveTags on a {kind} scoped by {label}");
            let key = format!("{kind}-scope-{index:02}");
            let (status, payload) = emr
                .call(
                    "RemoveTags",
                    json!({
                        "ClusterId": scoping,
                        "ResourceId": &resource,
                        "TagKeys": [&key],
                    }),
                )
                .await;
            assert_served(&case, "RemoveTags", status, &payload);

            targets[position].expected.retain(|(held, _)| *held != key);
            assert_tags(&emr, &case, kind, &resource, &targets[position].expected).await;
        }
        // Every scoped removal took its own key off this resource and left the tag it already
        // carried, so the baseline is what is left of it.
        assert_eq!(
            targets[position].expected,
            vec![baseline()],
            "case \"the {kind} after every scoped removal\": expected only the baseline tag \
             to be left, got {:?}",
            targets[position].expected
        );
        assert_every_target(&emr, &format!("the scoped removals on the {kind}"), &targets).await;
    }
}
