// SPDX-License-Identifier: CC0-1.0

//! The STATE a load balancer reports while the clock still owes it its provisioning, driven
//! over the wire exactly as a client drives it: `CreateLoadBalancer` followed by
//! `DescribeLoadBalancers`.
//!
//! One rule is asserted here, over a SET of load balancers rather than over the one a
//! recording happens to carry: **a created load balancer reports `State.Code`
//! `provisioning` in the answer of the call that created it, and `active` from the FIRST
//! read that follows — on every selector `DescribeLoadBalancers` takes, for every family —
//! so a client that waits for the documented ready state proceeds.**
//!
//! Grounded in the model: `LoadBalancerState$Code` is "the state code. The initial state of
//! the load balancer is `provisioning`. After the load balancer is fully set up and ready to
//! route traffic, its state is `active`"
//! (`smithy_query(query="shape",shape="LoadBalancerState")`), so the `provisioning` a create
//! reports is a transient state the service leaves on its own, with no caller action — and
//! everything that sets a load balancer of this emulator up (the node interfaces it holds,
//! the socket it is served at) happens inside that create, so the move is owed from the
//! create itself.
//!
//! The rows differ along what the rule generalises over: the FAMILY of the load balancer
//! (which decides the members it carries and the socket it is served at), and the read is
//! then taken through each selector of `DescribeLoadBalancers` — by ARN, by name, and over
//! the whole collection — so the state follows the load balancer rather than the shape of the
//! request that selected it.
//!
//! Nothing here sleeps for the span the emulator owes: the move is POLLED for, because a read
//! materialises what the clock already made due. The harness is `all/provisioning_loop.rs`'s.

use crate::provisioning_loop::{action, call, emulator, first_text, members, p};
use smithy_server_runtime::MultiServiceRouter;
use std::time::{Duration, Instant};

/// How long a wait for the state the clock owes may run. Generous: the loop below polls for
/// the CONDITION, so a slower machine takes more polls rather than failing.
const WAIT_BUDGET: Duration = Duration::from_secs(60);

/// How long a poll waits before asking again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The state a load balancer is created in, and the one it reaches by itself
/// (`LoadBalancerState$Code`).
const PROVISIONING: &str = "provisioning";
const ACTIVE: &str = "active";

/// One row: the family of load balancer to create and the `Type` the request names.
struct Row {
    case: &'static str,
    name: &'static str,
    lb_type: &'static str,
}

/// Every family a create can place, each with its own name.
const ROWS: &[Row] = &[
    Row {
        case: "an Application Load Balancer",
        name: "state-alb",
        lb_type: "application",
    },
    Row {
        case: "a Network Load Balancer",
        name: "state-nlb",
        lb_type: "network",
    },
    Row {
        case: "a Gateway Load Balancer",
        name: "state-gwlb",
        lb_type: "gateway",
    },
];

/// The same families again, under names of their own, for the FIRST-READ test below: one
/// store holds both tests' load balancers only if every name in it is free.
const FIRST_READ_ROWS: &[Row] = &[
    Row {
        case: "an Application Load Balancer",
        name: "first-read-alb",
        lb_type: "application",
    },
    Row {
        case: "a Network Load Balancer",
        name: "first-read-nlb",
        lb_type: "network",
    },
    Row {
        case: "a Gateway Load Balancer",
        name: "first-read-gwlb",
        lb_type: "gateway",
    },
];

/// Create the load balancer of one row and answer its ARN and the state the create reported.
async fn create(router: &MultiServiceRouter, row: &Row) -> (String, String) {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", row.name));
    form.push(p("Type", row.lb_type));
    form.push(p("Subnets.member.1", "subnet-11111111"));
    form.push(p("Subnets.member.2", "subnet-22222222"));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {}: expected the create to be accepted, got {} {}",
        row.case, reply.status, reply.body
    );
    let arn = reply
        .text("LoadBalancerArn")
        .unwrap_or_else(|| panic!("case {}: no LoadBalancerArn in {}", row.case, reply.body));
    let state = reply
        .text("Code")
        .unwrap_or_else(|| panic!("case {}: no State.Code in {}", row.case, reply.body));
    (arn, state)
}

/// The `State.Code` each selector of `DescribeLoadBalancers` reports for one load balancer:
/// by ARN, by name, and out of the whole collection, in that order.
async fn reported_states(
    router: &MultiServiceRouter,
    row: &Row,
    arn: &str,
) -> Vec<(&'static str, String)> {
    let mut by_arn = action("DescribeLoadBalancers");
    by_arn.push(p("LoadBalancerArns.member.1", arn));
    let mut by_name = action("DescribeLoadBalancers");
    by_name.push(p("Names.member.1", row.name));
    let whole = action("DescribeLoadBalancers");

    let mut reported = Vec::new();
    for (selector, form) in [
        ("by ARN", by_arn),
        ("by name", by_name),
        ("the whole collection", whole),
    ] {
        let reply = call(router, &form).await;
        assert_eq!(
            reply.status, 200,
            "case {} read {selector}: expected 200, got {} {}",
            row.case, reply.status, reply.body
        );
        let described = members(&reply.body, "LoadBalancers")
            .into_iter()
            .find(|member| first_text(member, "LoadBalancerArn").as_deref() == Some(arn))
            .unwrap_or_else(|| {
                panic!(
                    "case {} read {selector}: the read must report the load balancer, got {}",
                    row.case, reply.body
                )
            });
        reported.push((
            selector,
            first_text(&described, "Code").unwrap_or_default(),
        ));
    }
    reported
}

