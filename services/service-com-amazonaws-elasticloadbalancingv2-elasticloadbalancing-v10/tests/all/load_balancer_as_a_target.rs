// SPDX-License-Identifier: CC0-1.0

//! Registering an Application Load Balancer as a TARGET, over the wire.
//!
//! The rule under test: **a load balancer is reached only at a port one of its own listeners
//! holds, so a registration into an `alb` target group is accepted only where the TARGET has
//! at least one listener on a port the registration names — the target group's port ("if the
//! target type is `alb`, the targeted Application Load Balancer must have at least one
//! listener whose port matches the target group port", `TargetDescription$Port`,
//! `smithy_query(query="doc",shape="TargetDescription",member="Port")`) or the per-target
//! `Port` the request overrides it with. A request that names a target with no such listener
//! is refused `ValidationError` with the fixed text "If the target type is ALB, the target
//! must have at least one listener that matches the target group port or any specified port
//! overrides" — the whole sentence, trailing clause included — and the group's target list is
//! left empty.**
//!
//! The rows span what the rule generalises over: the ports the registration names against the
//! ports the target load balancer holds listeners on — a port it listens on, a second one it
//! listens on, a port it does not, a port it stops listening on, and those same ports stated
//! as a per-target override — so neither "any listener will do" nor "only the first listener
//! counts" passes the table. Every row reads the group's registrations back through
//! `DescribeTargetHealth`, because what a refusal leaves behind is the point of it.
//!
//! The wire harness comes from `provisioning_loop` and the message reader from
//! `target_group_attributes_and_modification`; nothing here restates them.

use crate::provisioning_loop::{action, call, emulator, members, p, Reply};
use crate::target_group_attributes_and_modification::unescaped;
use smithy_server_runtime::MultiServiceRouter;

/// The awsQuery error code Elastic Load Balancing answers a value it cannot accept with.
const VALIDATION_ERROR: &str = "ValidationError";

/// The refusal a registration none of whose ports reaches a listener of the target earns, as
/// Elastic Load Balancing words it.
const NO_MATCHING_LISTENER_REFUSAL: &str = "If the target type is ALB, the target must have at \
     least one listener that matches the target group port or any specified port overrides";

/// Create an Application Load Balancer to be used AS A TARGET, and answer its ARN.
async fn target_load_balancer(router: &MultiServiceRouter, name: &str) -> String {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", name));
    form.push(p("Subnets.member.1", "subnet-aaaa0001"));
    form.push(p("Subnets.member.2", "subnet-aaaa0002"));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "setup {name}: expected the target load balancer to be created, got {} body {}",
        reply.status, reply.body
    );
    reply
        .text("LoadBalancerArn")
        .unwrap_or_else(|| panic!("setup {name}: no LoadBalancerArn in {}", reply.body))
}

/// Give `load_balancer_arn` an HTTP listener on `port`, forwarding to its own target group,
/// and answer that listener's ARN.
async fn listener_on(
    router: &MultiServiceRouter,
    load_balancer_arn: &str,
    name: &str,
    port: i32,
) -> String {
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", name));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", &port.to_string()));
    form.push(p("VpcId", "vpc-aaaa0001"));
    let group = call(router, &form).await;
    assert_eq!(
        group.status, 200,
        "setup {name}: expected the listener's target group to be created, got {} body {}",
        group.status, group.body
    );
    let group_arn = group
        .text("TargetGroupArn")
        .unwrap_or_else(|| panic!("setup {name}: no TargetGroupArn in {}", group.body));

    let mut form = action("CreateListener");
    form.push(p("LoadBalancerArn", load_balancer_arn));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", &port.to_string()));
    form.push(p("DefaultActions.member.1.Type", "forward"));
    form.push(p("DefaultActions.member.1.TargetGroupArn", &group_arn));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "setup {name}: expected a listener on port {port}, got {} body {}",
        reply.status, reply.body
    );
    reply
        .text("ListenerArn")
        .unwrap_or_else(|| panic!("setup {name}: no ListenerArn in {}", reply.body))
}

/// Create the `alb`-type target group on `port` and answer its ARN.
async fn alb_target_group(router: &MultiServiceRouter, name: &str, port: i32) -> String {
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", name));
    form.push(p("TargetType", "alb"));
    // "An Application Load Balancer target terminates the application protocol itself, so the
    // load balancer in front of it forwards TCP connections to it"
    // (`src/state/target_type_protocol.rs`).
    form.push(p("Protocol", "TCP"));
    form.push(p("Port", &port.to_string()));
    form.push(p("VpcId", "vpc-aaaa0001"));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "setup {name}: expected the alb target group to be created, got {} body {}",
        reply.status, reply.body
    );
    reply
        .text("TargetGroupArn")
        .unwrap_or_else(|| panic!("setup {name}: no TargetGroupArn in {}", reply.body))
}

/// Register `target` into `group_arn`, stating `port_override` for it when there is one, and
/// answer the reply whatever it is.
async fn register_on(
    router: &MultiServiceRouter,
    group_arn: &str,
    target: &str,
    port_override: Option<i32>,
) -> Reply {
    let mut form = action("RegisterTargets");
    form.push(p("TargetGroupArn", group_arn));
    form.push(p("Targets.member.1.Id", target));
    if let Some(port) = port_override {
        form.push(p("Targets.member.1.Port", &port.to_string()));
    }
    call(router, &form).await
}

