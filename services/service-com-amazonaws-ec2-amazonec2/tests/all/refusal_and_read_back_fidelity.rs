// SPDX-License-Identifier: CC0-1.0

//! Cover for the refusal classes and read-back facts a batch of unrelated EC2 operations
//! share, driven over the wire the service actually speaks — `ec2Query`, through the crate's
//! shared [`super::ec2_query`] harness.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one recorded case:
//!
//! 1. EVERY REGION AWS EXTENDS WITH LOCAL ZONES LISTS THEM: `DescribeAvailabilityZones` with
//!    `AllAvailabilityZones` reports a `local-zone` zone per zone of every group that Region
//!    publishes, and a Region AWS extends with none reports none.
//! 2. A COPY'S DESTINATION ZONE IS A LOCAL ZONE OF THE REGION THE COPY WAS INITIATED IN:
//!    `CopyImage` serves a destination naming one of them, by name or by id, and refuses
//!    anything else — a standard Availability Zone, a Local Zone of another Region, a value
//!    that is no zone at all — with `InvalidRequest` naming the member.
//! 3. AN ASSOCIATION THAT ALREADY HOLDS IS ANSWERED AS IT STANDS: `AssociateRouteTable` for
//!    the table a subnet is already associated with answers that association's own id, while
//!    another table for the same subnet conflicts.
//! 4. A ONE-OF RULE IS STATED WHOLE: `AssignPrivateIpAddresses` and `AssignIpv6Addresses`
//!    refuse a request naming none of their alternatives and one naming two of them, each
//!    listing the same set of parameters.
//! 5. ONE VIRTUAL PRIVATE GATEWAY ATTACHES ONE VPC: a second VPC is past the GATEWAY's
//!    attachment limit, and the gateway attaches again once it has been detached.
//! 6. A KEY PAIR SURVIVES EVERY REFUSAL OF ITS DELETE, and a request naming an id and a name
//!    that belong to two different pairs deletes neither.
//! 7. ENHANCED NETWORKING FOLLOWS THE VIRTUALIZATION: every HVM image reports
//!    `sriovNetSupport` `simple` whether or not the register asked for it, and `RegisterImage`
//!    refuses a virtualization outside its catalog, an `SriovNetSupport` outside its one value
//!    and NitroTPM on a legacy-BIOS image.
//! 8. A TARGET TAG IS ONE WINDOW'S: `AssociateInstanceEventWindow` refuses a tag another event
//!    window already targets, a key in the namespace AWS reserves, and more tags than a window
//!    may hold.
//! 9. A BATCH AND A CURSOR ARE HELD TO WHAT THE SERVICE SERVES: an unissued `NextToken` and an
//!    over-long id list are refused, and nothing is cancelled.

use std::sync::Arc;

use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, IMAGE_SRIOV_NET_SUPPORT_SIMPLE,
    IMAGE_VIRTUALIZATION_TYPE_HVM, IMAGE_VIRTUALIZATION_TYPE_PARAVIRTUAL, ImageSpec,
    MAX_EVENT_WINDOW_TARGET_TAGS, MAX_SPOT_FLEET_REQUESTS_PER_CANCEL, ZONE_TYPE_LOCAL_ZONE,
    availability_zones_in_region, published_local_zones,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, elements, error_code, error_message};

/// One request's form parameters, as the ec2Query harness takes them.
type Params = Vec<(String, String)>;

/// One instance tag an association target names: its key and its value.
type TargetTag = (String, String);

/// One row of the event-window table: the case, the tags the association names and the
/// sentence it is refused with.
type TagRefusal = (&'static str, Vec<TargetTag>, String);

/// The Region most calls here are signed for: one AWS extends with Local Zones, so a
/// destination naming one of them is a destination this Region has.
const REGION: &str = "us-west-2";

/// One `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// The emulator these tests drive, and the engine its store sits on.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    super::ec2_query::emulator()
}

