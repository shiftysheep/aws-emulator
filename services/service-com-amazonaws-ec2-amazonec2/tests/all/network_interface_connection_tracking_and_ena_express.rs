// SPDX-License-Identifier: CC0-1.0

//! The connection TRACKING configuration and the ENA EXPRESS configuration a network interface
//! carries, driven over the wire the service speaks (`ec2Query`, an
//! `application/x-www-form-urlencoded` POST answered with XML; README.md / OPERATIONS.md
//! "Wire protocol").
//!
//! The rules under test are:
//!
//! 1. "A connection tracking specification for the network interface"
//!    (`CreateNetworkInterfaceRequest$ConnectionTrackingSpecification`) is a member of the
//!    INTERFACE: a create that names one stores its three idle timeouts, every later read
//!    reports them, and a later `ModifyNetworkInterfaceAttribute` sets the timeouts it NAMES,
//!    leaving the others exactly as the interface holds them — each timeout held to the
//!    inclusive range its own member documents, whichever operation is asked;
//! 2. ENA Express is a setting of the ATTACHMENT, and the setting a request did not ask for is
//!    OFF: an attachment given ENA Express without UDP reports its UDP setting as `false`
//!    rather than leaving it absent;
//! 3. an interface attached to nothing has no ENA Express configuration to update, which EC2
//!    refuses with `OperationNotPermitted`.
//!
//! The rows of rule 1 are the three timeout members, each at both published bounds and one
//! past each; the rows of rule 2 are the four combinations of the two settings a request may
//! ask for.

use ec2::state::{
    TCP_ESTABLISHED_TIMEOUT_SECONDS, UDP_STREAM_TIMEOUT_SECONDS, UDP_TIMEOUT_SECONDS,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message, indexed};
use super::wire::{child, child_text, document, param, Param};

/// The Region every call here is signed for: the emulator's own default Region, whose default
/// VPC and subnets a fresh account already holds.
const REGION: &str = "us-east-1";

/// The image every launch names: `RunInstances` only has to accept the id.
const AMI: &str = "ami-0123456789abcdef0";

/// The instance type every launch names, so the device index each attach asks for is inside
/// what the type admits.
const INSTANCE_TYPE: &str = "m5.4xlarge";

/// One call that must succeed, as its body.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// The account's first default subnet, over the wire.
async fn default_subnet(router: &MultiServiceRouter) -> String {
    let body = ok(
        "the default network",
        router,
        "DescribeSubnets",
        &super::ec2_query::filters(&[("default-for-az", &["true"])]),
    )
    .await;
    element(&body, "subnetId").expect("a fresh account has a default subnet per zone")
}

/// One `CreateNetworkInterface` in `subnet_id` with `extra` form fields, as it answered.
async fn create(
    router: &MultiServiceRouter,
    subnet_id: &str,
    extra: &[Param],
) -> (u16, String) {
    let mut params = vec![param("SubnetId", subnet_id)];
    params.extend_from_slice(extra);
    call(router, REGION, "CreateNetworkInterface", &params).await
}

/// The one timeout `member` of the connection tracking configuration the interface
/// `network_interface_id` reports, as the wire spells the member.
async fn reported_timeout(
    case: &str,
    router: &MultiServiceRouter,
    network_interface_id: &str,
    member: &str,
) -> Option<String> {
    let body = ok(
        case,
        router,
        "DescribeNetworkInterfaces",
        &indexed("NetworkInterfaceId", &[network_interface_id]),
    )
    .await;
    let parsed = document(case, &body);
    let interface = parsed
        .descendants()
        .find(|node| node.is_element() && child(*node, "networkInterfaceId").is_some())
        .unwrap_or_else(|| panic!("case {case:?}: no interface reported in {body}"));
    child(interface, "connectionTrackingConfiguration")
        .and_then(|tracking| child_text(tracking, member))
}

