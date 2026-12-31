// SPDX-License-Identifier: CC0-1.0

//! Which attribute WRITES a target group accepts, for the two rules whose refusals are about
//! the collection rather than about one value — over the wire, through the router.
//!
//! RULE 1: **a target group whose `TargetType` is `alb` keeps the attribute collection it was
//! created with. Its target is another load balancer, which applies its own settings to
//! everything that follows, so the settings of the group in between are not a caller's to
//! change: every `ModifyTargetGroupAttributes` write on such a group is refused with
//! `InvalidConfigurationRequest`, naming the attribute the request carried and the target type
//! the group holds, and its attributes read back unchanged — while the same write on a group of
//! another target type is accepted. The `target_health_state.unhealthy.*` pair is a step
//! further: such a group does not carry it AT ALL, so a write of it is the refusal an attribute
//! no group of this shape has earns, naming the group's own protocol.**
//!
//! RULE 2: **what the load balancer does with the connections it HOLDS to an unhealthy target
//! is one decision, so the two attributes that state it — the termination of those connections
//! and the grace period they are kept for — cannot both be enabled: a collection that would
//! leave `target_health_state.unhealthy.connection_termination.enabled` at `true` beside a
//! non-zero `target_health_state.unhealthy.draining_interval_seconds` is refused with
//! `InvalidConfigurationRequest` naming both keys, and the same interval written together with
//! the termination turned off is accepted.**
//!
//! Neither rule is in the Smithy model's own text — `TargetGroupAttribute` is an unconstrained
//! key/value pair — so both are recorded behaviour, and the refusals carry the service's own
//! wording with the attribute key, the target type and the protocol taken from the request and
//! the group.
//!
//! The rows span what each rule generalises over: for rule 1, the attribute written (one of
//! every family a group of this shape carries, including a write of the value the group already
//! holds) crossed with the target type (`alb` against `ip`); for rule 2, which of the pair the
//! request names, the value it names it at (the zero that disables the interval, a span inside
//! its range and its published maximum) and whether the other key of the pair is turned off in
//! the same request.
//!
//! The wire harness and the group creator/attribute reader come from
//! `all/target_group_attributes_and_modification.rs` and `all/provisioning_loop.rs`; nothing
//! here restates them.

use std::collections::BTreeMap;

use smithy_server_runtime::MultiServiceRouter;

use crate::provisioning_loop::{action, call, emulator, p, Reply};
use crate::target_group_attributes_and_modification::{
    create_target_group, described_attributes, unescaped,
};

/// The awsQuery code a configuration no target group of this shape can hold is refused with
/// (`InvalidConfigurationRequestException`), and the status it is answered under.
const INVALID_CONFIGURATION: &str = "InvalidConfigurationRequest";
const REFUSED_STATUS: u16 = 400;

/// The two attributes of rule 2, written out here rather than read from the crate so the KEYS
/// the service holds the request to are under test and not only their propagation.
const TERMINATION: &str = "target_health_state.unhealthy.connection_termination.enabled";
const DRAINING_INTERVAL: &str = "target_health_state.unhealthy.draining_interval_seconds";

/// The fields of a TCP target group of each target type rule 1 is read across: the one whose
/// targets are load balancers, and one whose targets are addresses.
const ALB_TYPE_GROUP: [(&str, &str); 4] = [
    ("Protocol", "TCP"),
    ("Port", "80"),
    ("VpcId", "vpc-0a1b2c3d4e5f60071"),
    ("TargetType", "alb"),
];
const IP_TYPE_GROUP: [(&str, &str); 4] = [
    ("Protocol", "TCP"),
    ("Port", "80"),
    ("VpcId", "vpc-0a1b2c3d4e5f60071"),
    ("TargetType", "ip"),
];

/// Write `writes` onto the target group `arn` names and answer the reply, whatever it is.
async fn write_attributes(
    router: &MultiServiceRouter,
    arn: &str,
    writes: &[(&str, &str)],
) -> Reply {
    let mut form = action("ModifyTargetGroupAttributes");
    form.push(p("TargetGroupArn", arn));
    for (index, (key, value)) in writes.iter().enumerate() {
        let position = index + 1;
        form.push(p(&format!("Attributes.member.{position}.Key"), key));
        form.push(p(&format!("Attributes.member.{position}.Value"), value));
    }
    call(router, &form).await
}

/// The `(status, code, message)` of a refusal, as a caller reads it.
fn refusal(reply: &Reply) -> (u16, String, String) {
    (
        reply.status,
        reply.error_code(),
        unescaped(&reply.text("Message").unwrap_or_default()),
    )
}

/// The message a write of an attribute an `alb`-type group holds at its own value is refused
/// with: the attribute the request named and the target type the group carries.
fn immutable_message(key: &str) -> String {
    format!("The value of '{key}' cannot be modified for target groups with target type 'alb'")
}

/// The message a write of an attribute no group of this shape carries is refused with: the
/// group's own protocol and the attribute the request named.
fn unsupported_message(protocol: &str, key: &str) -> String {
    format!("A target group with {protocol} protocol does not support the attribute {key}")
}

