// SPDX-License-Identifier: CC0-1.0

//! What an endpoint of either kind reports about its REGISTRATION and about the Availability
//! Zone it is located in, end to end over HTTP.
//!
//! Two rules the cases below pin, each over every endpoint projection the service answers from
//! (the register response, the single read, the batch read and the listing summary):
//!
//! * registering an endpoint COMPLETES within the call that registers it, so the endpoint is
//!   reported `REGISTERED` — "registered and ready to use" — by the register itself and by
//!   every later read of that record, whoever performed the registration (a caller through
//!   RegisterSourceEndpoint / RegisterDestinationEndpoint, or the service itself for a router
//!   resource it manages the endpoint of);
//! * an endpoint located in an Availability Zone reports that zone's ID beside its NAME, the id
//!   being the one AWS publishes for the zone (`<region abbreviation>-az<n>`), and an endpoint
//!   the service places in no zone reports neither member.
//!
//! The rows vary what the rules generalise over: which configuration variant the endpoint
//! carries (and so whether it projects a router resource with a zone at all), which kind of
//! endpoint it is, which Region and which of that Region's published zones the projected
//! resource was created in, and which read path the value is read back through.
//!
//! Nothing here waits on the wall clock: every value under test is in the record the call that
//! wrote it answered with.

use serde_json::{json, Value};

use service_com_amazonaws_mediaconnect_mediaconnect::state as mc;

use crate::flow_lifecycle::{Emulator, REGION};
use crate::router_input_restart::{create_router_input, union};
use crate::router_outputs::{create_router_output, minted_network_interface};

