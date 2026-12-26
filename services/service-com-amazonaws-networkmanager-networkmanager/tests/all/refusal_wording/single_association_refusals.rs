// SPDX-License-Identifier: CC0-1.0

//! The two refusals a resource that may hold only ONE association answers, across every
//! slice of this service that models such a resource, driven over HTTP through the real
//! router (the harness lives in `crate::global_network_lifecycle`).
//!
//! The rules under test, one per table below:
//!
//! * An associate that would move an ALREADY-ASSOCIATED resource to another device or link
//!   is a failure of the REQUEST against stored state: HTTP 400 `ValidationException` with
//!   `Reason` `Other`, no `Fields` entry, and the sentence `<Subject> <id> has already been
//!   associated.` carrying the identifier the request itself named. It is not the 409
//!   concurrent-state conflict: nothing but a disassociate clears it, so a client that
//!   branches on the modelled `ValidationException` — or on HTTP 400 plus `Reason` — is what
//!   makes it disassociate and retry.
//! * An association that carries no id of its own is addressed THROUGH a global network, and
//!   the refusal that it could not be found reports in `ResourceId` the identifier of the
//!   resource the request named it by (its ARN, or the peer's id), never the global network
//!   id joined to that identifier: `ResourceId` is "The ID of the resource" (`smithy_query
//!   query="shape" shape="ResourceNotFoundException"`), the handle a client echoes, logs or
//!   feeds back into another call, and a joined pair names nothing. The transit gateway
//!   REGISTRATION is the same kind of tie and carries the same rule.
//!
//! Each table's rows differ along what its rule generalises over: every operation that
//! refuses an already-associated resource (`AssociateCustomerGateway`,
//! `AssociateTransitGatewayConnectPeer`, `AssociateConnectPeer`), both identifier forms a
//! subject carries (a foreign EC2 ARN over several partitions, Regions and published id
//! widths, and a minted Connect peer id), both ways a second request can differ from the tie
//! stored (another device; the same device with the link dropped), every tie whose refusal
//! the second rule governs (`DisassociateCustomerGateway`,
//! `DisassociateTransitGatewayConnectPeer`, `DeregisterTransitGateway`, and
//! `DisassociateConnectPeer` as the control that joins nothing), and all three reasons such
//! a call finds no tie (never made, already removed, made in another global network).
//!
//! Nothing reaches into `crate::state` except to put a Connect peer in the store of the
//! service that OWNS Connect peers, exactly as that slice's own suite does: every effect is
//! made and read back through an operation.

use serde_json::{json, Value};

use crate::connect_peer_association_lifecycle as peer_slice;
use crate::customer_gateway_association_lifecycle as gateway_slice;
use crate::device_lifecycle::create_device_ok;
use crate::global_network_lifecycle::{error_code, Emulator};
use crate::link_lifecycle::{create_link_ok, plain_link};
use crate::resource_not_found_message::assert_not_found_body;
use crate::transit_gateway_connect_peer_association_lifecycle as carrier_slice;
use crate::transit_gateway_peering::{own_account, transit_gateway_arn};
use crate::transit_gateway_registration_lifecycle as registration_slice;

/// The `Reason` every refusal of a request against stored state carries: the catch-all of
/// `ValidationExceptionReason` (`UnknownOperation`, `CannotParse`, `FieldValidationFailed`,
/// `Other` — `smithy_query query="shape" shape="ValidationExceptionReason"`).
const REASON_OTHER: &str = "Other";

/// The Region the plain customer gateway ARN of the gateway slice names.
const PLAIN_REGION: &str = "us-west-2";

/// A second Region the rows span, so each rule is asserted on a subject outside the one
/// Region the slices' own suites lead with.
const OTHER_REGION: &str = "eu-central-1";

/// The Region a row of another PARTITION names, paired with that partition as AWS pairs
/// them: `aws-cn` carries the `cn-` Regions.
const CHINA_REGION: &str = "cn-north-1";