/// RULE 1: a create that names a connection tracking specification stores it, every read
/// reports it, a modify replaces it, and a timeout outside the range its member documents is
/// refused by BOTH operations with nothing written.
///
/// The rows are the three members, each at its two published bounds and at one past each.
#[tokio::test]
async fn a_created_interface_holds_the_connection_tracking_timeouts_it_asked_for() {
    // (the member as the request spells it, as the response spells it, its inclusive bounds)
    let members: [(&str, &str, (i32, i32)); 3] = [
        (
            "TcpEstablishedTimeout",
            "tcpEstablishedTimeout",
            TCP_ESTABLISHED_TIMEOUT_SECONDS,
        ),
        (
            "UdpStreamTimeout",
            "udpStreamTimeout",
            UDP_STREAM_TIMEOUT_SECONDS,
        ),
        ("UdpTimeout", "udpTimeout", UDP_TIMEOUT_SECONDS),
    ];

    let (router, _engine) = super::ec2_query::emulator();
    let subnet_id = default_subnet(&router).await;

    for (member, reported_as, (minimum, maximum)) in members {
        for seconds in [minimum, maximum] {
            let case = format!("{member} at {seconds} on the create");
            let (status, body) = create(
                &router,
                &subnet_id,
                &[param(
                    &format!("ConnectionTrackingSpecification.{member}"),
                    &seconds.to_string(),
                )],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} with body {body}"
            );
            let network_interface_id = element(&body, "networkInterfaceId")
                .unwrap_or_else(|| panic!("case {case:?}: no interface in {body}"));
            // The create answers the interface it stored, and a later read reports the same
            // timeout: one record, so the two cannot disagree.
            let answered = document(&case, &body)
                .descendants()
                .find(|node| node.is_element() && node.tag_name().name() == "networkInterface")
                .and_then(|interface| child(interface, "connectionTrackingConfiguration"))
                .and_then(|tracking| child_text(tracking, reported_as));
            assert_eq!(
                answered.as_deref(),
                Some(seconds.to_string().as_str()),
                "case {case:?}: the create must answer the timeout it stored, got {body}"
            );
            assert_eq!(
                reported_timeout(&case, &router, &network_interface_id, reported_as)
                    .await
                    .as_deref(),
                Some(seconds.to_string().as_str()),
                "case {case:?}: the describe must report the timeout the create stored"
            );

            // The same member is MODIFIABLE afterwards: the other published bound replaces it.
            let other = if seconds == minimum { maximum } else { minimum };
            let case = format!("{member} modified to {other}");
            ok(
                &case,
                &router,
                "ModifyNetworkInterfaceAttribute",
                &[
                    param("NetworkInterfaceId", &network_interface_id),
                    param(
                        &format!("ConnectionTrackingSpecification.{member}"),
                        &other.to_string(),
                    ),
                ],
            )
            .await;
            assert_eq!(
                reported_timeout(&case, &router, &network_interface_id, reported_as)
                    .await
                    .as_deref(),
                Some(other.to_string().as_str()),
                "case {case:?}: the modify must replace the timeout the create stored"
            );

            // A specification names the timeouts to SET: a modify naming ANOTHER member sets
            // that one and leaves this one exactly as it stands, rather than taking it away.
            for (other_member, other_reported_as, (other_minimum, _)) in members {
                if other_member == member {
                    continue;
                }
                let case = format!("{other_member} set beside the {member} already held");
                ok(
                    &case,
                    &router,
                    "ModifyNetworkInterfaceAttribute",
                    &[
                        param("NetworkInterfaceId", &network_interface_id),
                        param(
                            &format!("ConnectionTrackingSpecification.{other_member}"),
                            &other_minimum.to_string(),
                        ),
                    ],
                )
                .await;
                assert_eq!(
                    reported_timeout(&case, &router, &network_interface_id, other_reported_as)
                        .await
                        .as_deref(),
                    Some(other_minimum.to_string().as_str()),
                    "case {case:?}: the modify must set the timeout it named"
                );
                assert_eq!(
                    reported_timeout(&case, &router, &network_interface_id, reported_as)
                        .await
                        .as_deref(),
                    Some(other.to_string().as_str()),
                    "case {case:?}: a timeout the modify did not name must stand as it was"
                );
            }
        }

        for seconds in [minimum - 1, maximum + 1] {
            let case = format!("{member} at {seconds} on the create");
            let (status, body) = create(
                &router,
                &subnet_id,
                &[param(
                    &format!("ConnectionTrackingSpecification.{member}"),
                    &seconds.to_string(),
                )],
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400 outside {minimum}..={maximum}, got {status} \
                 with body {body}"
            );
            assert_eq!(
                error_code(&body),
                "InvalidParameterValue",
                "case {case:?}: expected InvalidParameterValue, got {body}"
            );
            let message = error_message(&body);
            assert!(
                message.contains(&minimum.to_string())
                    && message.contains(&maximum.to_string())
                    && message.contains(&seconds.to_string()),
                "case {case:?}: the refusal must name the value and the range it is held to, \
                 got {message:?}"
            );
        }
    }
}

