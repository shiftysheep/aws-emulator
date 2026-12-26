// SPDX-License-Identifier: CC0-1.0

//! The Availability Zone a REGISTRATION may name, for each kind of target a target group holds.
//!
//! The rule under test: **a target whose zone its own RESOURCE fixes carries no zone of the
//! caller's, so a registration that names `AvailabilityZone` for one is refused with HTTP 400
//! `ValidationError` naming the group's target type and registers nothing; a target that is a
//! bare ADDRESS takes the zone the request names for it, which a later read reports; and a target
//! the member has ONE supported value for reports that value whether or not the request named
//! it.**
//!
//! The grounds are the member's own documentation
//! (`smithy_query(query="doc",shape="TargetDescription",member="AvailabilityZone")`): "this
//! parameter is not supported if the target type of the target group is `instance` or `alb`",
//! while "if the target type is `ip` and the IP address is in a subnet of the VPC for the target
//! group, the Availability Zone is automatically detected and this parameter is optional. If the
//! IP address is outside the VPC, this parameter is required." The model declares the member on
//! `TargetDescription` and states no dependency on the group's `TargetType`, so the boundary
//! validator passes the combination and the handler is the only gate; the sentence the refusal
//! states is recorded behaviour, with the target type as its one variable part.
//!
//! `RegisterTargets` models `InvalidTargetException` beside `TargetGroupNotFoundException` and
//! `TooManyTargetsException` (`smithy_query(query="operation",operation="RegisterTargets")`) —
//! none of them a refusal of a MEMBER's value — so a value this API cannot accept is its own
//! `ValidationError`.
//!
//! The rows differ along what the rule generalises over: the target type of the group (each one
//! the member is unsupported for, the one it is documented for, and the one whose targets are
//! invoked rather than reached, where the member has a single supported value), whether the
//! registration names a zone at all, and a member carrying nothing — which states no zone, so it
//! names no override. The refusal is read with `DescribeTargetHealth`, which must report no
//! registration for a refused request and the zone the target type fixes for a registration that
//! named none.
//!
//! The wire harness (`emulator`, `action`, `call`, `p`, `account`, `REGION`) is
//! `provisioning_loop`'s, the create is `target_group_health_check_port`'s (`create_group`) and
//! the reading of a refusal's sentence (`message`) is `trust_store_lifecycle`'s; nothing here
//! restates them.

use crate::provisioning_loop::{account, action, call, emulator, p, REGION};
use crate::target_group_health_check_port::create_group;
use crate::trust_store_lifecycle::message;
use smithy_server_runtime::MultiServiceRouter;

/// The error code this service answers an input its own documented rules refuse with.
const VALIDATION_ERROR: &str = "ValidationError";

/// A zone of the Region every call here is signed for.
const ZONE: &str = "us-west-2a";

/// One row: the group's target type, the protocol and port it is created with, whether a
/// registration of it may name a zone, and the zone a registration that names NONE reports.
struct Row {
    case: &'static str,
    target_type: &'static str,
    /// The protocol a target group of this target type carries
    /// (`CreateTargetGroupInput$Protocol`: an `alb` target group's is `TCP`), and `None` for a
    /// target type whose targets are invoked rather than reached over the network, which carries
    /// neither a protocol nor a port nor a VPC.
    protocol: Option<&'static str>,
    port: Option<&'static str>,
    /// Whether the member is one a target of this kind of group HAS.
    zone_supported: bool,
    /// The `AvailabilityZone` a read reports for a registration that NAMED none: the one value
    /// the target type fixes where it fixes one, and nothing where the zone is the request's to
    /// name.
    zone_without_one_named: Option<&'static str>,
}

const ROWS: &[Row] = &[
    // "This parameter is not supported if the target type of the target group is instance or
    // alb."
    Row {
        case: "an instance target group",
        target_type: "instance",
        protocol: Some("HTTP"),
        port: Some("80"),
        zone_supported: false,
        zone_without_one_named: None,
    },
    Row {
        case: "an Application Load Balancer target group",
        target_type: "alb",
        protocol: Some("TCP"),
        port: Some("80"),
        zone_supported: false,
        zone_without_one_named: None,
    },
    // The target type the member is documented FOR: a bare address sits in no zone of its own,
    // so the request is what places it — and a registration that names none reports none.
    Row {
        case: "an ip target group",
        target_type: "ip",
        protocol: Some("HTTP"),
        port: Some("80"),
        zone_supported: true,
        zone_without_one_named: None,
    },
    // "If the target type is `lambda`, this parameter is optional and the only supported value is
    // `all`": a function is invoked rather than reached in a zone, so the member is not the
    // caller's setting there but the one value the target type fixes — reported whether or not
    // the request named it.
    Row {
        case: "a lambda target group",
        target_type: "lambda",
        protocol: None,
        port: None,
        zone_supported: true,
        zone_without_one_named: Some("all"),
    },
];

impl Row {
    /// The id a target of this row's target type is written as
    /// (`TargetDescription$Id`: an instance id, an IP address, or the ARN of an Application Load
    /// Balancer).
    fn target_id(&self) -> String {
        match self.target_type {
            "instance" => "i-0123456789abcdef0".to_string(),
            "ip" => "10.0.4.17".to_string(),
            "lambda" => format!(
                "arn:aws:lambda:{REGION}:{}:function:zone-target",
                account()
            ),
            _ => format!(
                "arn:aws:elasticloadbalancing:{REGION}:{}:loadbalancer/app/zone-target/\
                 0123456789abcdef",
                account()
            ),
        }
    }
}

