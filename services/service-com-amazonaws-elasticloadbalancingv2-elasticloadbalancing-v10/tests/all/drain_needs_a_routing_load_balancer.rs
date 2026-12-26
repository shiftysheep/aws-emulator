// SPDX-License-Identifier: CC0-1.0

//! WHEN a deregistration waits out `deregistration_delay.timeout_seconds`, driven over the
//! wire exactly as a client drives it: `CreateTargetGroup`, `CreateListener`,
//! `ModifyTargetGroupAttributes`, `RegisterTargets`, `DeregisterTargets`,
//! `DeleteListener`, `DeleteLoadBalancer` and `DescribeTargetHealth`.
//!
//! RULE: **connection draining is the LOAD BALANCER letting in-flight traffic finish on the
//! connections it holds to a target — `DeregisterTargets` "stops sending requests to targets
//! that are deregistering, but uses connection draining to ensure that in-flight traffic
//! completes on the existing connections", and `draining` is the state of a target the load
//! balancer "is draining connections to"
//! (`smithy_query(query="shape",shape="TargetHealthStateEnum")`). So a registration drains
//! only while a load balancer ROUTES to its target group: where none does, the
//! deregistration takes effect at once — the registration leaves the group and no read of it
//! ever reports `draining` — and that holds whether nothing ever routed there or the last
//! action routing there was taken away while a drain was still running.**
//!
//! The delay is not what decides it: the rows carry the whole span of drains a group can be
//! given — none configured, the documented default, a minute and the published maximum — and
//! a group nothing routes to releases its registration at every one of them, while a group a
//! listener still forwards to drains at the same values.
//!
//! The rows differ along what the rule generalises over:
//!
//! * the TARGET TYPE the group holds (`ip`, whose targets are addresses, and `instance`),
//!   since a drain is a property of the group's routing rather than of what is behind the
//!   registration;
//! * whether the registration takes the group's own port or names a port of its own, which
//!   is the key the deregistration has to name ("if you specified a port override when you
//!   registered a target, you must specify both the target ID and the port when you
//!   deregister it");
//! * WHEN the routing is absent: never created, taken away by `DeleteListener` or
//!   `DeleteLoadBalancer` before the deregistration, and taken away by either of them while
//!   the drain was already running;
//! * the drain the group carries (none configured, 60, 300 and 3600 seconds).
//!
//! Each state is read SEVERAL times over, the way a client polling for a drain to finish
//! reads it, and the rows that take the routing away mid-drain first assert the `draining`
//! they then expect to end — so no row passes by never having drained at all.
//!
//! `tests/all/target_deregistration_and_health_spans.rs` tables the drain a group a load
//! balancer forwards to waits out, and the removal the clock owes at the end of it; this
//! suite is about the routing the drain depends on, so nothing here waits out a span.

use smithy_server_runtime::MultiServiceRouter;

use crate::listener_rules::{create_listener, create_load_balancer};
use crate::provisioning_loop::{action, call, emulator, first_text, health_block, members, p};
use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state::DEREGISTRATION_DELAY_ATTRIBUTE;

/// The `TargetHealth$State` a target the load balancer is draining connections to is in,
/// with the `TargetHealth$Reason` that words it: "the target is in the process of being
/// deregistered and the deregistration delay period has not expired".
const DRAINING: (&str, &str) = ("draining", "Target.DeregistrationInProgress");

/// What a read naming a target the group does not hold reports: `unused`, under the reason
/// that words a target "not currently registered with the target group".
const GONE: (&str, &str) = ("unused", "Target.NotRegistered");

/// The port every group of this suite receives traffic on.
const GROUP_PORT: &str = "80";

/// The port the rows that override one register their target on.
const OVERRIDE_PORT: &str = "8080";

/// How a load balancer comes — or came — to route to the group under test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Routed {
    /// No load balancer was ever created for the group.
    Never,
    /// A listener's default action forwards to it, and still does.
    ByAListener,
    /// A listener forwarded to it and was deleted before the deregistration.
    ByAListenerDeletedFirst,
    /// A load balancer forwarded to it and was deleted before the deregistration.
    ByALoadBalancerDeletedFirst,
    /// A listener forwards to it and is deleted while the drain is running.
    ByAListenerDeletedWhileDraining,
    /// A load balancer forwards to it and is deleted while the drain is running.
    ByALoadBalancerDeletedWhileDraining,
}