/// One `action` call signed for `REGION`.
async fn op(router: &MultiServiceRouter, action: &str, params: &[(String, String)]) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// One `action` call that must succeed, answering its body.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[(String, String)]) -> String {
    let (status, body) = op(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// The `name` element of `body`, which must be there.
fn required(case: &str, body: &str, name: &str) -> String {
    element(body, name).unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

// ---------------------------------------------------------------------------
// RULE 1: the Local Zones a Region publishes
// ---------------------------------------------------------------------------

/// Every Region AWS extends with Local Zones reports them, and a Region it extends with none
/// reports none.
///
/// The rows differ along what the rule generalises over: how many groups the Region publishes
/// (two zones in one group, several groups, one group, none) and which part of the world it
/// sits in — including Regions this issue did not cite (`sa-east-1`, `eu-north-1`), read out of
/// the published catalog itself ([`published_local_zones`], AWS's "Local Zones locations").
#[tokio::test]
async fn every_region_aws_extends_with_local_zones_lists_them() {
    let cases = [
        "us-west-2",
        "us-east-1",
        "eu-central-1",
        "eu-north-1",
        "ap-northeast-1",
        "ap-south-1",
        "ap-southeast-1",
        "ap-southeast-2",
        "sa-east-1",
        // Regions AWS publishes no Local Zone for: the other half of the rule.
        "ap-northeast-2",
        "ap-northeast-3",
    ];
    let (router, _engine) = emulator();
    for region in cases {
        let (status, body) = super::ec2_query::call(
            &router,
            region,
            "DescribeAvailabilityZones",
            &[p("AllAvailabilityZones", "true")],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {region:?}: expected HTTP 200, got {status} with body {body}"
        );

        let published = published_local_zones(region);
        let reported: Vec<String> = elements(&body, "zoneName");
        for zone in &published {
            assert!(
                reported.contains(&zone.zone_name),
                "case {region:?}: expected the published Local Zone {} to be reported, got \
                 {reported:?}",
                zone.zone_name
            );
            assert!(
                elements(&body, "zoneId").contains(&zone.zone_id),
                "case {region:?}: expected the Local Zone id {} to be reported, got body {body}",
                zone.zone_id
            );
            assert!(
                zone.zone_name.starts_with(&zone.group_name),
                "case {region:?}: a zone is named for its group, got {zone:?}"
            );
        }
        // Exactly the published Local Zones are reported as local zones: the Region's standard
        // zones are reported beside them and are not of that type.
        let local_zone_count = body.matches(ZONE_TYPE_LOCAL_ZONE).count();
        assert_eq!(
            local_zone_count,
            published.len(),
            "case {region:?}: expected {} local-zone entries, got {local_zone_count} in body \
             {body}",
            published.len()
        );
        let standard = availability_zones_in_region(region);
        assert_eq!(
            reported.len(),
            standard.len() + published.len(),
            "case {region:?}: expected the Region's own zones beside its Local Zones, got \
             {reported:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// RULE 2: CopyImage's destination zone
// ---------------------------------------------------------------------------

/// Seed one AMI of the calling account and answer its id.
fn seed_image(engine: &engine::InMemoryEngine, name: &str) -> String {
    engine.state::<Ec2State>().lock().insert_image(ImageSpec {
        name: name.to_string(),
        description: format!("the destination-zone suite's {name}"),
        ..ImageSpec::default()
    })
}

/// A `CopyImage` request copying `source_id` within this Region, with `extra` beside it.
fn copy_params(name: &str, source_id: &str, extra: Params) -> Params {
    let mut params = vec![
        p("Name", name),
        p("SourceImageId", source_id),
        p("SourceRegion", REGION),
    ];
    params.extend(extra);
    params
}

/// A destination that is NOT a Local Zone of this Region is refused, whichever member named it
/// and whatever kind of value it was.
#[tokio::test]
async fn a_copy_destination_outside_this_regions_local_zones_is_refused() {
    let (router, engine) = emulator();
    let source_id = seed_image(&engine, "copy-destination-source");
    let standard_zone = availability_zones_in_region(REGION)[0].zone_name.clone();
    let standard_zone_id = availability_zones_in_region(REGION)[0].zone_id.clone();
    let elsewhere = published_local_zones("us-east-1")
        .first()
        .cloned()
        .expect("us-east-1 publishes a Local Zone");

    // (case, the member, the value)
    let cases: [(&str, &str, String); 6] = [
        (
            "a standard Availability Zone of this Region",
            "DestinationAvailabilityZone",
            standard_zone,
        ),
        (
            "the id of a standard Availability Zone of this Region",
            "DestinationAvailabilityZoneId",
            standard_zone_id,
        ),
        (
            "a Local Zone of another Region",
            "DestinationAvailabilityZone",
            elsewhere.zone_name.clone(),
        ),
        (
            "the id of a Local Zone of another Region",
            "DestinationAvailabilityZoneId",
            elsewhere.zone_id.clone(),
        ),
        (
            "a value that is no zone at all",
            "DestinationAvailabilityZone",
            "not-a-zone".to_string(),
        ),
        (
            "a zone of a Region that publishes none",
            "DestinationAvailabilityZone",
            "ap-northeast-3-xyz-1a".to_string(),
        ),
    ];

    for (index, (case, member, value)) in cases.into_iter().enumerate() {
        let (status, body) = op(
            &router,
            "CopyImage",
            &copy_params(
                &format!("copy-refused-{index}"),
                &source_id,
                vec![p(member, value.clone())],
            ),
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "InvalidRequest"),
            "case {case:?}: expected InvalidRequest for {value:?}, got {status} with body {body}"
        );
        assert_eq!(
            error_message(&body),
            format!("The {member} parameter does not specify a Local Zone."),
            "case {case:?}: expected the refusal to name the member, got {}",
            error_message(&body)
        );
    }
}

/// A destination naming one of this Region's own Local Zones is SERVED, by name or by id, and
/// the snapshots backing the copy report that zone — the one observable difference between a
/// copy placed in a Local Zone and a regional one.
#[tokio::test]
async fn a_copy_into_one_of_this_regions_local_zones_is_served() {
    let (router, engine) = emulator();
    let source_id = seed_image(&engine, "local-zone-copy-source");
    let local = published_local_zones(REGION);
    assert!(
        local.len() > 1,
        "this Region publishes more than one Local Zone, got {local:?}"
    );

    // (case, the member, the value, the zone the copy is placed in)
    let cases: Vec<(String, &str, String, String)> = vec![
        (
            format!("the Local Zone {} by name", local[0].zone_name),
            "DestinationAvailabilityZone",
            local[0].zone_name.clone(),
            local[0].zone_name.clone(),
        ),
        (
            format!("the Local Zone {} by id", local[1].zone_id),
            "DestinationAvailabilityZoneId",
            local[1].zone_id.clone(),
            local[1].zone_name.clone(),
        ),
    ];

    for (index, (case, member, value, placed_in)) in cases.into_iter().enumerate() {
        let body = ok(
            &case,
            &router,
            "CopyImage",
            &copy_params(
                &format!("copy-served-{index}"),
                &source_id,
                vec![p(member, value)],
            ),
        )
        .await;
        let image_id = required(&case, &body, "imageId");

        // The copy's backing snapshots are IN that zone, read back through the describe that
        // reports a snapshot rather than off the response.
        let described = ok(
            &case,
            &router,
            "DescribeImages",
            &[p("ImageId.1", image_id.clone())],
        )
        .await;
        let snapshot_ids = elements(&described, "snapshotId");
        assert!(
            !snapshot_ids.is_empty(),
            "case {case:?}: the copy restores a snapshot, got {described}"
        );
        for snapshot_id in snapshot_ids {
            let snapshot = ok(
                &case,
                &router,
                "DescribeSnapshots",
                &[p("SnapshotId.1", snapshot_id.clone())],
            )
            .await;
            assert_eq!(
                element(&snapshot, "availabilityZone").as_deref(),
                Some(placed_in.as_str()),
                "case {case:?}: expected {snapshot_id} in {placed_in}, got {snapshot}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// RULE 3: the association a subnet already has
// ---------------------------------------------------------------------------

/// `AssociateRouteTable` for the table a subnet is already associated with answers THAT
/// association, while another table for the same subnet conflicts.
///
/// The rows differ along the size of the network and how many subnets share the table, so no
/// row is the specification.
#[tokio::test]
async fn associating_the_table_a_subnet_already_uses_answers_that_association() {
    let (router, _engine) = emulator();
    // (case, the VPC's block, the subnets' blocks)
    let cases: [(&str, &str, &[&str]); 2] = [
        ("one subnet", "10.80.0.0/16", &["10.80.1.0/24"]),
        (
            "two subnets sharing the table",
            "10.81.0.0/16",
            &["10.81.1.0/24", "10.81.2.0/24"],
        ),
    ];

    for (case, vpc_cidr, subnet_cidrs) in cases {
        let vpc = ok(case, &router, "CreateVpc", &[p("CidrBlock", vpc_cidr)]).await;
        let vpc_id = required(case, &vpc, "vpcId");
        let table = ok(case, &router, "CreateRouteTable", &[p("VpcId", &vpc_id)]).await;
        let route_table_id = required(case, &table, "routeTableId");

        for subnet_cidr in subnet_cidrs {
            let subnet = ok(
                case,
                &router,
                "CreateSubnet",
                &[p("VpcId", &vpc_id), p("CidrBlock", *subnet_cidr)],
            )
            .await;
            let subnet_id = required(case, &subnet, "subnetId");
            let associate = [
                p("RouteTableId", &route_table_id),
                p("SubnetId", &subnet_id),
            ];

            let first = ok(case, &router, "AssociateRouteTable", &associate).await;
            let association_id = required(case, &first, "associationId");

            // The SAME pair again: the association already holds, so the call answers its id
            // and its state rather than refusing or minting a second record.
            let again = ok(case, &router, "AssociateRouteTable", &associate).await;
            assert_eq!(
                element(&again, "associationId").as_deref(),
                Some(association_id.as_str()),
                "case {case:?}: expected the association that already holds, got {again}"
            );
            assert_eq!(
                element(&again, "state").as_deref(),
                element(&first, "state").as_deref(),
                "case {case:?}: expected the stored association's own state, got {again}"
            );

            // The table reports ONE association for that subnet, not one per call.
            let read = ok(
                case,
                &router,
                "DescribeRouteTables",
                &[p("RouteTableId.1", &route_table_id)],
            )
            .await;
            let for_subnet = read.matches(subnet_id.as_str()).count();
            assert_eq!(
                for_subnet, 1,
                "case {case:?}: expected one association for {subnet_id}, got {read}"
            );

            // ANOTHER table for the same subnet is the conflict the rule keeps.
            let other = ok(case, &router, "CreateRouteTable", &[p("VpcId", &vpc_id)]).await;
            let other_table_id = required(case, &other, "routeTableId");
            let (status, body) = op(
                &router,
                "AssociateRouteTable",
                &[
                    p("RouteTableId", &other_table_id),
                    p("SubnetId", &subnet_id),
                ],
            )
            .await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "Resource.AlreadyAssociated"),
                "case {case:?}: expected another table to conflict, got {status} with {body}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// RULE 4: the one-of rule of the two address assignments
// ---------------------------------------------------------------------------

/// Neither of the two assignments assigns anything when the request names none of its
/// alternatives or more than one of them, and each states the WHOLE rule.
#[tokio::test]
async fn an_address_assignment_states_its_one_of_rule_whole() {
    let (router, _engine) = emulator();
    let case = "the interface the assignments are made on";
    let vpc = ok(case, &router, "CreateVpc", &[p("CidrBlock", "10.82.0.0/16")]).await;
    let vpc_id = required(case, &vpc, "vpcId");
    let subnet = ok(
        case,
        &router,
        "CreateSubnet",
        &[p("VpcId", &vpc_id), p("CidrBlock", "10.82.1.0/24")],
    )
    .await;
    let subnet_id = required(case, &subnet, "subnetId");
    let interface = ok(
        case,
        &router,
        "CreateNetworkInterface",
        &[p("SubnetId", &subnet_id)],
    )
    .await;
    let interface_id = required(case, &interface, "networkInterfaceId");

    // (case, the action, the members beside the interface, the code, the sentence)
    let cases: Vec<(&str, &str, Params, &str, String)> = vec![
        (
            "private addresses: neither the set nor a count",
            "AssignPrivateIpAddresses",
            Vec::new(),
            "InvalidParameter",
            "One of privateIpAddressSet or privateIpAddressCount or ipv4PrefixSet or \
             ipv4PrefixCount must be specified."
                .to_string(),
        ),
        (
            "private addresses: an address AND a count",
            "AssignPrivateIpAddresses",
            vec![
                p("PrivateIpAddress.1", "10.82.1.20"),
                p("SecondaryPrivateIpAddressCount", "1"),
            ],
            "InvalidParameterCombination",
            "Only one of privateIpAddressSet or privateIpAddressCount or ipv4PrefixSet or \
             ipv4PrefixCount can be specified."
                .to_string(),
        ),
        (
            "IPv6 addresses: neither the set nor a count",
            "AssignIpv6Addresses",
            Vec::new(),
            "InvalidParameterCombination",
            "Exactly one of ipv6Addresses or ipv6AddressCount or ipv6PrefixSet or \
             ipv6PrefixCount must be specified."
                .to_string(),
        ),
        (
            "IPv6 addresses: an address AND a count",
            "AssignIpv6Addresses",
            vec![
                p("Ipv6Addresses.1", "2600:1f13:cfe:3600::10"),
                p("Ipv6AddressCount", "1"),
            ],
            "InvalidParameterCombination",
            "Only one of ipv6Addresses or ipv6AddressCount or ipv6PrefixSet or ipv6PrefixCount \
             can be specified."
                .to_string(),
        ),
    ];

    for (case, action, members, code, sentence) in cases {
        let mut params = vec![p("NetworkInterfaceId", &interface_id)];
        params.extend(members);
        let (status, body) = op(&router, action, &params).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, code),
            "case {case:?}: expected {code}, got {status} with body {body}"
        );
        assert_eq!(
            error_message(&body),
            sentence,
            "case {case:?}: unexpected sentence, got {}",
            error_message(&body)
        );
    }

    // Nothing was assigned by any of them: the interface still holds only the primary address
    // it was created with, and no IPv6 address at all.
    let read = ok(
        case,
        &router,
        "DescribeNetworkInterfaces",
        &[p("NetworkInterfaceId.1", &interface_id)],
    )
    .await;
    assert_eq!(
        elements(&read, "privateIpAddress").len(),
        2,
        "the refused assignments must assign nothing, got {read}"
    );
    assert!(
        elements(&read, "ipv6Address").is_empty(),
        "the refused assignments must assign no IPv6 address, got {read}"
    );
}

// ---------------------------------------------------------------------------
// RULE 5: one virtual private gateway attaches one VPC
// ---------------------------------------------------------------------------

/// A gateway already attached to a VPC is past its ATTACHMENT LIMIT, and attaches again once
/// it has been detached.
#[tokio::test]
async fn a_second_vpc_is_past_the_vpn_gateways_attachment_limit() {
    let (router, _engine) = emulator();
    let case = "a gateway and two VPCs";
    let first_vpc = required(
        case,
        &ok(case, &router, "CreateVpc", &[p("CidrBlock", "10.83.0.0/16")]).await,
        "vpcId",
    );
    let second_vpc = required(
        case,
        &ok(case, &router, "CreateVpc", &[p("CidrBlock", "10.84.0.0/16")]).await,
        "vpcId",
    );
    let gateway = required(
        case,
        &ok(case, &router, "CreateVpnGateway", &[p("Type", "ipsec.1")]).await,
        "vpnGatewayId",
    );

    ok(
        case,
        &router,
        "AttachVpnGateway",
        &[p("VpnGatewayId", &gateway), p("VpcId", &first_vpc)],
    )
    .await;

    let (status, body) = op(
        &router,
        "AttachVpnGateway",
        &[p("VpnGatewayId", &gateway), p("VpcId", &second_vpc)],
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "VpnGatewayAttachmentLimitExceeded"),
        "case {case:?}: expected the gateway's attachment limit, got {status} with {body}"
    );
    assert_eq!(
        error_message(&body),
        "You've reached the limit on the number of VPCs that can be attached to the specified \
         virtual private gateway.",
        "case {case:?}: unexpected sentence, got {}",
        error_message(&body)
    );

    // The refusal wrote nothing: the gateway still attaches the first VPC and no other.
    let read = ok(
        case,
        &router,
        "DescribeVpnGateways",
        &[p("VpnGatewayId.1", &gateway)],
    )
    .await;
    assert_eq!(
        elements(&read, "vpcId"),
        vec![first_vpc.clone()],
        "case {case:?}: expected the first VPC attached and nothing else, got {read}"
    );

    // Detached, the gateway attaches the second VPC: the limit is on what it HOLDS.
    ok(
        case,
        &router,
        "DetachVpnGateway",
        &[p("VpnGatewayId", &gateway), p("VpcId", &first_vpc)],
    )
    .await;
    ok(
        case,
        &router,
        "AttachVpnGateway",
        &[p("VpnGatewayId", &gateway), p("VpcId", &second_vpc)],
    )
    .await;
}

// ---------------------------------------------------------------------------
// RULE 6: DeleteKeyPair's identifiers
// ---------------------------------------------------------------------------

/// Create one key pair and answer `(id, name)`.
async fn key_pair(case: &str, router: &MultiServiceRouter, name: &str) -> (String, String) {
    let body = ok(case, router, "CreateKeyPair", &[p("KeyName", name)]).await;
    (
        required(case, &body, "keyPairId"),
        required(case, &body, "keyName"),
    )
}

/// Whether the account still holds a key pair of `key_pair_id`.
async fn holds_key_pair(router: &MultiServiceRouter, key_pair_id: &str) -> bool {
    let (status, body) = op(
        router,
        "DescribeKeyPairs",
        &[p("KeyPairId.1", key_pair_id)],
    )
    .await;
    status == 200 && elements(&body, "keyPairId").contains(&key_pair_id.to_string())
}

/// Every form of `DeleteKeyPair` the service cannot act on leaves both key pairs where they
/// were — whether it is refused for the FORM of what it named, or served as the no-op a
/// request naming no stored pair is.
#[tokio::test]
async fn delete_key_pair_leaves_the_pairs_it_cannot_name() {
    let (router, _engine) = emulator();
    let case = "two key pairs of this Region";
    let (first_id, first_name) = key_pair(case, &router, "delete-key-pair-first").await;
    let (second_id, second_name) = key_pair(case, &router, "delete-key-pair-second").await;

    // (case, the members, the expected status, the code, the sentence)
    let refusals: Vec<(&str, Params, u16, &str, String)> = vec![
        (
            "an id of another resource's prefix",
            vec![p("KeyPairId", "kp-0123456789abcdef0")],
            400,
            "InvalidParameterValue",
            "Invalid id: \"kp-0123456789abcdef0\" (expecting \"key-...\")".to_string(),
        ),
        (
            "an id that is no id at all",
            vec![p("KeyPairId", "not-an-id")],
            400,
            "InvalidParameterValue",
            "Invalid id: \"not-an-id\" (expecting \"key-...\")".to_string(),
        ),
        (
            "neither a name nor an id",
            Vec::new(),
            400,
            "MissingParameter",
            "The request must contain either the parameter keyName or keyPairId".to_string(),
        ),
    ];
    for (case, members, status_wanted, code, sentence) in refusals {
        let (status, body) = op(&router, "DeleteKeyPair", &members).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (status_wanted, code),
            "case {case:?}: expected {code}, got {status} with body {body}"
        );
        assert_eq!(
            error_message(&body),
            sentence,
            "case {case:?}: unexpected sentence, got {}",
            error_message(&body)
        );
    }

    // A name and an id that belong to TWO different key pairs name the pair the ID names: an id
    // names one key pair for as long as it exists, so the name beside it narrows nothing — the
    // id's pair is the one removed, and the pair that name belongs to is untouched.
    let body = ok(
        "a name and an id of different pairs",
        &router,
        "DeleteKeyPair",
        &[p("KeyPairId", &first_id), p("KeyName", &second_name)],
    )
    .await;
    assert_eq!(
        element(&body, "keyPairId").as_deref(),
        Some(first_id.as_str()),
        "the delete reports the key pair its id named, got {body}"
    );
    assert!(
        !holds_key_pair(&router, &first_id).await,
        "the key pair the id named must be gone"
    );
    assert!(
        holds_key_pair(&router, &second_id).await,
        "the key pair the NAME belongs to must be untouched"
    );

    // The pair's own id and name together name it too, and a second delete of a pair the
    // account no longer holds is the no-op EC2 serves rather than a refusal.
    let body = ok(
        "the pair's own id and name",
        &router,
        "DeleteKeyPair",
        &[p("KeyPairId", &first_id), p("KeyName", &first_name)],
    )
    .await;
    assert!(
        element(&body, "keyPairId").is_none(),
        "a delete that removed no key pair reports none, got {body}"
    );
    assert!(
        holds_key_pair(&router, &second_id).await,
        "the pair beside it must still be untouched"
    );
}

// ---------------------------------------------------------------------------
// RULE 7: what a registered image reports and what a register refuses
// ---------------------------------------------------------------------------

/// A `RegisterImage` request for an Amazon EBS-backed AMI, with `extra` beside the members
/// every row carries.
fn register_params(name: &str, extra: Params) -> Params {
    let mut params = vec![
        p("Name", name),
        p("RootDeviceName", "/dev/xvda"),
        p("Architecture", "x86_64"),
    ];
    params.extend(extra);
    params
}

/// Enhanced networking is a fact of the VIRTUALIZATION: every HVM image reports it whether or
/// not the register asked for it, and a paravirtual one reports only what it was given.
#[tokio::test]
async fn an_hvm_image_reports_enhanced_networking_whether_or_not_it_was_asked_for() {
    let (router, _engine) = emulator();
    // (case, the virtualization, what the register asked for, what the describe must report)
    let cases: [(&str, &str, Option<&str>, Option<&str>); 3] = [
        (
            "an HVM image registered with simple",
            IMAGE_VIRTUALIZATION_TYPE_HVM,
            Some(IMAGE_SRIOV_NET_SUPPORT_SIMPLE),
            Some(IMAGE_SRIOV_NET_SUPPORT_SIMPLE),
        ),
        (
            "an HVM image registered without it",
            IMAGE_VIRTUALIZATION_TYPE_HVM,
            None,
            Some(IMAGE_SRIOV_NET_SUPPORT_SIMPLE),
        ),
        (
            "a paravirtual image, which offers no such interface",
            IMAGE_VIRTUALIZATION_TYPE_PARAVIRTUAL,
            None,
            None,
        ),
    ];

    for (index, (case, virtualization, asked_for, reported)) in cases.into_iter().enumerate() {
        let mut extra = vec![p("VirtualizationType", virtualization)];
        if let Some(asked_for) = asked_for {
            extra.push(p("SriovNetSupport", asked_for));
        }
        let body = ok(
            case,
            &router,
            "RegisterImage",
            &register_params(&format!("sriov-read-back-{index}"), extra),
        )
        .await;
        let image_id = required(case, &body, "imageId");
        let described = ok(
            case,
            &router,
            "DescribeImages",
            &[p("ImageId.1", image_id.clone())],
        )
        .await;
        assert_eq!(
            element(&described, "sriovNetSupport").as_deref(),
            reported,
            "case {case:?}: unexpected enhanced networking for {image_id}, got {described}"
        );
    }
}

/// What a register cannot honour is refused, and no AMI is stored for it.
#[tokio::test]
async fn a_register_refuses_what_an_image_cannot_be() {
    let (router, _engine) = emulator();
    // (case, the members beside the common ones, the code, the sentence)
    let cases: Vec<(&str, Params, &str, String)> = vec![
        (
            "a virtualization outside hvm | paravirtual",
            vec![p("VirtualizationType", "xen")],
            "InvalidParameterValue",
            "Invalid value 'xen' for virtualizationType.".to_string(),
        ),
        (
            "another word for a virtualization",
            vec![p("VirtualizationType", "HVM")],
            "InvalidParameterValue",
            "Invalid value 'HVM' for virtualizationType.".to_string(),
        ),
        (
            "enhanced networking outside its one value",
            vec![
                p("VirtualizationType", IMAGE_VIRTUALIZATION_TYPE_HVM),
                p("SriovNetSupport", "advanced"),
            ],
            "InvalidParameterValue",
            "Invalid value 'advanced' for sriovNetSupport.".to_string(),
        ),
        (
            "NitroTPM on an image that boots a legacy BIOS",
            vec![
                p("VirtualizationType", IMAGE_VIRTUALIZATION_TYPE_HVM),
                p("BootMode", "legacy-bios"),
                p("TpmSupport", "v2.0"),
            ],
            "InvalidParameterValue",
            "Invalid bootMode value 'legacy-bios' for tpmSupport.".to_string(),
        ),
    ];

    for (index, (case, extra, code, sentence)) in cases.into_iter().enumerate() {
        let name = format!("register-refused-{index}");
        let (status, body) = op(&router, "RegisterImage", &register_params(&name, extra)).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, code),
            "case {case:?}: expected {code}, got {status} with body {body}"
        );
        assert_eq!(
            error_message(&body),
            sentence,
            "case {case:?}: unexpected sentence, got {}",
            error_message(&body)
        );
        // Nothing was registered: no AMI of this account carries the name the request sent.
        let described = ok(
            case,
            &router,
            "DescribeImages",
            &super::ec2_query::filters(&[("name", &[name.as_str()])]),
        )
        .await;
        assert!(
            elements(&described, "imageId").is_empty(),
            "case {case:?}: a refused register must store no AMI, got {described}"
        );
    }

    // NitroTPM is settable at the register of a UEFI image, and only there: the modify of an
    // image attribute names no attribute it can write when it is asked for TpmSupport.
    let body = ok(
        "a UEFI image with NitroTPM",
        &router,
        "RegisterImage",
        &register_params(
            "register-nitro-tpm",
            vec![
                p("VirtualizationType", IMAGE_VIRTUALIZATION_TYPE_HVM),
                p("BootMode", "uefi"),
                p("TpmSupport", "v2.0"),
            ],
        ),
    )
    .await;
    let image_id = required("a UEFI image with NitroTPM", &body, "imageId");
    let (status, body) = op(
        &router,
        "ModifyImageAttribute",
        &[
            p("ImageId", &image_id),
            p("Attribute", "tpmSupport"),
            p("Value", "v2.0"),
        ],
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "InvalidParameterCombination"),
        "a modify of TpmSupport names no attribute this action writes, got {status} with {body}"
    );
    assert_eq!(
        error_message(&body),
        "No attributes specified.",
        "unexpected sentence, got {}",
        error_message(&body)
    );
}

// ---------------------------------------------------------------------------
// RULE 8: a target tag belongs to one event window
// ---------------------------------------------------------------------------

/// Create one event window and answer its id.
async fn event_window(case: &str, router: &MultiServiceRouter, name: &str) -> String {
    let body = ok(
        case,
        router,
        "CreateInstanceEventWindow",
        &[p("Name", name), p("CronExpression", "* 0-4 * * 1")],
    )
    .await;
    required(case, &body, "instanceEventWindowId")
}

/// The form fields naming `tags` as an association target.
fn tag_target(tags: &[TargetTag]) -> Params {
    let mut params = Params::new();
    for (index, (key, value)) in tags.iter().enumerate() {
        params.push(p(
            &format!("AssociationTarget.InstanceTag.{}.Key", index + 1),
            key.clone(),
        ));
        params.push(p(
            &format!("AssociationTarget.InstanceTag.{}.Value", index + 1),
            value.clone(),
        ));
    }
    params
}

/// A tag another window already targets, a key in the namespace AWS reserves and more tags
/// than a window may hold are each refused, and the window is left as it was.
#[tokio::test]
async fn an_event_window_target_tag_is_one_windows() {
    let (router, _engine) = emulator();
    let case = "two event windows";
    let held = event_window(case, &router, "event-window-holding-the-tag").await;
    let other = event_window(case, &router, "event-window-asking-for-it").await;

    let tag = |key: &str, value: &str| (key.to_string(), value.to_string());
    let targeted = vec![tag("Stage", "production")];
    let mut params = vec![p("InstanceEventWindowId", &held)];
    params.extend(tag_target(&targeted));
    ok(case, &router, "AssociateInstanceEventWindow", &params).await;

    let too_many: Vec<TargetTag> = (0..=MAX_EVENT_WINDOW_TARGET_TAGS)
        .map(|index| tag(&format!("Key{index}"), "value"))
        .collect();

    // (case, the tags the second window asks for, the sentence)
    let cases: Vec<TagRefusal> = vec![
        (
            "a tag the other window already targets",
            targeted.clone(),
            format!("The instance tag 'Stage=production' is already associated with the event window '{held}'."),
        ),
        (
            "a key in the namespace AWS reserves",
            vec![tag("aws:cloudformation:stack-name", "a-stack")],
            "Value ( aws:cloudformation:stack-name ) for parameter key is invalid. Tag keys \
             starting with 'aws:' are reserved for internal use"
                .to_string(),
        ),
        (
            "one tag more than a window may hold",
            too_many,
            format!(
                "The event window cannot be associated with more than \
                 {MAX_EVENT_WINDOW_TARGET_TAGS} instance tags."
            ),
        ),
    ];

    for (case, tags, sentence) in cases {
        let mut params = vec![p("InstanceEventWindowId", &other)];
        params.extend(tag_target(&tags));
        let (status, body) = op(&router, "AssociateInstanceEventWindow", &params).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "InvalidParameterValue"),
            "case {case:?}: expected InvalidParameterValue, got {status} with body {body}"
        );
        assert_eq!(
            error_message(&body),
            sentence,
            "case {case:?}: unexpected sentence, got {}",
            error_message(&body)
        );
        // The window that asked is untouched: no refused association writes a target.
        let read = ok(
            case,
            &router,
            "DescribeInstanceEventWindows",
            &[p("InstanceEventWindowId.1", &other)],
        )
        .await;
        assert!(
            !read.contains("Stage"),
            "case {case:?}: a refused association must write nothing, got {read}"
        );
    }

    // A tag of its own IS served, so what the rule refuses is the CONFLICT and not the form.
    let mut params = vec![p("InstanceEventWindowId", &other)];
    params.extend(tag_target(&[tag("Stage", "staging")]));
    ok(case, &router, "AssociateInstanceEventWindow", &params).await;
}

// ---------------------------------------------------------------------------
// RULE 9: a cursor this service did not issue, and a batch past the bound
// ---------------------------------------------------------------------------

/// An unissued `NextToken` is refused with the member's own code, quoting the token; and a
/// batch past the documented maximum is refused before anything is cancelled.
#[tokio::test]
async fn an_unissued_cursor_and_an_oversized_batch_are_refused() {
    let (router, _engine) = emulator();

    // Every shape of a token this service did not issue.
    let tokens = [
        "not-a-token",
        "0",
        "cG9vbC0wMTIzNDU2Nzg5YWJjZGVmMA==",
    ];
    for token in tokens {
        let (status, body) = op(
            &router,
            "DescribePublicIpv4Pools",
            &[p("NextToken", token)],
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "InvalidNextToken"),
            "case {token:?}: expected InvalidNextToken, got {status} with body {body}"
        );
        assert_eq!(
            error_message(&body),
            format!("Next token '{token}' is invalid"),
            "case {token:?}: expected the refusal to quote the token, got {}",
            error_message(&body)
        );
    }

    // One id past the documented maximum: refused for the whole call, with nothing cancelled.
    let ids: Params = (0..=MAX_SPOT_FLEET_REQUESTS_PER_CANCEL)
        .map(|index| {
            p(
                &format!("SpotFleetRequestId.{}", index + 1),
                format!("sfr-0123456789abcdef{index:02x}"),
            )
        })
        .chain([p("TerminateInstances", "true")])
        .collect();
    let (status, body) = op(&router, "CancelSpotFleetRequests", &ids).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "InvalidParameterValue"),
        "a batch past the maximum is refused, got {status} with body {body}"
    );
    assert_eq!(
        error_message(&body),
        format!(
            "The maximum number of Spot Fleet requests that can be specified is \
             {MAX_SPOT_FLEET_REQUESTS_PER_CANCEL}."
        ),
        "unexpected sentence, got {}",
        error_message(&body)
    );
    assert!(
        element(&body, "successfulFleetRequestSet").is_none()
            && element(&body, "unsuccessfulFleetRequestSet").is_none(),
        "a refused batch cancels nothing, got {body}"
    );
}
