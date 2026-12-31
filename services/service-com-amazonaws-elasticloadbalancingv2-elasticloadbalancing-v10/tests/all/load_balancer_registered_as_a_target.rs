// SPDX-License-Identifier: CC0-1.0

//! The safety interlock `DeleteLoadBalancer` holds a load balancer REGISTERED AS A TARGET to —
//! over the wire, through the router.
//!
//! RULE: **a load balancer some target group holds a registration of is a resource that
//! group's traffic is forwarded to, so it cannot be torn down while the registration stands:
//! `DeleteLoadBalancer` is refused with the modelled `ResourceInUseException`
//! (`smithy_query(query="operation",operation="DeleteLoadBalancer")`, awsQuery code
//! `ResourceInUse`, HTTP 400), the sentence naming the ARN the request carried and what has to
//! be done first, and the load balancer and its listeners are left exactly as they were. Once
//! the registration is taken away — by `DeregisterTargets`, or because the group holding it is
//! gone — the same delete succeeds and a later read answers that the load balancer is not
//! found.**
//!
//! Why it matters: without the interlock a load balancer still referenced by a target group is
//! torn down, leaving the group pointing at a resource that no longer exists — and a client's
//! negative control, which the real service fails, passes.
//!
//! The rows span what the rule generalises over: whether the load balancer is registered at
//! all, whether the registration was deregistered first, whether the target group holding it
//! was deleted instead, and a registration made on a port of its own beside one that takes the
//! target group's.
//!
//! The wire harness comes from `all/provisioning_loop.rs`, the load balancer and listener
//! creators from `all/listener_rules.rs` and the message reader from
//! `all/target_group_attributes_and_modification.rs`; nothing here restates them.

use smithy_server_runtime::MultiServiceRouter;

use crate::listener_rules::{create_listener, create_load_balancer};
use crate::provisioning_loop::{action, call, emulator, p, Reply};
use crate::target_group_attributes_and_modification::{create_target_group, unescaped};

/// The awsQuery code of `ResourceInUseException`, the code a read of a load balancer nothing
/// holds answers, and the status both are answered under.
const RESOURCE_IN_USE: &str = "ResourceInUse";
const LOAD_BALANCER_NOT_FOUND: &str = "LoadBalancerNotFound";
const REFUSED_STATUS: u16 = 400;

/// How the registration of the row's load balancer is taken away before the second delete.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Released {
    /// `DeregisterTargets` takes the registration out of the group.
    ByDeregistering,
    /// `DeleteTargetGroup` takes the whole group away.
    ByDeletingTheGroup,
}

/// The sentence such a delete is refused with: the ARN the request carried, and fixed text
/// stating what has to be done first.
fn in_use_message(load_balancer_arn: &str) -> String {
    format!(
        "You cannot delete '{load_balancer_arn}' since it is registered as a target of one or \
         more target groups. To delete this target, you must first deregister it from all target \
         groups."
    )
}

/// The `(status, code, message)` of a refusal, as a caller reads it.
fn refusal(reply: &Reply) -> (u16, String, String) {
    (
        reply.status,
        reply.error_code(),
        unescaped(&reply.text("Message").unwrap_or_default()),
    )
}

/// Ask `DeleteLoadBalancer` for `arn`.
async fn delete_load_balancer(router: &MultiServiceRouter, arn: &str) -> Reply {
    let mut form = action("DeleteLoadBalancer");
    form.push(p("LoadBalancerArn", arn));
    call(router, &form).await
}

/// Register `id` with the target group `arn` names, on `port` where the row names one.
async fn register(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
    id: &str,
    port: Option<&str>,
) {
    let mut form = action("RegisterTargets");
    form.push(p("TargetGroupArn", arn));
    form.push(p("Targets.member.1.Id", id));
    if let Some(port) = port {
        form.push(p("Targets.member.1.Port", port));
    }
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from RegisterTargets, got {} body {}",
        reply.status, reply.body
    );
}

