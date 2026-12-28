// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for WHICH VPC peering connections multipath resilience can be allowed on,
//! driven over the wire the service actually speaks (`ec2Query`, through the crate's shared
//! [`super::ec2_query`] harness).
//!
//! The rule under test: "multipath resilience is supported only for inter-Region VPC peering
//! connections between supported Regions"
//! (`CreatePeeringConnectionOptionsRequest$AllowMultipathResilience`), so a request that asks a
//! connection whose two VPCs sit in ONE Region to allow it is refused — with `InvalidParameter`
//! and the sentence EC2 words that refusal in — while the same connection without the option is
//! created and reports multipath resilience `disabled`. A refusal writes nothing: the connection
//! the service refused is not one a later describe reports.
//!
//! Each row of the create table is a distinct input along what that rule generalises over: which
//! Region the accepter VPC is asked for (none at all, the Region the call was made in, and two
//! different other Regions), and what the request asks about multipath resilience (nothing, the
//! flag off, the flag on, the flag on beside the mode, and the mode alone). The modify table is
//! one row per side of a connection that cannot take the option, and one per side of one that
//! can.

use ec2::ops::types::MULTIPATH_RESILIENCE_MODE_VALUES;
use ec2::state::{
    INVALID_PARAMETER, INVALID_PARAMETER_COMBINATION, MULTIPATH_RESILIENCE_MODE_ALWAYS_ON,
    MULTIPATH_RESILIENCE_STATUS_DISABLED, MULTIPATH_RESILIENCE_STATUS_PENDING,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message};
use super::wire::{Param, child, child_text, document, param};

/// The Region every call here is made in, which is where the REQUESTER VPC is.
const REGION: &str = "us-east-1";

/// The sentence EC2 refuses a connection that cannot take the option with — entirely fixed: what
/// is wrong is the connection's own geometry, so it names no id, Region or value.
const NOT_SUPPORTED: &str = "AllowMultipathResilience is not supported for this VPC peering \
                             connection";

/// The code `ModifyVpcPeeringConnectionOptions` words a change the connection does not admit
/// under — the class it refuses the Region and the account of a side's options in too.
const OPERATION_NOT_PERMITTED: &str = "OperationNotPermitted";

/// The sentence EC2 refuses a mode named without the flag that admits it with.
const MODE_WITHOUT_FLAG: &str = "MultipathResilienceMode may only be specified when \
                                 AllowMultipathResilience is set to true.";

/// The mode the modelled `MultipathResilienceMode` enum publishes, read off the model rather than
/// written out here.
fn a_mode() -> &'static str {
    MULTIPATH_RESILIENCE_MODE_VALUES
        .first()
        .copied()
        .expect("the modelled MultipathResilienceMode enum has at least one value")
}

/// One call of `action` made in `region`.
async fn invoke(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    params: &[Param],
) -> (u16, String) {
    call(router, region, action, params).await
}

/// The same call, requiring HTTP 200, and the body it answered.
async fn invoke_ok(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    params: &[Param],
) -> String {
    let (status, body) = invoke(router, region, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action} in {region}, got {status} with body \
         {body}"
    );
    body
}

/// A pair of VPCs of this account to peer, created over the wire in non-overlapping ranges so
/// the create has no reason of its own to record the request as `failed`.
async fn a_pair_of_vpcs(case: &str, router: &MultiServiceRouter) -> (String, String) {
    let mut ids = Vec::new();
    for cidr in ["10.0.0.0/16", "10.1.0.0/16"] {
        let body = invoke_ok(
            case,
            router,
            REGION,
            "CreateVpc",
            &[param("CidrBlock", cidr)],
        )
        .await;
        ids.push(
            element(&body, "vpcId")
                .unwrap_or_else(|| panic!("case {case:?}: CreateVpc answered no id: {body}")),
        );
    }
    (ids[0].clone(), ids[1].clone())
}