#[tokio::test]
async fn an_alb_type_target_group_keeps_the_attributes_it_was_created_with() {
    let (router, _engine) = emulator();

    // (the case, the attribute written, the value, whether the `alb`-type group carries the
    // attribute at all)
    let rows: &[(&str, &str, &str, bool)] = &[
        (
            "the recorded write: a deregistration delay",
            "deregistration_delay.timeout_seconds",
            "45",
            true,
        ),
        ("sticky sessions", "stickiness.enabled", "true", true),
        (
            "cross-zone load balancing",
            "load_balancing.cross_zone.enabled",
            "true",
            true,
        ),
        (
            "an unhealthy-state routing requirement",
            "target_group_health.unhealthy_state_routing.minimum_healthy_targets.count",
            "2",
            true,
        ),
        (
            // Even the value the group already holds: what is refused is the WRITE.
            "the very value the group already carries",
            "deregistration_delay.timeout_seconds",
            "300",
            true,
        ),
        (
            // The pair a group whose targets are load balancers does not carry at all.
            "the unhealthy connection termination such a group has no attribute for",
            TERMINATION,
            "false",
            false,
        ),
        (
            "the unhealthy draining interval beside it",
            DRAINING_INTERVAL,
            "300",
            false,
        ),
    ];

    for (index, (case, key, value, carried)) in rows.iter().enumerate() {
        let targeted =
            create_target_group(&router, &format!("albtype-{index}"), &ALB_TYPE_GROUP).await;
        let before = described_attributes(&router, &targeted).await;

        let reply = write_attributes(&router, &targeted, &[(key, value)]).await;
        let expected = if *carried {
            immutable_message(key)
        } else {
            unsupported_message("TCP", key)
        };
        assert_eq!(
            refusal(&reply),
            (
                REFUSED_STATUS,
                INVALID_CONFIGURATION.to_string(),
                expected.clone()
            ),
            "case {case:?}: expected {REFUSED_STATUS} {INVALID_CONFIGURATION} {expected:?}, got \
             {}",
            reply.body
        );
        assert_eq!(
            described_attributes(&router, &targeted).await,
            before,
            "case {case:?}: a refused write must leave every attribute as it was"
        );

        // The same write on a group whose targets are addresses is accepted, so what the rule
        // is about is the target type and not the attribute.
        let addressed =
            create_target_group(&router, &format!("iptype-{index}"), &IP_TYPE_GROUP).await;
        // A write of the draining interval alone is the pair rule 2 refuses, so the control
        // write turns the termination off beside it.
        let control: Vec<(&str, &str)> = if *key == DRAINING_INTERVAL {
            vec![(TERMINATION, "false"), (key, value)]
        } else {
            vec![(key, value)]
        };
        let accepted = write_attributes(&router, &addressed, &control).await;
        assert_eq!(
            accepted.status, 200,
            "case {case:?}: the same write on an ip-type group must be served, got {} body {}",
            accepted.status, accepted.body
        );
        let after = described_attributes(&router, &addressed).await;
        assert_eq!(
            after.get(*key).map(String::as_str),
            Some(*value),
            "case {case:?}: the ip-type group must report the value the write named, got {after:?}"
        );
    }
}

/// One row of the pair table: the case, the write it makes, and whether the service accepts
/// it.
type PairRow = (&'static str, &'static [(&'static str, &'static str)], bool);

#[tokio::test]
async fn the_unhealthy_connection_attributes_cannot_both_be_enabled() {
    let (router, _engine) = emulator();

    // (the case, the write, whether it is accepted)
    let rows: &[PairRow] = &[
        (
            "the collection a new TCP ip group is created with: termination on, no interval",
            &[],
            true,
        ),
        (
            "the recorded write: an interval beside the termination the group still carries",
            &[(DRAINING_INTERVAL, "300")],
            false,
        ),
        (
            "the published maximum of that interval, with the termination still on",
            &[(DRAINING_INTERVAL, "360000")],
            false,
        ),
        (
            "the same interval with the termination turned off in the same request",
            &[(TERMINATION, "false"), (DRAINING_INTERVAL, "300")],
            true,
        ),
        (
            "the interval written at the zero that disables it, with the termination on",
            &[(DRAINING_INTERVAL, "0")],
            true,
        ),
        (
            "the termination turned back on beside an interval that is already disabled",
            &[(TERMINATION, "true"), (DRAINING_INTERVAL, "0")],
            true,
        ),
        (
            "the termination turned on beside a span the request also names",
            &[(TERMINATION, "true"), (DRAINING_INTERVAL, "60")],
            false,
        ),
    ];

    let combination = format!(
        "You cannot have both '{TERMINATION}' and '{DRAINING_INTERVAL}' enabled on a target group"
    );

    for (index, (case, writes, accepted)) in rows.iter().enumerate() {
        let arn =
            create_target_group(&router, &format!("unhealthypair-{index}"), &IP_TYPE_GROUP).await;
        // The pair a new TCP ip target group is carried at, which is what a write of one of
        // them is judged against.
        let before = described_attributes(&router, &arn).await;
        assert_eq!(
            (
                before.get(TERMINATION).map(String::as_str),
                before.get(DRAINING_INTERVAL).map(String::as_str)
            ),
            (Some("true"), Some("0")),
            "case {case:?}: unexpected starting collection {before:?}"
        );
        if writes.is_empty() {
            continue;
        }

        let reply = write_attributes(&router, &arn, writes).await;
        if *accepted {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: expected the write to be served, got {} body {}",
                reply.status, reply.body
            );
            let after: BTreeMap<String, String> = described_attributes(&router, &arn).await;
            for (key, value) in writes.iter() {
                assert_eq!(
                    after.get(*key).map(String::as_str),
                    Some(*value),
                    "case {case:?}: the write of {key} must round-trip, got {after:?}"
                );
            }
        } else {
            assert_eq!(
                refusal(&reply),
                (
                    REFUSED_STATUS,
                    INVALID_CONFIGURATION.to_string(),
                    combination.clone()
                ),
                "case {case:?}: expected {REFUSED_STATUS} {INVALID_CONFIGURATION} \
                 {combination:?}, got {}",
                reply.body
            );
            assert_eq!(
                described_attributes(&router, &arn).await,
                before,
                "case {case:?}: a refused write must leave both attributes as they were"
            );
        }
    }
}
