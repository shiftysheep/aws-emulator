// SPDX-License-Identifier: CC0-1.0

//! The tag-key namespace the service keeps for its own tags, asserted on the OTHER path by
//! which a caller offers this service tags: the `Tags` a create carries.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch` with a
//! signed `http::Request` — so what is asserted is what an SDK client sees, not a handler
//! return value.
//!
//! The rule under test, asserted over a SET of inputs rather than one recorded request: a key
//! in the reserved namespace is not a caller's to write, whichever call offers it, so a
//! request asking this service to record one is refused as bad input — in full, including the
//! keys travelling beside it — and records nothing, while a key that merely resembles one of
//! that namespace is an ordinary key. The sibling suite `resource_tag_removals` asserts it on
//! `TagResource`; this one asserts it on every create this service serves that takes `Tags`,
//! so no resource of this service can come to carry a reserved key by any served path.
//!
//! The wire harness and the taggable-kind table are the ones the sibling suites already have:
//! `tests/all/*.rs` are modules of ONE test target, so `router`, `call`, `error_code`, `kinds`,
//! `body_with`, `list_tags`, `pairs` and `seed_destination` come from there rather than being
//! copied.

use http::{Method, StatusCode};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::destination_and_wireless_device_lifecycle::{call, error_code, router};
use super::resource_tags::{body_with, kinds, list_tags, pairs, seed_destination, Kind};

/// The sentence a request naming a key in the service's own namespace is refused with.
/// Spelled out here rather than imported, so a changed sentence fails this suite. The whole
/// sentence is fixed text for this error class: it names no value the request carried.
const RESERVED_TAG_KEY_MESSAGE: &str = "Tag keys beginning with aws: are reserved for system use";

/// The output member each kind's list operation reports its stored resources in, as the model
/// names it — what lets a case assert that a refused create minted NOTHING.
/// Source: `smithy_query(query="operation", operation="ListDestinations,ListWirelessDevices,
/// ListWirelessGateways,ListDeviceProfiles,ListServiceProfiles,ListMulticastGroups,
/// ListFuotaTasks,ListWirelessGatewayTaskDefinitions,ListNetworkAnalyzerConfigurations")`.
fn list_member(resource_type: &str) -> &'static str {
    match resource_type {
        "Destination" => "DestinationList",
        "WirelessDevice" => "WirelessDeviceList",
        "WirelessGateway" => "WirelessGatewayList",
        "DeviceProfile" => "DeviceProfileList",
        "ServiceProfile" => "ServiceProfileList",
        "MulticastGroup" => "MulticastGroupList",
        "FuotaTask" => "FuotaTaskList",
        "WirelessGatewayTaskDefinition" => "TaskDefinitions",
        "NetworkAnalyzerConfiguration" => "NetworkAnalyzerConfigurationList",
        other => panic!("no list member is known for the taggable kind {other:?}"),
    }
}

/// How many resources of `kind` this service holds, as its own list operation reports them —
/// the kind's create path answers the list on `GET`.
async fn stored_count(router: &MultiServiceRouter, kind: &Kind) -> usize {
    let (status, listed) = call(router, Method::GET, kind.uri, None).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "listing {:?}: expected 200 from {}, got {status} {listed}",
        kind.case,
        kind.uri
    );
    listed[list_member(kind.resource_type)]
        .as_array()
        .map_or(0, Vec::len)
}

/// The tag lists a create may NOT carry, each naming a key in the reserved namespace.
///
/// The rows span what the rule generalises over: the prefix alone, the prefix with a suffix,
/// a reserved key travelling after an ordinary one and one travelling before it (so the
/// refusal is of the whole request, not of the first key), and a reserved key the request
/// names twice.
fn reserved_tag_rows() -> Vec<(&'static str, Value)> {
    vec![
        ("the prefix alone", json!([{ "Key": "aws:", "Value": "x" }])),
        (
            "the prefix with a suffix",
            json!([{ "Key": "aws:owner", "Value": "field-ops" }]),
        ),
        (
            "a reserved key after an ordinary one",
            json!([
                { "Key": "ordinary", "Value": "yes" },
                { "Key": "aws:cloudformation:stack-name", "Value": "mine" },
            ]),
        ),
        (
            "a reserved key before an ordinary one",
            json!([
                { "Key": "aws:owner", "Value": "field-ops" },
                { "Key": "ordinary", "Value": "yes" },
            ]),
        ),
        (
            "the same reserved key twice",
            json!([
                { "Key": "aws:owner", "Value": "first" },
                { "Key": "aws:owner", "Value": "last" },
            ]),
        ),
    ]
}