/// Register `target` into `group_arn` the default way — no port override — and answer the
/// reply whatever it is.
async fn register(router: &MultiServiceRouter, group_arn: &str, target: &str) -> Reply {
    register_on(router, group_arn, target, None).await
}

/// How many targets `group_arn` holds, read back the way a client reads them.
async fn registered(router: &MultiServiceRouter, group_arn: &str) -> usize {
    let mut form = action("DescribeTargetHealth");
    form.push(p("TargetGroupArn", group_arn));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "expected the targets of {group_arn} to be described, got {} body {}",
        reply.status, reply.body
    );
    members(&reply.body, "TargetHealthDescriptions").len()
}

/// RULE: the ports the registration names decide it — one the target listens on is accepted,
/// and none it listens on is refused in the words Elastic Load Balancing uses, leaving the
/// group empty.
#[tokio::test]
async fn an_alb_target_is_registered_only_where_a_listener_serves_a_port_it_names() {
    let (router, _engine) = emulator();
    let target = target_load_balancer(&router, "alb-as-a-target").await;
    // The target listens on two ports, so a row that matched "any listener" rather than a port
    // the registration names would pass where it must not.
    listener_on(&router, &target, "alb-target-80", 80).await;
    listener_on(&router, &target, "alb-target-443", 443).await;

    // (the case, the target group's port, the per-target `Port` override, whether the
    // registration is accepted)
    let rows: [(&str, i32, Option<i32>, bool); 7] = [
        ("the port of the first listener", 80, None, true),
        ("the port of the second listener", 443, None, true),
        ("a port no listener serves", 8080, None, false),
        ("another port no listener serves", 9090, None, false),
        (
            "a port override on a port a listener serves",
            8080,
            Some(443),
            true,
        ),
        (
            "a port override on a port no listener serves",
            8080,
            Some(9090),
            false,
        ),
        (
            "a port override beside a group port a listener serves",
            80,
            Some(9090),
            true,
        ),
    ];

    for (index, (case, port, port_override, accepted)) in rows.into_iter().enumerate() {
        let group = alb_target_group(&router, &format!("alb-group-{index}"), port).await;
        let reply = register_on(&router, &group, &target, port_override).await;
        if accepted {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: expected the registration to be accepted, got {} body {}",
                reply.status, reply.body
            );
            assert_eq!(
                registered(&router, &group).await,
                1,
                "case {case:?}: expected the target group to hold the registration"
            );
            continue;
        }
        let message = unescaped(&reply.text("Message").unwrap_or_default());
        assert_eq!(
            (reply.status, reply.error_code().as_str(), message.as_str()),
            (400, VALIDATION_ERROR, NO_MATCHING_LISTENER_REFUSAL),
            "case {case:?}: expected the fixed refusal, got {} body {}",
            reply.status,
            reply.body
        );
        assert_eq!(
            registered(&router, &group).await,
            0,
            "case {case:?}: a refused registration must leave the target list empty"
        );
    }
}

/// RULE: the rule is read against the listeners the target holds AT THE INSTANT the
/// registration is asked for — giving the target a listener on the group's port makes the
/// very registration that was refused succeed, and taking it away refuses it again.
#[tokio::test]
async fn the_listener_the_rule_reads_is_the_one_the_target_holds_now() {
    let (router, _engine) = emulator();
    let target = target_load_balancer(&router, "alb-target-later").await;
    listener_on(&router, &target, "alb-later-80", 80).await;
    let group = alb_target_group(&router, "alb-later-group", 8080).await;

    let refused = register(&router, &group, &target).await;
    assert_eq!(
        (refused.status, refused.error_code().as_str()),
        (400, VALIDATION_ERROR),
        "case before the listener exists: expected the refusal, got {} body {}",
        refused.status,
        refused.body
    );

    let listener = listener_on(&router, &target, "alb-later-8080", 8080).await;
    let accepted = register(&router, &group, &target).await;
    assert_eq!(
        accepted.status, 200,
        "case once the listener exists: expected the registration to be accepted, got {} body {}",
        accepted.status, accepted.body
    );
    assert_eq!(
        registered(&router, &group).await,
        1,
        "case once the listener exists: expected the target group to hold the registration"
    );

    // And with that listener deleted, a FRESH registration is refused again: nothing about
    // the rule is remembered from the call that was accepted.
    let mut form = action("DeleteListener");
    form.push(p("ListenerArn", &listener));
    let deleted = call(&router, &form).await;
    assert_eq!(
        deleted.status, 200,
        "case deleting the listener: expected 200, got {} body {}",
        deleted.status, deleted.body
    );
    let mut form = action("DeregisterTargets");
    form.push(p("TargetGroupArn", &group));
    form.push(p("Targets.member.1.Id", &target));
    let dropped = call(&router, &form).await;
    assert_eq!(
        dropped.status, 200,
        "case deregistering the target: expected 200, got {} body {}",
        dropped.status, dropped.body
    );
    let again = register(&router, &group, &target).await;
    assert_eq!(
        (again.status, again.error_code().as_str()),
        (400, VALIDATION_ERROR),
        "case after the listener is gone: expected the refusal again, got {} body {}",
        again.status,
        again.body
    );
}