impl Routed {
    /// Whether a load balancer is created and pointed at the group at all.
    fn forwards_at_first(self) -> bool {
        self != Routed::Never
    }

    /// Whether the routing is taken away before the deregistration is asked for.
    fn detached_first(self) -> bool {
        matches!(
            self,
            Routed::ByAListenerDeletedFirst | Routed::ByALoadBalancerDeletedFirst
        )
    }

    /// Whether the routing is taken away while the registration is draining.
    fn detached_while_draining(self) -> bool {
        matches!(
            self,
            Routed::ByAListenerDeletedWhileDraining | Routed::ByALoadBalancerDeletedWhileDraining
        )
    }

    /// Whether what is taken away is the whole load balancer rather than its listener.
    fn takes_the_load_balancer(self) -> bool {
        matches!(
            self,
            Routed::ByALoadBalancerDeletedFirst | Routed::ByALoadBalancerDeletedWhileDraining
        )
    }
}

/// One row: the group's target type, the port its registration takes, the drain it carries,
/// how it is routed to, and whether the deregistration drains at all.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    target_type: &'static str,
    /// The port the registration names, or `None` for one that takes the group's own.
    port: Option<&'static str>,
    /// The value written to `deregistration_delay.timeout_seconds`, or `None` for a group
    /// no caller configures a drain on at all.
    configured: Option<&'static str>,
    routed: Routed,
    drains: bool,
}

/// The two targets a group of `target_type` registers: one deregistered, one left alone, so a
/// release is visibly of the one named. An `ip` group takes addresses and an `instance` group
/// instance ids ("if the target type is `ip`, specify an IP address", `TargetDescription$Id`).
fn targets(target_type: &str) -> (&'static str, &'static str) {
    if target_type == "ip" {
        ("10.77.1.31", "10.77.1.32")
    } else {
        ("i-0aaaaaaaaaaaaaaa1", "i-0aaaaaaaaaaaaaaa2")
    }
}

/// Create the group of one row and answer its ARN.
async fn create_group(router: &MultiServiceRouter, case: &str, name: &str, target_type: &str) -> String {
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", name));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", GROUP_PORT));
    form.push(p("VpcId", "vpc-12345678"));
    form.push(p("TargetType", target_type));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from CreateTargetGroup, got {} body {}",
        reply.status, reply.body
    );
    reply
        .text("TargetGroupArn")
        .unwrap_or_else(|| panic!("case {case:?}: no TargetGroupArn in {}", reply.body))
}

/// Write `deregistration_delay.timeout_seconds` and read it back, so a row's drain is the one
/// the group really carries rather than one the request only claimed.
async fn set_drain(router: &MultiServiceRouter, case: &str, group: &str, seconds: &str) {
    let mut form = action("ModifyTargetGroupAttributes");
    form.push(p("TargetGroupArn", group));
    form.push(p("Attributes.member.1.Key", DEREGISTRATION_DELAY_ATTRIBUTE));
    form.push(p("Attributes.member.1.Value", seconds));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from ModifyTargetGroupAttributes, got {} body {}",
        reply.status, reply.body
    );

    let mut form = action("DescribeTargetGroupAttributes");
    form.push(p("TargetGroupArn", group));
    let reply = call(router, &form).await;
    let carried = members(&reply.body, "Attributes")
        .into_iter()
        .find(|attribute| {
            first_text(attribute, "Key").as_deref() == Some(DEREGISTRATION_DELAY_ATTRIBUTE)
        })
        .and_then(|attribute| first_text(&attribute, "Value"));
    assert_eq!(
        carried.as_deref(),
        Some(seconds),
        "case {case:?}: expected the group to carry a {seconds}s drain, got {carried:?}"
    );
}