/// The resource type a refusal names for a transit gateway registration, the third tie of
/// this service that is addressed through a global network by a foreign ARN and carries no
/// id of its own.
const REGISTRATION_KIND: &str = "transit-gateway-registration";

/// The resource type a refusal names for a customer gateway association, which has no id of
/// its own.
const GATEWAY_ASSOCIATION_KIND: &str = "customer-gateway-association";

/// The resource type a refusal names for a core network Connect peer association.
const PEER_ASSOCIATION_KIND: &str = "connect-peer-association";

/// How a second associate differs from the tie already stored.
///
/// Neither row names a LINK, because a link may only be named with a device it is already
/// associated with and the fixture associates the link with one device: the device a row
/// moves to would be refused for that precondition before the rule under test is reached.
#[derive(Clone, Copy, Debug)]
enum Moved {
    /// It names another device of the same global network.
    AnotherDevice,
    /// It names the same device and drops the link the stored tie holds.
    LinkDropped,
}

/// Assert `body` is the refusal the first rule describes for `subject` `id`.
fn assert_already_associated(case: &str, status: u16, body: &Value, subject: &str, id: &str) {
    let expected = format!("{subject} {id} has already been associated.");
    assert_eq!(
        status, 400,
        "case {case}: expected 400, got {status} with {body}"
    );
    assert_eq!(
        error_code(body),
        "ValidationException",
        "case {case}: expected ValidationException, got {body}"
    );
    assert_eq!(
        body["Message"].as_str(),
        Some(expected.as_str()),
        "case {case}: expected Message {expected:?}, got {body}"
    );
    assert_eq!(
        body["Reason"].as_str(),
        Some(REASON_OTHER),
        "case {case}: expected Reason {REASON_OTHER:?}, got {body}"
    );
    assert!(
        body["Fields"].is_null(),
        "case {case}: a refusal of the request against stored state names no field, got {body}"
    );
}

/// Assert `body` is the missing-resource refusal the second rule describes: the crate's one
/// not-found assertion (status, code, the constant message that kind carries, `ResourceId` and
/// `ResourceType` — `crate::resource_not_found_message::assert_not_found_body`), plus the half
/// this rule adds, that the reported identifier carries nothing of `global_network`.
fn assert_not_found_names(
    case: &str,
    status: u16,
    body: &Value,
    id: &str,
    resource_type: &str,
    global_network: &str,
) {
    assert_not_found_body(case, status, body, id, resource_type);
    let reported = body["ResourceId"].as_str().unwrap_or_default();
    assert!(
        !reported.contains(global_network),
        "case {case}: ResourceId must not carry the global network {global_network}, got {body}"
    );
}

/// A global network with a site, two devices of that site and a link associated with the
/// first device — the objects every row of both tables ties a subject to.
struct Objects {
    network: String,
    first_device: String,
    second_device: String,
    link: String,
}