/// The `peeringOptions` of one side of the connection a response carries, by member name.
fn side_options(case: &str, body: &str, side: &str) -> Vec<(String, String)> {
    let parsed = document(case, body);
    let item = parsed
        .descendants()
        .find(|node| node.is_element() && child(*node, "requesterVpcInfo").is_some())
        .unwrap_or_else(|| panic!("case {case:?}: no peering connection in {body}"));
    let info = child(item, side)
        .unwrap_or_else(|| panic!("case {case:?}: the connection carries no {side}: {body}"));
    child(info, "peeringOptions")
        .map(|options| {
            options
                .children()
                .filter(|node| node.is_element())
                .map(|node| {
                    (
                        node.tag_name().name().to_string(),
                        node.text().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// One member of a side's reported options.
fn reported(options: &[(String, String)], member: &str) -> Option<String> {
    options
        .iter()
        .find(|(name, _)| name == member)
        .map(|(_, value)| value.clone())
}

/// What a create answers: a connection with the multipath-resilience facts it reports, or the
/// refusal it was answered with.
enum Answer {
    /// HTTP 200, with the connection's own `multipathResilienceStatus`, the requester side's
    /// `allowMultipathResilience` and the mode that side then carries.
    Created {
        /// `VpcPeeringConnection$MultipathResilienceStatus`.
        status: &'static str,
        /// `VpcPeeringConnectionOptionsDescription$AllowMultipathResilience`.
        allows: &'static str,
        /// `$MultipathResilienceMode`, absent for a side that allows none.
        mode: Option<&'static str>,
    },
    /// HTTP 400, with the code and the sentence EC2 answers.
    Refused {
        /// The `Code` of the error element.
        code: &'static str,
        /// The `Message` of the error element, in full.
        message: &'static str,
    },
}

/// One row of the create table.
struct Case {
    /// The case name every assertion of the row quotes.
    name: &'static str,
    /// The `PeerRegion` the request names, or `None` where it names none at all.
    peer_region: Option<&'static str>,
    /// The multipath-resilience members the request carries, with the value each asks for.
    asked: Vec<(&'static str, &'static str)>,
    /// What the service answers.
    answer: Answer,
}

/// A create may allow multipath resilience only on an INTER-REGION connection; it is refused on
/// one whose two VPCs are in the same Region, and a refused create stores nothing.
#[tokio::test]
async fn a_create_allows_multipath_resilience_only_on_an_inter_region_connection() {
    let mode = a_mode();
    let cases = vec![
        Case {
            name: "no peer Region and nothing asked about multipath resilience",
            peer_region: None,
            asked: Vec::new(),
            answer: Answer::Created {
                status: MULTIPATH_RESILIENCE_STATUS_DISABLED,
                allows: "false",
                mode: None,
            },
        },
        Case {
            name: "the Region the call was made in, with the flag off",
            peer_region: Some(REGION),
            asked: vec![("AllowMultipathResilience", "false")],
            answer: Answer::Created {
                status: MULTIPATH_RESILIENCE_STATUS_DISABLED,
                allows: "false",
                mode: None,
            },
        },
        Case {
            name: "no peer Region, so the accepter is in the Region of the call, with the flag on",
            peer_region: None,
            asked: vec![("AllowMultipathResilience", "true")],
            answer: Answer::Refused {
                code: INVALID_PARAMETER,
                message: NOT_SUPPORTED,
            },
        },
        Case {
            name: "the Region the call was made in, with the flag on",
            peer_region: Some(REGION),
            asked: vec![("AllowMultipathResilience", "true")],
            answer: Answer::Refused {
                code: INVALID_PARAMETER,
                message: NOT_SUPPORTED,
            },
        },
        Case {
            name: "the Region the call was made in, with the flag on and the mode named",
            peer_region: Some(REGION),
            asked: vec![
                ("AllowMultipathResilience", "true"),
                ("MultipathResilienceMode", mode),
            ],
            answer: Answer::Refused {
                code: INVALID_PARAMETER,
                message: NOT_SUPPORTED,
            },
        },
        Case {
            name: "the Region the call was made in, with the mode and no flag",
            peer_region: Some(REGION),
            asked: vec![("MultipathResilienceMode", mode)],
            answer: Answer::Refused {
                code: INVALID_PARAMETER_COMBINATION,
                message: MODE_WITHOUT_FLAG,
            },
        },
        Case {
            name: "another Region, with the flag on and no mode",
            peer_region: Some("us-west-2"),
            asked: vec![("AllowMultipathResilience", "true")],
            answer: Answer::Created {
                status: MULTIPATH_RESILIENCE_STATUS_PENDING,
                allows: "true",
                mode: Some(MULTIPATH_RESILIENCE_MODE_ALWAYS_ON),
            },
        },
        Case {
            name: "a Region on another continent, with the flag on and the mode named",
            peer_region: Some("eu-west-1"),
            asked: vec![
                ("AllowMultipathResilience", "true"),
                ("MultipathResilienceMode", mode),
            ],
            answer: Answer::Created {
                status: MULTIPATH_RESILIENCE_STATUS_PENDING,
                allows: "true",
                mode: Some(mode),
            },
        },
        Case {
            name: "another Region, with the flag off",
            peer_region: Some("us-west-2"),
            asked: vec![("AllowMultipathResilience", "false")],
            answer: Answer::Created {
                status: MULTIPATH_RESILIENCE_STATUS_DISABLED,
                allows: "false",
                mode: None,
            },
        },
    ];

    for Case {
        name,
        peer_region,
        asked,
        answer,
    } in cases
    {
        let (router, _engine) = super::ec2_query::emulator();
        let (vpc, peer) = a_pair_of_vpcs(name, &router).await;
        let mut params = vec![param("VpcId", &vpc), param("PeerVpcId", &peer)];
        if let Some(peer_region) = peer_region {
            params.push(param("PeerRegion", peer_region));
        }
        params.extend(asked.iter().map(|(member, value)| {
            param(
                &format!("RequesterPeeringConnectionOptions.{member}"),
                value,
            )
        }));
        let (status, body) = invoke(&router, REGION, "CreateVpcPeeringConnection", &params).await;

        match answer {
            Answer::Created {
                status: expected_status,
                allows,
                mode: expected_mode,
            } => {
                assert_eq!(
                    status, 200,
                    "case {name:?}: expected HTTP 200, got {status} with body {body}"
                );
                let requester = side_options(name, &body, "requesterVpcInfo");
                assert_eq!(
                    reported(&requester, "allowMultipathResilience").as_deref(),
                    Some(allows),
                    "case {name:?}: expected the requester's flag to be {allows:?}, got \
                     {requester:?}"
                );
                assert_eq!(
                    reported(&requester, "multipathResilienceMode").as_deref(),
                    expected_mode,
                    "case {name:?}: expected the requester's mode to be {expected_mode:?}, got \
                     {requester:?}"
                );
                let parsed = document(name, &body);
                let item = parsed
                    .descendants()
                    .find(|node| node.is_element() && child(*node, "requesterVpcInfo").is_some())
                    .unwrap_or_else(|| panic!("case {name:?}: no connection in {body}"));
                assert_eq!(
                    child_text(item, "multipathResilienceStatus").as_deref(),
                    Some(expected_status),
                    "case {name:?}: expected the connection's status to be \
                     {expected_status:?}, got {body}"
                );
                // The connection the create answered is the one the store holds.
                let described = invoke_ok(
                    name,
                    &router,
                    REGION,
                    "DescribeVpcPeeringConnections",
                    &[],
                )
                .await;
                assert_eq!(
                    element(&described, "vpcPeeringConnectionId"),
                    element(&body, "vpcPeeringConnectionId"),
                    "case {name:?}: expected the created connection to be reported, got \
                     {described}"
                );
            }
            Answer::Refused {
                code: expected_code,
                message: expected_message,
            } => {
                assert_eq!(
                    status, 400,
                    "case {name:?}: expected HTTP 400, got {status} with body {body}"
                );
                assert_eq!(
                    error_code(&body),
                    expected_code,
                    "case {name:?}: expected {expected_code}, got {body}"
                );
                assert_eq!(
                    error_message(&body),
                    expected_message,
                    "case {name:?}: expected the sentence EC2 words this refusal in, got {body}"
                );
                // A refused create records NO connection: the describe answers an empty set.
                let described = invoke_ok(
                    name,
                    &router,
                    REGION,
                    "DescribeVpcPeeringConnections",
                    &[],
                )
                .await;
                assert_eq!(
                    element(&described, "vpcPeeringConnectionId"),
                    None,
                    "case {name:?}: a refused create must store no connection, got {described}"
                );
            }
        }
    }
}

/// One row of the modify table: the side whose options are asked for, the Region that side's VPC
/// is in, and whether the connection is one the option can be asked of at all.
struct ModifyCase {
    /// The case name every assertion of the row quotes.
    name: &'static str,
    /// The `PeerRegion` the connection was created with, which decides whether it supports the
    /// option.
    peer_region: &'static str,
    /// The request structure the options travel under.
    side: &'static str,
    /// The Region the side's own VPC is in, which its options are changed from.
    region: &'static str,
    /// Whether the modify is served.
    served: bool,
}

/// `ModifyVpcPeeringConnectionOptions` follows the same rule: neither side of a connection the
/// two VPCs of one Region make can be asked to allow multipath resilience — refused under the
/// class that operation words a change the connection does not admit in — and a refused modify
/// leaves that side's options exactly where they were.
#[tokio::test]
async fn a_modify_allows_multipath_resilience_only_on_an_inter_region_connection() {
    let cases = vec![
        ModifyCase {
            name: "the requester of a same-Region connection",
            peer_region: REGION,
            side: "RequesterPeeringConnectionOptions",
            region: REGION,
            served: false,
        },
        ModifyCase {
            name: "the accepter of a same-Region connection",
            peer_region: REGION,
            side: "AccepterPeeringConnectionOptions",
            region: REGION,
            served: false,
        },
        ModifyCase {
            name: "the requester of an inter-Region connection",
            peer_region: "us-west-2",
            side: "RequesterPeeringConnectionOptions",
            region: REGION,
            served: true,
        },
        ModifyCase {
            name: "the accepter of an inter-Region connection",
            peer_region: "us-west-2",
            side: "AccepterPeeringConnectionOptions",
            region: "us-west-2",
            served: true,
        },
    ];

    for ModifyCase {
        name,
        peer_region,
        side,
        region,
        served,
    } in cases
    {
        let (router, _engine) = super::ec2_query::emulator();
        let (vpc, peer) = a_pair_of_vpcs(name, &router).await;
        let created = invoke_ok(
            name,
            &router,
            REGION,
            "CreateVpcPeeringConnection",
            &[
                param("VpcId", &vpc),
                param("PeerVpcId", &peer),
                param("PeerRegion", peer_region),
            ],
        )
        .await;
        let id = element(&created, "vpcPeeringConnectionId")
            .unwrap_or_else(|| panic!("case {name:?}: no connection id in {created}"));

        let (status, body) = invoke(
            &router,
            region,
            "ModifyVpcPeeringConnectionOptions",
            &[
                param("VpcPeeringConnectionId", &id),
                param(&format!("{side}.AllowMultipathResilience"), "true"),
            ],
        )
        .await;
        let side_element = format!("{}{}", side[..1].to_lowercase(), &side[1..]);
        if served {
            assert_eq!(
                status, 200,
                "case {name:?}: expected HTTP 200, got {status} with body {body}"
            );
            let answered = document(name, &body);
            let block = child(answered.root_element(), &side_element)
                .unwrap_or_else(|| panic!("case {name:?}: the answer carries no {side_element}"));
            assert_eq!(
                child_text(block, "allowMultipathResilience").as_deref(),
                Some("true"),
                "case {name:?}: expected the side to allow multipath resilience, got {body}"
            );
        } else {
            assert_eq!(
                status, 400,
                "case {name:?}: expected HTTP 400, got {status} with body {body}"
            );
            assert_eq!(
                error_code(&body),
                OPERATION_NOT_PERMITTED,
                "case {name:?}: expected {OPERATION_NOT_PERMITTED}, got {body}"
            );
            assert_eq!(
                error_message(&body),
                NOT_SUPPORTED,
                "case {name:?}: expected the sentence EC2 words this refusal in, got {body}"
            );
            // The refused modify changed nothing: the side still allows none.
            let described = invoke_ok(
                name,
                &router,
                REGION,
                "DescribeVpcPeeringConnections",
                &[],
            )
            .await;
            let info = if side.starts_with("Requester") {
                "requesterVpcInfo"
            } else {
                "accepterVpcInfo"
            };
            let options = side_options(name, &described, info);
            assert_eq!(
                reported(&options, "allowMultipathResilience").as_deref(),
                Some("false"),
                "case {name:?}: a refused modify must leave the side's options as they were, \
                 got {options:?}"
            );
        }
    }
}
