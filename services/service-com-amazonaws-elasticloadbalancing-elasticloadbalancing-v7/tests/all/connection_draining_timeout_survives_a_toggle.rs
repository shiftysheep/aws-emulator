// SPDX-License-Identifier: CC0-1.0

//! What `ModifyLoadBalancerAttributes` WRITES when the attribute document it carries leaves
//! an optional member out, and what it ECHOES back for that member.
//!
//! RULE: a modification applies exactly the members the request states. `ConnectionDraining`
//! carries a required `Enabled` and an OPTIONAL `Timeout`, so a request that states only
//! `Enabled` changes only whether draining is on: the timeout the load balancer already
//! holds survives, and a later `DescribeLoadBalancerAttributes` — the read of what is stored
//! — reports it. The modification's own ANSWER reports the span the modification put in
//! force: the timeout the request stated, and, where it stated none, the span draining will
//! take — the timeout the load balancer holds while draining is ON, and nothing at all while
//! it is OFF, the member then being reported at its documented default ("The default timeout
//! is 300 seconds").
//!
//! Why it matters beyond the echo: a client that turns draining off and on again keeps the
//! drain time it configured, which is how long a deregistering or unhealthy instance keeps
//! serving the connections already open to it.
//!
//! The rows span what the rule generalises over: the timeout stored first (both published
//! bounds of `ConnectionDraining$Timeout` — "a value between 1 and 3,600 seconds" — and a
//! value between them), and the toggles made without a timeout afterwards (off, then on
//! again), each read back through the describe.

use smithy_server_runtime::MultiServiceRouter;

use super::wire::{call, find, kid_text, param, parse, Wire};

/// The region every call below is signed for.
const REGION: &str = "us-east-1";

/// The documented default `ConnectionDraining$Timeout`, which is the span a load balancer
/// with draining turned OFF reports: "The default timeout is 300 seconds".
const DEFAULT_TIMEOUT: &str = "300";

/// Create one load balancer with an HTTP listener.
async fn create_load_balancer(router: &MultiServiceRouter, name: &str) {
    let created = call(
        router,
        REGION,
        "CreateLoadBalancer",
        &[
            param("LoadBalancerName", name),
            param("Listeners.member.1.Protocol", "HTTP"),
            param("Listeners.member.1.LoadBalancerPort", "80"),
            param("Listeners.member.1.InstancePort", "8080"),
            param("AvailabilityZones.member.1", &format!("{REGION}a")),
        ],
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {name:?}: CreateLoadBalancer must answer 200, got {}",
        created.body
    );
}

/// The `ConnectionDraining` members one answer carried: whether draining is enabled and the
/// timeout beside it.
fn draining_of(case: &str, answer: &Wire) -> (String, String) {
    let doc = parse(&answer.body);
    let draining = find(answer.result(&doc), "ConnectionDraining")
        .unwrap_or_else(|| panic!("case {case:?}: no ConnectionDraining in {}", answer.body));
    (
        kid_text(draining, "Enabled")
            .unwrap_or_else(|| panic!("case {case:?}: no Enabled in {}", answer.body)),
        kid_text(draining, "Timeout")
            .unwrap_or_else(|| panic!("case {case:?}: no Timeout in {}", answer.body)),
    )
}

/// Modify `ConnectionDraining`, stating `timeout` only where the row carries one, and answer
/// the `ConnectionDraining` members the modification ECHOED.
async fn modify_draining(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    enabled: bool,
    timeout: Option<&str>,
) -> (String, String) {
    let mut params = vec![
        param("LoadBalancerName", name),
        param(
            "LoadBalancerAttributes.ConnectionDraining.Enabled",
            if enabled { "true" } else { "false" },
        ),
    ];
    if let Some(timeout) = timeout {
        params.push(param(
            "LoadBalancerAttributes.ConnectionDraining.Timeout",
            timeout,
        ));
    }
    let modified = call(router, REGION, "ModifyLoadBalancerAttributes", &params).await;
    assert_eq!(
        modified.status, 200,
        "case {case:?}: ModifyLoadBalancerAttributes must answer 200, got {}",
        modified.body
    );
    draining_of(case, &modified)
}

/// What `DescribeLoadBalancerAttributes` reports for one load balancer's
/// `ConnectionDraining`: whether draining is enabled and the timeout it holds.
async fn stored_draining(router: &MultiServiceRouter, case: &str, name: &str) -> (String, String) {
    let described = call(
        router,
        REGION,
        "DescribeLoadBalancerAttributes",
        &[param("LoadBalancerName", name)],
    )
    .await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: DescribeLoadBalancerAttributes must answer 200, got {}",
        described.body
    );
    draining_of(case, &described)
}

/// RULE: an absent `Timeout` leaves the stored timeout alone — through a disable and the
/// enable that follows it — while the modification's own answer echoes the member at its
/// documented default.
#[tokio::test]
async fn an_absent_connection_draining_timeout_leaves_the_stored_one_alone() {
    let router = super::wire::emulator();

    // (what the row exercises, the timeout stored first)
    let rows: &[(&str, &str)] = &[
        ("the shortest published timeout", "1"),
        ("a timeout between the published bounds", "45"),
        ("the longest published timeout", "3600"),
    ];

    for (index, (case, configured)) in rows.iter().enumerate() {
        let name = format!("draining-lb-{index}");
        create_load_balancer(&router, &name).await;

        // Draining on, with a timeout of its own: the value every later read must report.
        let echoed = modify_draining(&router, case, &name, true, Some(configured)).await;
        assert_eq!(
            echoed,
            ("true".to_string(), (*configured).to_string()),
            "case {case:?}: a modification that STATES a timeout echoes it"
        );
        assert_eq!(
            stored_draining(&router, case, &name).await,
            ("true".to_string(), (*configured).to_string()),
            "case {case:?}: the stored attribute must carry the timeout the request set"
        );

        // Draining OFF, with no timeout at all: only `Enabled` was stated, so only it changes.
        let echoed = modify_draining(&router, case, &name, false, None).await;
        assert_eq!(
            echoed,
            ("false".to_string(), DEFAULT_TIMEOUT.to_string()),
            "case {case:?}: with draining off there is no span in force, so the answer reports \
             the member's documented default"
        );
        assert_eq!(
            stored_draining(&router, case, &name).await,
            ("false".to_string(), (*configured).to_string()),
            "case {case:?}: disabling without a timeout must leave the stored timeout alone"
        );

        // And on again, still with no timeout: the configured value is picked back up.
        let echoed = modify_draining(&router, case, &name, true, None).await;
        assert_eq!(
            echoed,
            ("true".to_string(), (*configured).to_string()),
            "case {case:?}: with draining on again the answer reports the span in force, which \
             is the timeout the load balancer held throughout"
        );
        assert_eq!(
            stored_draining(&router, case, &name).await,
            ("true".to_string(), (*configured).to_string()),
            "case {case:?}: re-enabling without a timeout must serve the configured timeout"
        );

        // A request that STATES a timeout is answered with the one it stated, whichever way
        // it turns draining.
        let echoed = modify_draining(&router, case, &name, false, Some(configured)).await;
        assert_eq!(
            echoed,
            ("false".to_string(), (*configured).to_string()),
            "case {case:?}: a stated timeout is reported as stated"
        );
        assert_eq!(
            stored_draining(&router, case, &name).await,
            ("false".to_string(), (*configured).to_string()),
            "case {case:?}: and it is what the load balancer holds"
        );
    }
}