/// Register `ids` with `group`, each on `port` where the row names one.
async fn register(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    ids: &[&str],
    port: Option<&str>,
) {
    let mut form = action("RegisterTargets");
    form.push(p("TargetGroupArn", group));
    for (index, id) in ids.iter().enumerate() {
        form.push(p(&format!("Targets.member.{}.Id", index + 1), id));
        if let Some(port) = port {
            form.push(p(&format!("Targets.member.{}.Port", index + 1), port));
        }
    }
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from RegisterTargets, got {} body {}",
        reply.status, reply.body
    );
}

/// Deregister `id` from `group`, naming `port` where the registration overrode one.
async fn deregister(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    id: &str,
    port: Option<&str>,
) {
    let mut form = action("DeregisterTargets");
    form.push(p("TargetGroupArn", group));
    form.push(p("Targets.member.1.Id", id));
    if let Some(port) = port {
        form.push(p("Targets.member.1.Port", port));
    }
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from DeregisterTargets, got {} body {}",
        reply.status, reply.body
    );
}

/// Delete one listener, or the whole load balancer, taking the routing away.
async fn delete(router: &MultiServiceRouter, case: &str, operation: &str, member: &str, arn: &str) {
    let mut form = action(operation);
    form.push(p(member, arn));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from {operation}, got {} body {}",
        reply.status, reply.body
    );
}

/// `(state, reason)` of the registration `id`, as a read NAMING that target reports it.
async fn health_of(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    id: &str,
    port: Option<&str>,
) -> (String, String) {
    let mut form = action("DescribeTargetHealth");
    form.push(p("TargetGroupArn", group));
    form.push(p("Targets.member.1.Id", id));
    if let Some(port) = port {
        form.push(p("Targets.member.1.Port", port));
    }
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from DescribeTargetHealth, got {} body {}",
        reply.status, reply.body
    );
    // The health's own element, because the administrative override beside it carries
    // members of the same names.
    let health = health_block(&reply.body);
    (
        first_text(&health, "State").unwrap_or_default(),
        first_text(&health, "Reason").unwrap_or_default(),
    )
}

/// Every target id the group still holds, in the order reported.
async fn registered(router: &MultiServiceRouter, case: &str, group: &str) -> Vec<String> {
    let mut form = action("DescribeTargetHealth");
    form.push(p("TargetGroupArn", group));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from DescribeTargetHealth, got {} body {}",
        reply.status, reply.body
    );
    members(&reply.body, "TargetHealthDescriptions")
        .iter()
        .filter_map(|description| first_text(description, "Id"))
        .collect()
}