/// A created load balancer reports `provisioning` and reaches `active` by itself, on every
/// selector of the read.
#[tokio::test]
async fn a_created_load_balancer_reaches_active_on_every_selector_of_the_read() {
    let (router, _engine) = emulator();

    let mut created = Vec::new();
    for row in ROWS {
        let (arn, state) = create(&router, row).await;
        // The transient state is observable: a caller acting straight after the create sees
        // the load balancer still being provisioned.
        assert_eq!(
            state, PROVISIONING,
            "case {}: expected the create to report {PROVISIONING}, got {state:?}",
            row.case
        );
        created.push((row, arn));
    }

    // And the move the clock owes is then materialised by the read itself, whichever selector
    // asks for it — nothing else is called in between.
    for (row, arn) in &created {
        let deadline = Instant::now() + WAIT_BUDGET;
        loop {
            let reported = reported_states(&router, row, arn).await;
            if reported.iter().all(|(_, code)| code == ACTIVE) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {}: expected every read to report {ACTIVE} once the clock owed the \
                 move, got {reported:?}",
                row.case
            );
            // Every read reports the SAME state: the move belongs to the load balancer, not
            // to the request that selected it.
            let codes: Vec<&String> = reported.iter().map(|(_, code)| code).collect();
            assert!(
                codes.windows(2).all(|pair| pair[0] == pair[1]),
                "case {}: every selector must report one state, got {reported:?}",
                row.case
            );
            ::tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// Which member of `DescribeLoadBalancers` one read states its selection with.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Selector {
    /// `LoadBalancerArns`.
    Arn,
    /// `Names`.
    Name,
    /// Neither: the whole collection.
    Whole,
}

impl Selector {
    /// How a case names this selector.
    fn case(self) -> &'static str {
        match self {
            Selector::Arn => "by ARN",
            Selector::Name => "by name",
            Selector::Whole => "the whole collection",
        }
    }
}

/// The `State.Code` ONE read reports for `arn`, taken through `selector`.
async fn state_through(
    router: &MultiServiceRouter,
    row: &Row,
    arn: &str,
    selector: Selector,
) -> String {
    let mut form = action("DescribeLoadBalancers");
    match selector {
        Selector::Arn => form.push(p("LoadBalancerArns.member.1", arn)),
        Selector::Name => form.push(p("Names.member.1", row.name)),
        Selector::Whole => {}
    }
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status,
        200,
        "case {} read {}: expected 200, got {} {}",
        row.case,
        selector.case(),
        reply.status,
        reply.body
    );
    let described = members(&reply.body, "LoadBalancers")
        .into_iter()
        .find(|member| first_text(member, "LoadBalancerArn").as_deref() == Some(arn))
        .unwrap_or_else(|| {
            panic!(
                "case {} read {}: the read must report the load balancer, got {}",
                row.case,
                selector.case(),
                reply.body
            )
        });
    first_text(&described, "Code").unwrap_or_default()
}

/// The move out of `provisioning` is owed from the CREATE itself — everything that sets a
/// load balancer of this emulator up happens inside that call — so the FIRST read after it
/// already reports `active`: a client that gates its next call on the documented ready state
/// proceeds on its first poll instead of waiting out a span this emulator never spends.
///
/// Nothing here sleeps and nothing polls: the single read each row takes IS the assertion.
/// Which selector that one read uses rotates through the three the operation takes, so the
/// property belongs to the load balancer rather than to the request that selected it.
#[tokio::test]
async fn the_first_read_after_a_create_reports_active() {
    let (router, _engine) = emulator();

    let selectors = [Selector::Arn, Selector::Name, Selector::Whole];
    for (index, row) in FIRST_READ_ROWS.iter().enumerate() {
        let (arn, created) = create(&router, row).await;
        // The INITIAL state the model documents is what the create itself answers.
        assert_eq!(
            created, PROVISIONING,
            "case {}: expected the create to report {PROVISIONING}, got {created:?}",
            row.case
        );
        let first = selectors[index % selectors.len()];
        let reported = state_through(&router, row, &arn, first).await;
        assert_eq!(
            reported,
            ACTIVE,
            "case {} read {}: expected the first read after the create to report {ACTIVE}, \
             got {reported:?}",
            row.case,
            first.case()
        );
        // And every other selector reports that same state for that same load balancer.
        for selector in selectors
            .iter()
            .copied()
            .filter(|selector| *selector != first)
        {
            let also = state_through(&router, row, &arn, selector).await;
            assert_eq!(
                also,
                ACTIVE,
                "case {} read {}: every selector must report {ACTIVE}, got {also:?}",
                row.case,
                selector.case()
            );
        }
    }
}