/// Create the target group `row` describes and answer its ARN, through the crate's one create
/// helper ([`create_group`]).
async fn create_target_group(router: &MultiServiceRouter, name: &str, row: &Row) -> String {
    let mut fields = vec![p("TargetType", row.target_type)];
    // A target type whose targets are INVOKED is in no network and speaks no protocol, so its
    // group names neither a protocol nor a port nor a VPC.
    if let (Some(protocol), Some(port)) = (row.protocol, row.port) {
        fields.push(p("Protocol", protocol));
        fields.push(p("Port", port));
        fields.push(p("VpcId", "vpc-12345678"));
    }
    create_group(router, row.case, name, &fields).await
}

/// Register one target, naming `zone` as its `AvailabilityZone` where the row carries one.
async fn register(
    router: &MultiServiceRouter,
    group: &str,
    id: &str,
    zone: Option<&str>,
) -> crate::provisioning_loop::Reply {
    let mut form = action("RegisterTargets");
    form.push(p("TargetGroupArn", group));
    form.push(p("Targets.member.1.Id", id));
    if let Some(zone) = zone {
        form.push(p("Targets.member.1.AvailabilityZone", zone));
    }
    call(router, &form).await
}

/// The target ids `DescribeTargetHealth` reports for `group`, beside the zone each carries.
async fn registered(
    router: &MultiServiceRouter,
    group: &str,
) -> Vec<(String, Option<String>)> {
    let mut form = action("DescribeTargetHealth");
    form.push(p("TargetGroupArn", group));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "setup: DescribeTargetHealth must answer 200, got {} {}",
        reply.status, reply.body
    );
    crate::provisioning_loop::members(&reply.body, "TargetHealthDescriptions")
        .iter()
        .filter_map(|description| {
            let id = crate::provisioning_loop::first_text(description, "Id")?;
            Some((
                id,
                crate::provisioning_loop::first_text(description, "AvailabilityZone"),
            ))
        })
        .collect()
}

/// RULE: a registration may name a zone exactly for a target the group's own target type does not
/// already place, and a refused registration stores nothing.
#[tokio::test]
async fn a_registration_names_a_zone_only_where_the_target_type_does_not_place_it() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let (router, _engine) = emulator();
        let group = create_target_group(&router, &format!("zone-target-{index}"), row).await;
        let id = row.target_id();

        // A registration that names a zone: refused for a target the group's target type places,
        // and stored for one it does not — in the zone the request named, or at the one value the
        // target type fixes where it fixes one.
        let reply = register(&router, &group, &id, Some(ZONE)).await;
        if row.zone_supported {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: expected the registration to be served, got {} code {} body {}",
                reply.status,
                reply.error_code(),
                reply.body
            );
            let held = registered(&router, &group).await;
            let expected = row.zone_without_one_named.unwrap_or(ZONE).to_string();
            assert_eq!(
                held,
                vec![(id.clone(), Some(expected.clone()))],
                "case {case:?}: expected the target registered in {expected:?}, got {held:?}"
            );

            // And the same registration with NO zone named: the member is optional there, so the
            // registration stands — reporting the value the target type fixes, and no zone at all
            // where the zone was the request's to name.
            let (router, _engine) = emulator();
            let group =
                create_target_group(&router, &format!("zone-target-none-{index}"), row).await;
            let reply = register(&router, &group, &id, None).await;
            assert_eq!(
                reply.status, 200,
                "case {case:?}: expected a registration naming no zone to be served, got {} code \
                 {} body {}",
                reply.status,
                reply.error_code(),
                reply.body
            );
            let held = registered(&router, &group).await;
            assert_eq!(
                held,
                vec![(
                    id.clone(),
                    row.zone_without_one_named.map(str::to_string)
                )],
                "case {case:?}: expected the registration to report \
                 {:?} with no zone named, got {held:?}",
                row.zone_without_one_named
            );
            continue;
        }
        assert_eq!(
            (reply.status, reply.error_code().as_str()),
            (400, VALIDATION_ERROR),
            "case {case:?}: expected 400 {VALIDATION_ERROR}, got {} code {} body {}",
            reply.status,
            reply.error_code(),
            reply.body
        );
        let read = message(&reply);
        let expected = format!(
            "If the target type is {}, you cannot override the Availability Zone",
            row.target_type
        );
        assert_eq!(
            read, expected,
            "case {case:?}: expected the refusal to state {expected:?}, got {read:?}"
        );
        let held = registered(&router, &group).await;
        assert!(
            held.is_empty(),
            "case {case:?}: a refused registration must store nothing, got {held:?}"
        );

        // The same target registered WITHOUT a zone is accepted, so what the refusal was about is
        // the member and not the target.
        let reply = register(&router, &group, &id, None).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected the registration naming no zone to be served, got {} code \
             {} body {}",
            reply.status,
            reply.error_code(),
            reply.body
        );
        let held = registered(&router, &group).await;
        assert_eq!(
            held.len(),
            1,
            "case {case:?}: expected the one registration the request made, got {held:?}"
        );

        // And a member carrying NOTHING states no zone, so it is no override either — an
        // awsQuery request can carry a member with nothing in it.
        let reply = register(&router, &group, &id, Some("")).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected a registration whose zone member states nothing to be \
             served, got {} code {} body {}",
            reply.status,
            reply.error_code(),
            reply.body
        );
    }
}