/// One zone of a Region and the zone ID the account's zone inventory pairs it with.
///
/// Source: the zone-id form the AWS documentation publishes — "the ID of the Availability Zone
/// (for example, `use1-az1`)" — over the account's own name/id pairing, which Amazon EC2 owns
/// (`service_com_amazonaws_ec2_amazonec2::state::zone_id_for_zone_name`) and which the case
/// below also reads the rows back against. The rows span a Region whose zone letters run past
/// the usual three, a Region in another geography, a Region whose second letter names no zone
/// (so the third published letter is its third zone), and the Region whose names this account
/// maps out of order — where the id is NOT the letter's position — none of them the zone the
/// issue cited.
type ZoneRow = (&'static str, &'static str, &'static str);

/// The zones the zone-identity cases span. See [`ZoneRow`].
const ZONE_ROWS: &[ZoneRow] = &[
    ("us-east-1", "us-east-1c", "use1-az3"),
    ("us-east-1", "us-east-1f", "use1-az6"),
    ("eu-west-1", "eu-west-1b", "euw1-az2"),
    ("ap-northeast-1", "ap-northeast-1d", "apne1-az3"),
    ("us-west-2", "us-west-2a", "usw2-az2"),
    ("us-west-2", "us-west-2b", "usw2-az1"),
    ("us-west-2", "us-west-2d", "usw2-az4"),
];

/// RegisterSourceEndpoint (`POST /v1/sourceEndpoint`).
async fn register_source_endpoint(emulator: &Emulator, body: Value) -> (u16, Option<String>, Value) {
    emulator.send("POST", "/v1/sourceEndpoint", Some(body)).await
}

/// RegisterDestinationEndpoint (`POST /v1/destinationEndpoint`).
async fn register_destination_endpoint(
    emulator: &Emulator,
    body: Value,
) -> (u16, Option<String>, Value) {
    emulator
        .send("POST", "/v1/destinationEndpoint", Some(body))
        .await
}

/// The four projections of ONE source endpoint: the register response, the single read, the
/// batch read and the listing summary, in that order.
async fn source_endpoint_projections(
    emulator: &Emulator,
    registered: &Value,
    arn: &str,
) -> Vec<(&'static str, Value)> {
    let (_, _, read) = emulator
        .send("GET", &format!("/v1/sourceEndpoint/{arn}"), None)
        .await;
    let (_, _, batch) = emulator
        .send("GET", &format!("/v1/sourceEndpoints?arns={arn}"), None)
        .await;
    let (_, _, listed) = emulator
        .send("POST", "/v1/sourceEndpoints", Some(json!({})))
        .await;
    vec![
        ("the register response", registered["sourceEndpoint"].clone()),
        ("GetSourceEndpoint", read["sourceEndpoint"].clone()),
        ("BatchGetSourceEndpoint", batch["sourceEndpoints"][0].clone()),
        ("ListSourceEndpoints", listed_entry(&listed, "sourceEndpoints", arn)),
    ]
}

/// The four projections of ONE destination endpoint. See [`source_endpoint_projections`].
async fn destination_endpoint_projections(
    emulator: &Emulator,
    registered: &Value,
    arn: &str,
) -> Vec<(&'static str, Value)> {
    let (_, _, read) = emulator
        .send("GET", &format!("/v1/destinationEndpoint/{arn}"), None)
        .await;
    let (_, _, batch) = emulator
        .send("GET", &format!("/v1/destinationEndpoints?arns={arn}"), None)
        .await;
    let (_, _, listed) = emulator
        .send("POST", "/v1/destinationEndpoints", Some(json!({})))
        .await;
    vec![
        (
            "the register response",
            registered["destinationEndpoint"].clone(),
        ),
        ("GetDestinationEndpoint", read["destinationEndpoint"].clone()),
        (
            "BatchGetDestinationEndpoint",
            batch["destinationEndpoints"][0].clone(),
        ),
        (
            "ListDestinationEndpoints",
            listed_entry(&listed, "destinationEndpoints", arn),
        ),
    ]
}

/// The summary a listing reports for `arn`, or `Value::Null` when it lists none.
fn listed_entry(listed: &Value, member: &str, arn: &str) -> Value {
    listed[member]
        .as_array()
        .and_then(|entries| {
            entries
                .iter()
                .find(|entry| entry["arn"].as_str() == Some(arn))
        })
        .cloned()
        .unwrap_or(Value::Null)
}

/// One STANDARD source endpoint configuration over RTP, reachable from a public network.
fn standard_source(name: &str) -> Value {
    union(
        "Standard",
        "standard",
        json!({
            "name": name,
            "sourceNetworkingConfiguration": union(
                "Public",
                "public",
                json!({ "sourceAllowRules": [{ "cidr": "203.0.113.0/24" }] }),
            ),
            "protocolConfiguration": union(
                "Rtp",
                "rtp",
                json!({
                    "destinationIngestPort": 5004,
                    "forwardErrorCorrectionState": "DISABLED",
                }),
            ),
        }),
    )
}

/// One STANDARD destination endpoint configuration over RTP, reachable from a public network.
fn standard_destination(name: &str) -> Value {
    union(
        "Standard",
        "standard",
        json!({
            "name": name,
            "destinationNetworkingConfiguration": union(
                "Public",
                "public",
                json!({ "destinationAllowRules": [{ "cidr": "203.0.113.0/24" }] }),
            ),
            "protocolConfiguration": union(
                "Rtp",
                "rtp",
                json!({
                    "destinationAddress": "198.51.100.33",
                    "destinationIngestPort": 5006,
                    "forwardErrorCorrectionState": "DISABLED",
                }),
            ),
        }),
    )
}

/// Mint one router input in `zone` of `region` whose configuration says the CALLER keeps the
/// destination endpoint, and answer its ARN — the resource a ROUTER INPUT destination endpoint
/// projects, and so the record its zone is read from.
async fn minted_router_input(
    emulator: &Emulator,
    name: &str,
    region: &str,
    zone: &str,
    lifecycle: &str,
) -> String {
    let (status, code, created) = create_router_input(
        emulator,
        json!({
            "name": name,
            "configuration": union(
                "DestinationEndpoint",
                "destinationEndpoint",
                json!({
                    "endpointLifecycleManagement": lifecycle,
                    "sourceTransitDecryption": union("Automatic", "automatic", json!({})),
                }),
            ),
            "maximumBitrate": 20_000_000i64,
            "routingScope": "REGIONAL",
            "tier": "INPUT_20",
            "regionName": region,
            "availabilityZone": zone,
        }),
    )
    .await;
    assert_eq!(
        (status, code.as_deref()),
        (201, None),
        "CreateRouterInput in {zone:?} expected 201, got {status} {code:?}: {created}"
    );
    assert_eq!(
        created["routerInput"]["availabilityZone"].as_str(),
        Some(zone),
        "the router input is created in the zone it was asked for: {created}"
    );
    created["routerInput"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("the minted router input carries its ARN: {created}"))
        .to_string()
}

/// Mint one router output in `zone` of the signing Region and answer its ARN — the resource a
/// ROUTER OUTPUT source endpoint projects.
async fn minted_router_output(emulator: &Emulator, name: &str, zone: &str) -> String {
    let interface_arn = minted_network_interface(emulator, &format!("rni-{name}")).await;
    let (status, code, created) = create_router_output(
        emulator,
        json!({
            "name": name,
            "configuration": union(
                "Standard",
                "standard",
                json!({
                    "networkInterfaceArn": interface_arn,
                    "protocolConfiguration": union(
                        "Rtp",
                        "rtp",
                        json!({ "destinationAddress": "198.51.100.10", "destinationPort": 5004 }),
                    ),
                }),
            ),
            "maximumBitrate": 20_000_000i64,
            "routingScope": "REGIONAL",
            "tier": "OUTPUT_20",
            "availabilityZone": zone,
        }),
    )
    .await;
    assert_eq!(
        (status, code.as_deref()),
        (201, None),
        "CreateRouterOutput in {zone:?} expected 201, got {status} {code:?}: {created}"
    );
    created["routerOutput"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("the minted router output carries its ARN: {created}"))
        .to_string()
}

/// The registration a register performs is COMPLETE when it answers: every projection of the
/// endpoint — the register response itself, the two reads and the listing — reports
/// `REGISTERED`, whichever configuration the endpoint carries and whichever kind it is.
#[tokio::test]
async fn a_registered_endpoint_is_registered_on_every_read_path() {
    let emulator = Emulator::new();
    let router_output_arn = minted_router_output(&emulator, "registered-output", &format!("{REGION}a")).await;
    let router_input_arn = minted_router_input(
        &emulator,
        "registered-input",
        REGION,
        &format!("{REGION}a"),
        mc::ENDPOINT_LIFECYCLE_UNMANAGED,
    )
    .await;

    // The source side: a STANDARD endpoint and one projecting a router output.
    let source_rows: Vec<(&str, Value)> = vec![
        ("a STANDARD source endpoint", standard_source("registered-standard-source")),
        (
            "a source endpoint over a router output",
            union(
                "RouterOutput",
                "routerOutput",
                json!({ "routerOutputArn": router_output_arn }),
            ),
        ),
    ];
    for (case, configuration) in source_rows {
        let (status, code, registered) =
            register_source_endpoint(&emulator, json!({ "configuration": configuration })).await;
        assert_eq!(
            (status, code.as_deref()),
            (201, None),
            "case {case:?}: the register answers 201, got {status} {code:?}: {registered}"
        );
        let arn = registered["sourceEndpoint"]["arn"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        for (projection, endpoint) in source_endpoint_projections(&emulator, &registered, &arn).await
        {
            assert_eq!(
                endpoint["registrationState"].as_str(),
                Some(mc::ENDPOINT_REGISTRATION_STATE_REGISTERED),
                "case {case:?}: {projection} reports the endpoint registered, got {endpoint}"
            );
        }
    }

    // And the destination side, the same two shapes.
    let destination_rows: Vec<(&str, Value)> = vec![
        (
            "a STANDARD destination endpoint",
            standard_destination("registered-standard-destination"),
        ),
        (
            "a destination endpoint over a router input",
            union(
                "RouterInput",
                "routerInput",
                json!({ "routerInputArn": router_input_arn }),
            ),
        ),
    ];
    for (case, configuration) in destination_rows {
        let (status, code, registered) =
            register_destination_endpoint(&emulator, json!({ "configuration": configuration })).await;
        assert_eq!(
            (status, code.as_deref()),
            (201, None),
            "case {case:?}: the register answers 201, got {status} {code:?}: {registered}"
        );
        let arn = registered["destinationEndpoint"]["arn"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        for (projection, endpoint) in
            destination_endpoint_projections(&emulator, &registered, &arn).await
        {
            assert_eq!(
                endpoint["registrationState"].as_str(),
                Some(mc::ENDPOINT_REGISTRATION_STATE_REGISTERED),
                "case {case:?}: {projection} reports the endpoint registered, got {endpoint}"
            );
        }
    }
}

/// The endpoint the SERVICE registers for a router resource whose lifecycle it manages follows
/// the same rule: it is registered by the create that brought it into existence, so the first
/// read of it already reports `REGISTERED`.
#[tokio::test]
async fn an_endpoint_the_service_registers_is_registered_too() {
    let emulator = Emulator::new();
    let router_input_arn = minted_router_input(
        &emulator,
        "managed-input",
        REGION,
        &format!("{REGION}b"),
        mc::ENDPOINT_LIFECYCLE_MANAGED,
    )
    .await;

    let (status, _, listed) = emulator
        .send("POST", "/v1/destinationEndpoints", Some(json!({})))
        .await;
    assert_eq!(status, 200, "the listing answers 200: {listed}");
    let managed = listed["destinationEndpoints"]
        .as_array()
        .and_then(|entries| {
            entries
                .iter()
                .find(|entry| entry["associatedResourceArn"].as_str() == Some(&router_input_arn))
        })
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        managed["lifecycleManagement"].as_str(),
        Some(mc::ENDPOINT_LIFECYCLE_MANAGED),
        "the create registered the endpoint it manages: {listed}"
    );
    assert_eq!(
        managed["registrationState"].as_str(),
        Some(mc::ENDPOINT_REGISTRATION_STATE_REGISTERED),
        "a managed endpoint is registered by the create that minted it: {listed}"
    );
    assert_eq!(
        (
            managed["availabilityZone"].as_str(),
            managed["availabilityZoneId"].as_str(),
        ),
        (Some(format!("{REGION}b").as_str()), Some("use1-az2")),
        "the managed endpoint reports the zone of the router input it projects, by name and by \
         id: {listed}"
    );
}

/// An endpoint located in an Availability Zone reports that zone's ID beside its name, on every
/// projection — the id of the zone the record itself names, not of some other zone.
#[tokio::test]
async fn an_endpoint_reports_the_id_of_the_zone_it_is_located_in() {
    let emulator = Emulator::new();

    for (index, (region, zone, zone_id)) in ZONE_ROWS.iter().enumerate() {
        let router_input_arn = minted_router_input(
            &emulator,
            &format!("zoned-input-{index}"),
            region,
            zone,
            mc::ENDPOINT_LIFECYCLE_UNMANAGED,
        )
        .await;
        let (status, code, registered) = register_destination_endpoint(
            &emulator,
            json!({
                "configuration": union(
                    "RouterInput",
                    "routerInput",
                    json!({ "routerInputArn": router_input_arn }),
                ),
            }),
        )
        .await;
        assert_eq!(
            (status, code.as_deref()),
            (201, None),
            "case {zone:?}: the register answers 201, got {status} {code:?}: {registered}"
        );
        let arn = registered["destinationEndpoint"]["arn"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        for (projection, endpoint) in
            destination_endpoint_projections(&emulator, &registered, &arn).await
        {
            assert_eq!(
                (
                    endpoint["availabilityZone"].as_str(),
                    endpoint["availabilityZoneId"].as_str(),
                ),
                (Some(*zone), Some(*zone_id)),
                "case {zone:?}: {projection} reports the zone and its id, got {endpoint}"
            );
        }
    }
}

/// The source side of the same rule, read against the record the zone comes from: a source
/// endpoint over a router output is located where that output is, and reports the id of THAT
/// zone.
#[tokio::test]
async fn a_source_endpoint_reports_the_zone_identity_of_the_router_output_it_projects() {
    let emulator = Emulator::new();

    // The zones of the signing Region this suite's table names, so the row under test is a
    // zone the issue did not cite as well as the Region's first one.
    for zone in [format!("{REGION}a"), format!("{REGION}c")] {
        let router_output_arn =
            minted_router_output(&emulator, &format!("zoned-output-{zone}"), &zone).await;
        let (status, _, registered) = register_source_endpoint(
            &emulator,
            json!({
                "configuration": union(
                    "RouterOutput",
                    "routerOutput",
                    json!({ "routerOutputArn": router_output_arn.clone() }),
                ),
            }),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {zone:?}: the register answers 201: {registered}"
        );
        let arn = registered["sourceEndpoint"]["arn"]
            .as_str()
            .unwrap_or_default()
            .to_string();

        // The zone the endpoint reports is the router output's own, read from that record.
        let (_, _, router_output) = emulator
            .send("GET", &format!("/v1/routerOutput/{router_output_arn}"), None)
            .await;
        let expected_id = mc::availability_zone_id(&zone);
        assert!(
            expected_id.is_some(),
            "case {zone:?}: the Region publishes this zone, so it has an id"
        );
        for (projection, endpoint) in
            source_endpoint_projections(&emulator, &registered, &arn).await
        {
            assert_eq!(
                endpoint["availabilityZone"],
                router_output["routerOutput"]["availabilityZone"],
                "case {zone:?}: {projection} places the endpoint where its router output is, \
                 got {endpoint}"
            );
            assert_eq!(
                endpoint["availabilityZoneId"].as_str(),
                expected_id.as_deref(),
                "case {zone:?}: {projection} reports the id of that zone, got {endpoint}"
            );
        }
    }
}

/// An endpoint the service places in NO Availability Zone reports neither member: the zone and
/// its id are two spellings of one location, so an endpoint with no location reports neither
/// rather than one of them.
#[tokio::test]
async fn a_standard_endpoint_reports_neither_zone_nor_zone_id() {
    let emulator = Emulator::new();

    let (_, _, source) = register_source_endpoint(
        &emulator,
        json!({ "configuration": standard_source("unplaced-source") }),
    )
    .await;
    let source_arn = source["sourceEndpoint"]["arn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    for (projection, endpoint) in
        source_endpoint_projections(&emulator, &source, &source_arn).await
    {
        assert!(
            endpoint["availabilityZone"].is_null() && endpoint["availabilityZoneId"].is_null(),
            "{projection}: an external peer is placed in no zone, got {endpoint}"
        );
    }

    let (_, _, destination) = register_destination_endpoint(
        &emulator,
        json!({ "configuration": standard_destination("unplaced-destination") }),
    )
    .await;
    let destination_arn = destination["destinationEndpoint"]["arn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    for (projection, endpoint) in
        destination_endpoint_projections(&emulator, &destination, &destination_arn).await
    {
        assert!(
            endpoint["availabilityZone"].is_null() && endpoint["availabilityZoneId"].is_null(),
            "{projection}: an external peer is placed in no zone, got {endpoint}"
        );
    }
}

/// The derivation itself: the id of a zone is the one the account's zone inventory pairs with
/// that zone NAME — read through the component that owns it, so MediaConnect and EC2 cannot
/// place one zone name in two physical zones — and a value that names no zone has no id.
#[test]
fn a_zone_id_is_the_one_the_account_pairs_with_the_zone_name() {
    for (region, zone, zone_id) in ZONE_ROWS {
        let derived = mc::availability_zone_id(zone);
        assert_eq!(
            derived.as_deref(),
            Some(*zone_id),
            "case {zone:?} of {region:?}: expected the zone id {zone_id:?}, got {derived:?}"
        );
        assert_eq!(
            derived,
            service_com_amazonaws_ec2_amazonec2::state::zone_id_for_zone_name(zone),
            "case {zone:?}: the id is the one the owning component reports for that zone name"
        );
    }
    // Rows that name no zone: a Region name, a letter the Region does not publish, and a value
    // that is not a zone name at all.
    for value in ["us-east-1", "ap-northeast-1b", "not-a-zone", ""] {
        let derived = mc::availability_zone_id(value);
        assert_eq!(
            derived, None,
            "case {value:?}: a value that names no zone has no zone id, got {derived:?}"
        );
    }
}