/// A create carrying a key in the reserved namespace is refused as bad input, for EVERY
/// taggable kind this service mints, and mints nothing: the kind's own list reports exactly
/// the resources it reported before the refused call.
#[tokio::test]
async fn a_create_naming_a_reserved_tag_key_is_refused_and_mints_nothing() {
    let router = router();
    let host = "ReservedCreateHostDest";
    seed_destination(&router, host).await;

    for (index, (row, tags)) in reserved_tag_rows().into_iter().enumerate() {
        for kind in kinds(&format!("R{index}"), host) {
            let case = format!("{} / {row}", kind.case);
            let before = stored_count(&router, &kind).await;

            let (status, answered) = call(
                &router,
                Method::POST,
                kind.uri,
                Some(body_with(&kind, &Some(tags.clone()))),
            )
            .await;
            assert_eq!(
                status,
                StatusCode::BAD_REQUEST,
                "case {case:?}: expected 400 from the create, got {status} {answered}"
            );
            assert_eq!(
                error_code(&answered),
                "ValidationException",
                "case {case:?}: expected ValidationException, got {answered}"
            );
            assert_eq!(
                answered["Message"].as_str(),
                Some(RESERVED_TAG_KEY_MESSAGE),
                "case {case:?}: expected Message {RESERVED_TAG_KEY_MESSAGE:?}, got {answered}"
            );
            assert_eq!(
                answered.get("Arn"),
                None,
                "case {case:?}: a refused create answers no resource, got {answered}"
            );

            let after = stored_count(&router, &kind).await;
            assert_eq!(
                after, before,
                "case {case:?}: a refused create must mint nothing, expected {before} stored \
                 resources, got {after}"
            );
        }
    }
}

/// A key that is not in the reserved namespace is recorded by a create like any other: the
/// prefix is a PREFIX, not a substring, and its colon is part of it — so a create carrying
/// only such keys is served and the next read reports exactly them, for every taggable kind.
#[tokio::test]
async fn a_create_naming_a_lookalike_key_is_served_for_every_taggable_kind() {
    let router = router();
    let host = "LookalikeCreateHostDest";
    seed_destination(&router, host).await;

    // The rows differ along HOW the key departs from the reserved namespace: the letters
    // without the colon, the whole prefix somewhere other than the start, and the letters as
    // the tail of a longer word.
    let lookalikes = [
        ("the prefix without its colon", "awsome"),
        ("the prefix not at the start", "my-aws:owner"),
        ("a key whose head only contains the letters", "laws:owner"),
    ];

    for (index, (row, key)) in lookalikes.into_iter().enumerate() {
        for kind in kinds(&format!("L{index}"), host) {
            let case = format!("{} / {row}", kind.case);
            let (status, created) = call(
                &router,
                Method::POST,
                kind.uri,
                Some(body_with(
                    &kind,
                    &Some(json!([{ "Key": key, "Value": "ok" }])),
                )),
            )
            .await;
            assert_eq!(
                status,
                StatusCode::CREATED,
                "case {case:?}: expected 201 from the create, got {status} {created}"
            );
            let arn = created["Arn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no Arn in {created}"))
                .to_string();

            let (status, listed) = list_tags(&router, &arn).await;
            assert_eq!(
                status,
                StatusCode::OK,
                "case {case:?}: expected 200 from ListTagsForResource for {arn}, got {status} \
                 {listed}"
            );
            assert_eq!(
                pairs(&listed["Tags"]),
                vec![(key.to_string(), "ok".to_string())],
                "case {case:?}: expected {key:?} to be recorded, got {listed}"
            );
        }
    }
}

/// No served path records a reserved key on a resource: a create refuses one, a tag write
/// onto the resource a served create minted refuses one too, and the resource's reported tag
/// set carries only the keys the served calls asked for.
#[tokio::test]
async fn no_served_path_records_a_reserved_key_on_a_resource() {
    let router = router();
    let host = "ReservedPathHostDest";
    seed_destination(&router, host).await;
    let kind = kinds("Path", host)
        .into_iter()
        .find(|kind| kind.resource_type == "MulticastGroup")
        .expect("the taggable-kind table covers the multicast group");

    // The create that asks for a reserved key is refused, so the resource is never minted
    // carrying one...
    let (status, answered) = call(
        &router,
        Method::POST,
        kind.uri,
        Some(body_with(
            &kind,
            &Some(json!([
                { "Key": "stage", "Value": "pilot" },
                { "Key": "aws:owner", "Value": "field-ops" },
            ])),
        )),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "case \"create with a reserved key\": expected 400, got {status} {answered}"
    );

    // ...and the create that asks only for ordinary keys is served.
    let (status, created) = call(
        &router,
        Method::POST,
        kind.uri,
        Some(body_with(
            &kind,
            &Some(json!([{ "Key": "stage", "Value": "pilot" }])),
        )),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "case \"create with ordinary keys\": expected 201, got {status} {created}"
    );
    let arn = created["Arn"].as_str().expect("an Arn").to_string();

    // A tag write onto that resource is refused for the same key, in full.
    let (status, answered) = call(
        &router,
        Method::POST,
        &format!("/tags?resourceArn={arn}"),
        Some(json!({ "Tags": [
            { "Key": "owner", "Value": "fleet-a" },
            { "Key": "aws:owner", "Value": "field-ops" },
        ] })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "case \"tag write with a reserved key\": expected 400, got {status} {answered}"
    );
    assert_eq!(
        answered["Message"].as_str(),
        Some(RESERVED_TAG_KEY_MESSAGE),
        "case \"tag write with a reserved key\": expected Message {RESERVED_TAG_KEY_MESSAGE:?}, \
         got {answered}"
    );

    // The reported set is exactly what the served calls asked for: no reserved key, and none
    // of the ordinary keys that travelled beside one.
    let (status, listed) = list_tags(&router, &arn).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "expected 200 from ListTagsForResource for {arn}, got {status} {listed}"
    );
    assert_eq!(
        pairs(&listed["Tags"]),
        vec![("stage".to_string(), "pilot".to_string())],
        "expected only the served create's tag, got {listed}"
    );
}