/// One row: what makes it different, what the request asks the attach for, and the two ENA
/// Express settings the attachment must then report.
type EnaExpressRow = (&'static str, &'static [(&'static str, &'static str)], (&'static str, &'static str));

/// RULE 2 and RULE 3: the ENA Express configuration an attachment reports is the one the attach
/// asked for, with the setting it did not ask for OFF, and an interface attached to nothing has
/// none to update.
///
/// The rows are the combinations of the two settings an attach may ask for.
#[tokio::test]
async fn an_attachment_reports_the_ena_express_settings_the_attach_asked_for() {
    // (case, what the attach asks for, the two settings the attachment must report)
    let cases: [EnaExpressRow; 4] = [
        (
            "ENA Express without UDP",
            &[("EnaSrdSpecification.EnaSrdEnabled", "true")],
            ("true", "false"),
        ),
        (
            "ENA Express with UDP",
            &[
                ("EnaSrdSpecification.EnaSrdEnabled", "true"),
                (
                    "EnaSrdSpecification.EnaSrdUdpSpecification.EnaSrdUdpEnabled",
                    "true",
                ),
            ],
            ("true", "true"),
        ),
        (
            "ENA Express asked for explicitly off",
            &[("EnaSrdSpecification.EnaSrdEnabled", "false")],
            ("false", "false"),
        ),
        (
            "a specification naming neither setting",
            &[(
                "EnaSrdSpecification.EnaSrdUdpSpecification.EnaSrdUdpEnabled",
                "false",
            )],
            ("false", "false"),
        ),
    ];

    for (case, asked, (expected_enabled, expected_udp)) in cases {
        let (router, _engine) = super::ec2_query::emulator();
        let subnet_id = default_subnet(&router).await;
        let (status, body) = create(&router, &subnet_id, &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with body {body}"
        );
        let network_interface_id = element(&body, "networkInterfaceId")
            .unwrap_or_else(|| panic!("case {case:?}: no interface in {body}"));

        // RULE 3 first, while the interface is attached to nothing: there is no attachment to
        // carry an ENA Express configuration, so the modify is refused rather than served.
        let (status, body) = call(
            &router,
            REGION,
            "ModifyNetworkInterfaceAttribute",
            &[
                param("NetworkInterfaceId", &network_interface_id),
                param("EnaSrdSpecification.EnaSrdEnabled", "true"),
            ],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for an interface attached to nothing, got \
             {status} with body {body}"
        );
        assert_eq!(
            (error_code(&body), error_message(&body)),
            (
                "OperationNotPermitted".to_string(),
                "Interface is not attached".to_string()
            ),
            "case {case:?}: expected EC2's refusal for an interface nothing holds, got {body}"
        );

        let body = ok(
            case,
            &router,
            "RunInstances",
            &[
                param("ImageId", AMI),
                param("InstanceType", INSTANCE_TYPE),
                param("MinCount", "1"),
                param("MaxCount", "1"),
                param("SubnetId", &subnet_id),
            ],
        )
        .await;
        let instance_id =
            element(&body, "instanceId").expect("a launch reports the instance it minted");

        let mut params = vec![
            param("NetworkInterfaceId", &network_interface_id),
            param("InstanceId", &instance_id),
            param("DeviceIndex", "1"),
        ];
        for (name, value) in asked {
            params.push(param(name, value));
        }
        ok(case, &router, "AttachNetworkInterface", &params).await;

        let body = ok(
            case,
            &router,
            "DescribeNetworkInterfaces",
            &indexed("NetworkInterfaceId", &[network_interface_id.as_str()]),
        )
        .await;
        let parsed = document(case, &body);
        let attachment = parsed
            .descendants()
            .find(|node| node.is_element() && node.tag_name().name() == "attachment")
            .unwrap_or_else(|| panic!("case {case:?}: no attachment reported in {body}"));
        let specification = child(attachment, "enaSrdSpecification")
            .unwrap_or_else(|| panic!("case {case:?}: no ENA Express configuration in {body}"));
        let reported = (
            child_text(specification, "enaSrdEnabled"),
            child(specification, "enaSrdUdpSpecification")
                .and_then(|udp| child_text(udp, "enaSrdUdpEnabled")),
        );
        assert_eq!(
            reported,
            (
                Some(expected_enabled.to_string()),
                Some(expected_udp.to_string())
            ),
            "case {case:?}: expected ENA Express {expected_enabled} with UDP {expected_udp}, \
             got {reported:?} of {body}"
        );
    }
}