/// Build [`Objects`] in a fresh global network named `label`.
async fn objects(emulator: &Emulator, label: &str) -> Objects {
    let network = emulator.create_global_network(label).await;
    let site = emulator.create_site(&network, label).await;
    let first_device = create_device_ok(emulator, &network, json!({ "SiteId": site })).await;
    let second_device = create_device_ok(emulator, &network, json!({ "SiteId": site })).await;
    let link = create_link_ok(emulator, &network, &site, &plain_link()).await;
    let (status, body) = emulator
        .post(
            &format!("/global-networks/{network}/link-associations"),
            json!({ "DeviceId": first_device, "LinkId": link }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {label}: AssociateLink expected 200, got {status} with {body}"
    );
    Objects {
        network,
        first_device,
        second_device,
        link,
    }
}

/// The customer gateway ARNs the rows span: the shape most requests carry, and one of
/// another partition, another Region and the shortest published id width.
fn gateway_arns() -> Vec<(&'static str, String)> {
    vec![
        (
            "the plain ARN shape, the longest published id",
            gateway_slice::plain_cgw_arn("0123456789abcdef1"),
        ),
        (
            "another partition and its own Region, the shortest published id",
            gateway_slice::cgw_arn("aws-cn", CHINA_REGION, "210987654321", "0123abcd"),
        ),
    ]
}

/// The transit gateway Connect peer ARNs the rows span, each in the account the emulator
/// runs as: one of the plain Region and the longest published id width, one of another
/// Region and the shortest.
fn carrier_arns() -> Vec<(&'static str, String, &'static str)> {
    let account = own_account();
    vec![
        (
            "a peer of the plain Region, the longest published id",
            carrier_slice::connect_peer_arn("aws", PLAIN_REGION, &account, 0x51, 17),
            PLAIN_REGION,
        ),
        (
            "a peer of another Region, the shortest published id",
            carrier_slice::connect_peer_arn("aws", OTHER_REGION, &account, 0x52, 8),
            OTHER_REGION,
        ),
    ]
}

/// Register, with `network`, the transit gateway a Connect peer of `region` is carried on,
/// distinguished by `index` so no two registrations name one gateway.
async fn register_carrier(emulator: &Emulator, network: &str, region: &str, index: usize) {
    carrier_slice::register_gateway(
        emulator,
        network,
        &transit_gateway_arn("aws", region, &own_account(), index, 17),
    )
    .await;
}

#[tokio::test]
async fn an_already_associated_resource_is_refused_as_a_validation_failure() {
    let emulator = Emulator::new();

    // --- the customer gateways of a global network --------------------------------------
    let gateways = objects(&emulator, "customer gateways").await;
    for region in [PLAIN_REGION, CHINA_REGION] {
        gateway_slice::register_vpn_carrier(&emulator, &gateways.network, region).await;
    }
    for (name, arn) in gateway_arns() {
        let (status, created) = gateway_slice::associate(
            &emulator,
            &gateways.network,
            json!({
                "CustomerGatewayArn": arn,
                "DeviceId": gateways.first_device,
                "LinkId": gateways.link,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {name}: the first associate expected 200, got {status} with {created}"
        );

        for moved in [Moved::AnotherDevice, Moved::LinkDropped] {
            let body = match moved {
                Moved::AnotherDevice => json!({
                    "CustomerGatewayArn": arn,
                    "DeviceId": gateways.second_device,
                }),
                Moved::LinkDropped => json!({
                    "CustomerGatewayArn": arn,
                    "DeviceId": gateways.first_device,
                }),
            };
            let case = format!("AssociateCustomerGateway/{name}/{moved:?}");
            let (status, refused) =
                gateway_slice::associate(&emulator, &gateways.network, body).await;
            assert_already_associated(&case, status, &refused, "Customer gateway", &arn);

            // The refused call rewrote nothing: the stored tie still names the device and
            // the link the first associate asked for.
            let stored = gateway_slice::read_one(&emulator, &gateways.network, &arn)
                .await
                .unwrap_or_else(|| panic!("case {case}: the stored association must survive"));
            assert_eq!(
                (stored["DeviceId"].as_str(), stored["LinkId"].as_str()),
                (
                    Some(gateways.first_device.as_str()),
                    Some(gateways.link.as_str())
                ),
                "case {case}: a refused associate must not rewrite the stored tie, got {stored}"
            );
        }
    }

    // --- the transit gateway Connect peers of a global network ---------------------------
    let carriers = objects(&emulator, "transit gateway connect peers").await;
    for (index, (name, arn, region)) in carrier_arns().into_iter().enumerate() {
        register_carrier(&emulator, &carriers.network, region, 0x90 + index).await;
        carrier_slice::hold_connect_peer(&emulator, &arn);

        let (status, created) = carrier_slice::associate(
            &emulator,
            &carriers.network,
            json!({
                "TransitGatewayConnectPeerArn": arn,
                "DeviceId": carriers.first_device,
                "LinkId": carriers.link,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {name}: the first associate expected 200, got {status} with {created}"
        );

        for moved in [Moved::AnotherDevice, Moved::LinkDropped] {
            let body = match moved {
                Moved::AnotherDevice => json!({
                    "TransitGatewayConnectPeerArn": arn,
                    "DeviceId": carriers.second_device,
                }),
                Moved::LinkDropped => json!({
                    "TransitGatewayConnectPeerArn": arn,
                    "DeviceId": carriers.first_device,
                }),
            };
            let case = format!("AssociateTransitGatewayConnectPeer/{name}/{moved:?}");
            let (status, refused) =
                carrier_slice::associate(&emulator, &carriers.network, body).await;
            assert_already_associated(
                &case,
                status,
                &refused,
                "Transit gateway Connect peer",
                &arn,
            );
        }
    }

    // --- the core network Connect peers of a global network ------------------------------
    // This subject is named by a MINTED id rather than a foreign ARN, so it is the other
    // identifier form the rule spans.
    let fixture = peer_slice::fixture(&emulator, "core network connect peers", 10).await;
    let peer = fixture.peers[0].clone();
    let (status, created) = peer_slice::associate(
        &emulator,
        &fixture.global_network,
        json!({
            "ConnectPeerId": peer,
            "DeviceId": fixture.sited_device,
            "LinkId": fixture.link,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case the Connect peer: the first associate expected 200, got {status} with {created}"
    );
    for moved in [Moved::AnotherDevice, Moved::LinkDropped] {
        let body = match moved {
            Moved::AnotherDevice => json!({
                "ConnectPeerId": peer,
                "DeviceId": fixture.siteless_device,
            }),
            Moved::LinkDropped => json!({
                "ConnectPeerId": peer,
                "DeviceId": fixture.sited_device,
            }),
        };
        let case = format!("AssociateConnectPeer/{moved:?}");
        let (status, refused) =
            peer_slice::associate(&emulator, &fixture.global_network, body).await;
        assert_already_associated(&case, status, &refused, "Connect peer", &peer);
    }
}

#[tokio::test]
async fn a_missing_association_is_reported_by_the_identifier_the_request_named_it_by() {
    let emulator = Emulator::new();

    // Two global networks: every tie is made in the first, so the second is where a request
    // addresses a pair that holds nothing.
    let held = objects(&emulator, "ties held here").await;
    let elsewhere = objects(&emulator, "nothing held here").await;
    for network in [&held.network, &elsewhere.network] {
        for region in [PLAIN_REGION, CHINA_REGION] {
            gateway_slice::register_vpn_carrier(&emulator, network, region).await;
        }
    }

    for (name, arn) in gateway_arns() {
        let (status, created) = gateway_slice::associate(
            &emulator,
            &held.network,
            json!({ "CustomerGatewayArn": arn, "DeviceId": held.first_device }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {name}: the associate expected 200, got {status} with {created}"
        );

        // The tie was made in one global network, so the other holds none for that gateway.
        let case = format!("DisassociateCustomerGateway/{name}/in another global network");
        let (status, refused) =
            gateway_slice::disassociate(&emulator, &elsewhere.network, &arn).await;
        assert_not_found_names(
            &case,
            status,
            &refused,
            &arn,
            GATEWAY_ASSOCIATION_KIND,
            &elsewhere.network,
        );

        let (status, removed) = gateway_slice::disassociate(&emulator, &held.network, &arn).await;
        assert_eq!(
            status, 200,
            "case {name}: the disassociate expected 200, got {status} with {removed}"
        );

        // And once removed the same request is the missing-resource answer too.
        let case = format!("DisassociateCustomerGateway/{name}/already removed");
        let (status, refused) = gateway_slice::disassociate(&emulator, &held.network, &arn).await;
        assert_not_found_names(
            &case,
            status,
            &refused,
            &arn,
            GATEWAY_ASSOCIATION_KIND,
            &held.network,
        );
    }

    // A gateway no associate ever named, on a global network that does exist.
    let never = gateway_slice::plain_cgw_arn("00000000000000fff");
    let (status, refused) = gateway_slice::disassociate(&emulator, &held.network, &never).await;
    assert_not_found_names(
        "DisassociateCustomerGateway/never associated",
        status,
        &refused,
        &never,
        GATEWAY_ASSOCIATION_KIND,
        &held.network,
    );

    // --- the same rule on the transit gateway Connect peer slice --------------------------
    for (index, (name, arn, region)) in carrier_arns().into_iter().enumerate() {
        for (offset, network) in [&held.network, &elsewhere.network].into_iter().enumerate() {
            register_carrier(&emulator, network, region, 0xa0 + index * 2 + offset).await;
        }
        carrier_slice::hold_connect_peer(&emulator, &arn);

        let (status, created) = carrier_slice::associate(
            &emulator,
            &held.network,
            json!({ "TransitGatewayConnectPeerArn": arn, "DeviceId": held.first_device }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {name}: the associate expected 200, got {status} with {created}"
        );

        let case = format!("DisassociateTransitGatewayConnectPeer/{name}/in another global network");
        let (status, refused) =
            carrier_slice::disassociate(&emulator, &elsewhere.network, &arn).await;
        assert_not_found_names(
            &case,
            status,
            &refused,
            &arn,
            carrier_slice::ASSOCIATION_KIND,
            &elsewhere.network,
        );

        let (status, removed) = carrier_slice::disassociate(&emulator, &held.network, &arn).await;
        assert_eq!(
            status, 200,
            "case {name}: the disassociate expected 200, got {status} with {removed}"
        );

        let case = format!("DisassociateTransitGatewayConnectPeer/{name}/already removed");
        let (status, refused) = carrier_slice::disassociate(&emulator, &held.network, &arn).await;
        assert_not_found_names(
            &case,
            status,
            &refused,
            &arn,
            carrier_slice::ASSOCIATION_KIND,
            &held.network,
        );
    }

    // --- and the slice whose association is addressed by the peer alone -------------------
    // `DisassociateConnectPeer` joins nothing: its association is keyed by the peer, so it
    // is the control row — the same rule read off an operation that never had a pair to
    // join reports the same kind of identifier.
    let fixture = peer_slice::fixture(&emulator, "connect peers of a core network", 20).await;
    let peer = fixture.peers[0].clone();
    let (status, refused) = emulator
        .delete(&format!(
            "/global-networks/{}/connect-peer-associations/{peer}",
            fixture.global_network
        ))
        .await;
    assert_not_found_names(
        "DisassociateConnectPeer/never associated",
        status,
        &refused,
        &peer,
        PEER_ASSOCIATION_KIND,
        &fixture.global_network,
    );

    // --- and the registration, the third tie keyed by a global network and a foreign ARN --
    for (index, region) in [PLAIN_REGION, CHINA_REGION].into_iter().enumerate() {
        let gateway = transit_gateway_arn("aws", region, &own_account(), 0xb0 + index, 17);
        let case = format!("DeregisterTransitGateway/a gateway of {region}");

        // Never registered anywhere.
        let (status, refused) = registration_slice::deregister(&emulator, &held.network, &gateway).await;
        assert_not_found_names(
            &format!("{case}/never registered"),
            status,
            &refused,
            &gateway,
            REGISTRATION_KIND,
            &held.network,
        );

        let (status, registered) =
            registration_slice::register(&emulator, &held.network, &gateway).await;
        assert_eq!(
            status, 200,
            "case {case}: RegisterTransitGateway expected 200, got {status} with {registered}"
        );

        // Registered with one global network, so the other holds no registration for it.
        let (status, refused) =
            registration_slice::deregister(&emulator, &elsewhere.network, &gateway).await;
        assert_not_found_names(
            &format!("{case}/in another global network"),
            status,
            &refused,
            &gateway,
            REGISTRATION_KIND,
            &elsewhere.network,
        );

        let (status, removed) =
            registration_slice::deregister(&emulator, &held.network, &gateway).await;
        assert_eq!(
            status, 200,
            "case {case}: DeregisterTransitGateway expected 200, got {status} with {removed}"
        );

        let (status, refused) =
            registration_slice::deregister(&emulator, &held.network, &gateway).await;
        assert_not_found_names(
            &format!("{case}/already deregistered"),
            status,
            &refused,
            &gateway,
            REGISTRATION_KIND,
            &held.network,
        );
    }
}