#[tokio::test]
async fn a_load_balancer_registered_as_a_target_is_not_deleted_until_it_is_deregistered() {
    let (router, _engine) = emulator();

    // (the case, the port the registration names, how the registration is released)
    let rows: &[(&str, Option<&str>, Released)] = &[
        (
            "the recorded shape: a registration taking the target group's own port",
            None,
            Released::ByDeregistering,
        ),
        (
            "a registration naming a port of its own",
            Some("8080"),
            Released::ByDeregistering,
        ),
        (
            "a registration the delete of its whole target group takes away",
            None,
            Released::ByDeletingTheGroup,
        ),
    ];

    for (index, (case, port, released)) in rows.iter().enumerate() {
        // The load balancer the rows register as a target, with a listener of its own on each
        // port a registration names — "if the target type is ALB, the target must have at least
        // one listener that matches the target group port or any specified port overrides".
        let targeted = create_load_balancer(&router, &format!("lbtarget-{index}")).await;
        let own_group =
            create_target_group(
                &router,
                &format!("lbtarget-own-{index}"),
                &[
                    ("Protocol", "HTTP"),
                    ("Port", "80"),
                    ("VpcId", "vpc-0a1b2c3d4e5f60091"),
                    ("TargetType", "ip"),
                ],
            )
            .await;
        create_listener(&router, &targeted, &own_group, 80).await;
        if let Some(port) = port {
            create_listener(
                &router,
                &targeted,
                &own_group,
                port.parse::<i32>().expect("the row's port is a number"),
            )
            .await;
        }

        // The `alb`-type target group that registers it, and the registration itself.
        let group = create_target_group(
            &router,
            &format!("lbtarget-group-{index}"),
            &[
                ("Protocol", "TCP"),
                ("Port", port.unwrap_or("80")),
                ("VpcId", "vpc-0a1b2c3d4e5f60091"),
                ("TargetType", "alb"),
            ],
        )
        .await;
        register(&router, case, &group, &targeted, *port).await;

        let refused = delete_load_balancer(&router, &targeted).await;
        let expected = in_use_message(&targeted);
        assert_eq!(
            refusal(&refused),
            (
                REFUSED_STATUS,
                RESOURCE_IN_USE.to_string(),
                expected.clone()
            ),
            "case {case:?}: expected {REFUSED_STATUS} {RESOURCE_IN_USE} {expected:?}, got {}",
            refused.body
        );
        // Nothing was removed: the load balancer is still there, with its listeners.
        let mut read = action("DescribeLoadBalancers");
        read.push(p("LoadBalancerArns.member.1", &targeted));
        let read = call(&router, &read).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: a refused delete must leave the load balancer, got {} body {}",
            read.status, read.body
        );
        let mut listeners = action("DescribeListeners");
        listeners.push(p("LoadBalancerArn", &targeted));
        let listeners = call(&router, &listeners).await;
        assert_eq!(
            listeners.status, 200,
            "case {case:?}: a refused delete must leave its listeners, got {} body {}",
            listeners.status, listeners.body
        );

        // The registration taken away, however it goes.
        match released {
            Released::ByDeregistering => {
                let mut form = action("DeregisterTargets");
                form.push(p("TargetGroupArn", &group));
                form.push(p("Targets.member.1.Id", &targeted));
                if let Some(port) = port {
                    form.push(p("Targets.member.1.Port", port));
                }
                let reply = call(&router, &form).await;
                assert_eq!(
                    reply.status, 200,
                    "case {case:?}: expected 200 from DeregisterTargets, got {} body {}",
                    reply.status, reply.body
                );
            }
            Released::ByDeletingTheGroup => {
                let mut form = action("DeleteTargetGroup");
                form.push(p("TargetGroupArn", &group));
                let reply = call(&router, &form).await;
                assert_eq!(
                    reply.status, 200,
                    "case {case:?}: expected 200 from DeleteTargetGroup, got {} body {}",
                    reply.status, reply.body
                );
            }
        }

        // And now the very same delete succeeds, and the load balancer is not found afterwards.
        let deleted = delete_load_balancer(&router, &targeted).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: expected the delete to be served once the registration is gone, got \
             {} body {}",
            deleted.status, deleted.body
        );
        let mut read = action("DescribeLoadBalancers");
        read.push(p("LoadBalancerArns.member.1", &targeted));
        let read = call(&router, &read).await;
        assert_eq!(
            (read.status, read.error_code()),
            (REFUSED_STATUS, LOAD_BALANCER_NOT_FOUND.to_string()),
            "case {case:?}: expected the deleted load balancer to be gone, got {}",
            read.body
        );
    }
}

#[tokio::test]
async fn a_load_balancer_no_target_group_registers_is_deleted() {
    let (router, _engine) = emulator();

    // A load balancer of its own, and an `alb`-type target group that registers ANOTHER one:
    // the interlock is about the load balancer the request names and no other.
    let untouched = create_load_balancer(&router, "lbtarget-free").await;
    let other = create_load_balancer(&router, "lbtarget-other").await;
    let own_group = create_target_group(
        &router,
        "lbtarget-free-own",
        &[
            ("Protocol", "HTTP"),
            ("Port", "80"),
            ("VpcId", "vpc-0a1b2c3d4e5f60092"),
            ("TargetType", "ip"),
        ],
    )
    .await;
    create_listener(&router, &other, &own_group, 80).await;
    let group = create_target_group(
        &router,
        "lbtarget-free-group",
        &[
            ("Protocol", "TCP"),
            ("Port", "80"),
            ("VpcId", "vpc-0a1b2c3d4e5f60092"),
            ("TargetType", "alb"),
        ],
    )
    .await;
    register(&router, "another load balancer's registration", &group, &other, None).await;

    let deleted = delete_load_balancer(&router, &untouched).await;
    assert_eq!(
        deleted.status, 200,
        "case a load balancer no target group registers: expected the delete to be served, got {} \
         body {}",
        deleted.status, deleted.body
    );
    // And the registered one is still refused, so the two answers belong to the two resources.
    let refused = delete_load_balancer(&router, &other).await;
    assert_eq!(
        (refused.status, refused.error_code()),
        (REFUSED_STATUS, RESOURCE_IN_USE.to_string()),
        "case the registered load balancer beside it: expected {REFUSED_STATUS} \
         {RESOURCE_IN_USE}, got {}",
        refused.body
    );
}