#[tokio::test]
async fn a_deregistration_drains_only_while_a_load_balancer_routes_to_the_group() {
    let rows = [
        Row {
            case: "an ip group nothing routes to, carrying a one-minute drain",
            target_type: "ip",
            port: None,
            configured: Some("60"),
            routed: Routed::Never,
            drains: false,
        },
        Row {
            case: "an ip group nothing routes to, with no drain configured on it",
            target_type: "ip",
            port: None,
            configured: None,
            routed: Routed::Never,
            drains: false,
        },
        Row {
            case: "an instance group nothing routes to, carrying the published maximum drain",
            target_type: "instance",
            port: None,
            configured: Some("3600"),
            routed: Routed::Never,
            drains: false,
        },
        Row {
            case: "an ip group nothing routes to, registered on a port of its own",
            target_type: "ip",
            port: Some(OVERRIDE_PORT),
            configured: Some("300"),
            routed: Routed::Never,
            drains: false,
        },
        Row {
            case: "an ip group a listener forwards to, carrying the published maximum drain",
            target_type: "ip",
            port: None,
            configured: Some("3600"),
            routed: Routed::ByAListener,
            drains: true,
        },
        Row {
            case: "an instance group a listener forwards to, carrying a one-minute drain",
            target_type: "instance",
            port: None,
            configured: Some("60"),
            routed: Routed::ByAListener,
            drains: true,
        },
        Row {
            case: "an ip group whose listener was deleted before the deregistration",
            target_type: "ip",
            port: None,
            configured: Some("3600"),
            routed: Routed::ByAListenerDeletedFirst,
            drains: false,
        },
        Row {
            case: "an instance group whose load balancer was deleted before the deregistration",
            target_type: "instance",
            port: None,
            configured: Some("3600"),
            routed: Routed::ByALoadBalancerDeletedFirst,
            drains: false,
        },
        Row {
            case: "an ip group whose listener is deleted while the drain is running",
            target_type: "ip",
            port: None,
            configured: Some("3600"),
            routed: Routed::ByAListenerDeletedWhileDraining,
            drains: false,
        },
        Row {
            case: "an instance group whose load balancer is deleted while the drain is running",
            target_type: "instance",
            port: None,
            configured: Some("3600"),
            routed: Routed::ByALoadBalancerDeletedWhileDraining,
            drains: false,
        },
        Row {
            case: "a port override whose listener is deleted while the drain is running",
            target_type: "ip",
            port: Some(OVERRIDE_PORT),
            configured: Some("60"),
            routed: Routed::ByAListenerDeletedWhileDraining,
            drains: false,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        // A fresh emulator per row: each row starts from the same two registrations.
        let (router, _engine) = emulator();
        let group = create_group(
            &router,
            case,
            &format!("drain-routing-tg-{index}"),
            row.target_type,
        )
        .await;

        // What routes to the group, if anything.
        let mut load_balancer = None;
        let mut listener = None;
        if row.routed.forwards_at_first() {
            let lb = create_load_balancer(&router, &format!("drain-routing-alb-{index}")).await;
            listener = Some(
                create_listener(&router, &lb, &group, GROUP_PORT.parse().expect("a port")).await,
            );
            load_balancer = Some(lb);
        }

        if let Some(configured) = row.configured {
            set_drain(&router, case, &group, configured).await;
        }

        let (drained, kept) = targets(row.target_type);
        register(&router, case, &group, &[drained, kept], row.port).await;

        // The routing taken away BEFORE the deregistration: from here the group is one no
        // load balancer routes to, exactly like one that never had a listener.
        if row.routed.detached_first() {
            if row.routed.takes_the_load_balancer() {
                let arn = load_balancer.as_deref().expect("a load balancer");
                delete(&router, case, "DeleteLoadBalancer", "LoadBalancerArn", arn).await;
            } else {
                let arn = listener.as_deref().expect("a listener");
                delete(&router, case, "DeleteListener", "ListenerArn", arn).await;
            }
        }

        deregister(&router, case, &group, drained, row.port).await;

        // The routing taken away WHILE the drain runs: the drain really started — a load
        // balancer was routing to the group when the deregistration was asked for — and
        // ends with the connections it was letting finish.
        if row.routed.detached_while_draining() {
            let during = health_of(&router, case, &group, drained, row.port).await;
            assert_eq!(
                (during.0.as_str(), during.1.as_str()),
                DRAINING,
                "case {case:?}: a load balancer still routes here, so the deregistration \
                 drains, got {during:?}"
            );
            if row.routed.takes_the_load_balancer() {
                let arn = load_balancer.as_deref().expect("a load balancer");
                delete(&router, case, "DeleteLoadBalancer", "LoadBalancerArn", arn).await;
            } else {
                let arn = listener.as_deref().expect("a listener");
                delete(&router, case, "DeleteListener", "ListenerArn", arn).await;
            }
        }

        // Read the deregistered registration repeatedly, the way a client waiting for a
        // drain to finish polls it: whatever the rule decides holds on every look.
        let expected = if row.drains { DRAINING } else { GONE };
        for look in 1..=4 {
            let reported = health_of(&router, case, &group, drained, row.port).await;
            assert_eq!(
                (reported.0.as_str(), reported.1.as_str()),
                expected,
                "case {case:?}: look {look}: expected {expected:?}, got {reported:?}"
            );
        }

        // And what the GROUP still holds, which is what the release is observable in beside
        // the state: the registration nothing deregistered is never touched.
        let held = registered(&router, case, &group).await;
        let wanted: Vec<String> = if row.drains {
            vec![drained.to_string(), kept.to_string()]
        } else {
            vec![kept.to_string()]
        };
        assert_eq!(
            held, wanted,
            "case {case:?}: expected the group to hold {wanted:?}, got {held:?}"
        );
    }
}
