// SPDX-License-Identifier: CC0-1.0

//! What a Gateway Load Balancer's target group may carry in the two attributes that are ONE
//! policy stated twice.
//!
//! The rule under test: **the two `target_failover` keys hold the SAME value or the write is
//! refused with HTTP 400 `ValidationError` naming both keys, and the pair keeps the values it
//! carried** — judged on the collection the write would leave behind, so a request that sets one
//! of them is judged against the value the group already carries for the other.
//!
//! The grounds. `ModifyTargetGroupAttributes` takes a free-form `Key`/`Value` collection and
//! models `InvalidConfigurationRequestException` and `TargetGroupNotFoundException` alone
//! (`smithy_query(query="operation",operation="ModifyTargetGroupAttributes")`), so a value-level
//! refusal is this API's own `ValidationError` and its wording is recorded behaviour. What the two
//! attributes MEAN is their own documentation's
//! (`smithy_query(query="doc",shape="TargetGroupAttribute",member="Key")`):
//! "`target_failover.on_deregistration`" and "`target_failover.on_unhealthy`" are the two halves
//! of what happens to existing flows.
//!
//! The rows differ along what the rule generalises over: which of the pair the request writes
//! (each one alone against the other's carried value, both at once, both the same way round and
//! the other), which value each carries, and a write that names neither of them.
//!
//! The sticky-session kind, whose values are bracketed per family of load balancer, is the other
//! attribute of this shape; it is read where the crate's table of it already lives
//! ([`crate::control_plane_request_legality`]).
//!
//! The wire harness (`emulator`, `action`, `call`, `p`, `attribute_sequence`) is
//! `provisioning_loop`'s, the create is `target_group_health_check_port`'s (`create_group`) and
//! the reading of a refusal's sentence (`message`) is `trust_store_lifecycle`'s; nothing here
//! restates them.

use crate::provisioning_loop::{action, attribute_sequence, call, emulator, p, Reply};
use crate::target_group_health_check_port::create_group;
use crate::trust_store_lifecycle::message;
use smithy_server_runtime::MultiServiceRouter;

/// The error code this service answers an input its own documented rules refuse with.
const VALIDATION_ERROR: &str = "ValidationError";

/// The two halves of a Gateway Load Balancer target group's failover policy.
const ON_DEREGISTRATION: &str = "target_failover.on_deregistration";
const ON_UNHEALTHY: &str = "target_failover.on_unhealthy";

/// The sentence a collection that would leave the failover pair apart is refused with, as
/// Elastic Load Balancing words it: the two attribute keys are its variable parts and the rest is
/// fixed.
fn failover_sentence() -> String {
    format!(
        "Target group attribute keys '{ON_UNHEALTHY}' and '{ON_DEREGISTRATION}' must both be set \
         to the same value for this target group"
    )
}

/// Create a target group of `protocol` on `port` and answer its ARN, through the crate's one
/// create helper ([`create_group`]).
async fn create_target_group(
    router: &MultiServiceRouter,
    name: &str,
    protocol: &str,
    port: &str,
) -> String {
    create_group(
        router,
        name,
        name,
        &[
            p("Protocol", protocol),
            p("Port", port),
            p("VpcId", "vpc-12345678"),
        ],
    )
    .await
}

/// Write `attributes` onto `group`.
async fn write(
    router: &MultiServiceRouter,
    group: &str,
    attributes: &[(&str, &str)],
) -> Reply {
    let mut form = action("ModifyTargetGroupAttributes");
    form.push(p("TargetGroupArn", group));
    for (index, (key, value)) in attributes.iter().enumerate() {
        let index = index + 1;
        form.push(p(&format!("Attributes.member.{index}.Key"), key));
        form.push(p(&format!("Attributes.member.{index}.Value"), value));
    }
    call(router, &form).await
}

/// The value `group` reports for one attribute, read where a client reads it.
async fn reported(router: &MultiServiceRouter, group: &str, key: &str) -> Option<String> {
    let mut form = action("DescribeTargetGroupAttributes");
    form.push(p("TargetGroupArn", group));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "setup: DescribeTargetGroupAttributes must answer 200, got {} {}",
        reply.status, reply.body
    );
    attribute_sequence(&reply.body)
        .into_iter()
        .find(|(reported, _)| reported == key)
        .map(|(_, value)| value)
}

/// One row of the failover table: what the write names, and whether the pair may hold it.
struct FailoverRow {
    case: &'static str,
    /// What a preparatory write puts the pair at, so the row starts from a collection holding
    /// more than a create leaves it holding.
    setup: &'static [(&'static str, &'static str)],
    /// The attributes the row's own write names, in the order it names them.
    write: &'static [(&'static str, &'static str)],
    /// Whether that write is applied, as opposed to refused with the pair's own sentence.
    applied: bool,
}

/// The two values the pair's own documentation admits.
const REBALANCE: &str = "rebalance";
const NO_REBALANCE: &str = "no_rebalance";

const FAILOVER_ROWS: &[FailoverRow] = &[
    // One half alone, judged against the value the group carries for the other: a create leaves
    // both at `no_rebalance`, so moving one of them alone is the pair set apart — in each
    // direction, and for each half.
    FailoverRow {
        case: "on_deregistration moved away from the value on_unhealthy carries",
        setup: &[],
        write: &[(ON_DEREGISTRATION, REBALANCE)],
        applied: false,
    },
    FailoverRow {
        case: "on_unhealthy moved away from the value on_deregistration carries",
        setup: &[],
        write: &[(ON_UNHEALTHY, REBALANCE)],
        applied: false,
    },
    FailoverRow {
        case: "on_deregistration brought back to the value on_unhealthy carries",
        setup: &[(ON_DEREGISTRATION, REBALANCE), (ON_UNHEALTHY, REBALANCE)],
        write: &[(ON_DEREGISTRATION, NO_REBALANCE)],
        applied: false,
    },
    // Both at once, which is how a caller moves the policy: the same value is the policy, two
    // different ones are no policy at all — either way round.
    FailoverRow {
        case: "both halves set to the same value",
        setup: &[],
        write: &[(ON_DEREGISTRATION, REBALANCE), (ON_UNHEALTHY, REBALANCE)],
        applied: true,
    },
    FailoverRow {
        case: "both halves set to the same value, the other way round",
        setup: &[(ON_DEREGISTRATION, REBALANCE), (ON_UNHEALTHY, REBALANCE)],
        write: &[(ON_UNHEALTHY, NO_REBALANCE), (ON_DEREGISTRATION, NO_REBALANCE)],
        applied: true,
    },
    FailoverRow {
        case: "both halves set apart in one request",
        setup: &[],
        write: &[(ON_DEREGISTRATION, REBALANCE), (ON_UNHEALTHY, NO_REBALANCE)],
        applied: false,
    },
    FailoverRow {
        case: "both halves set apart in one request, the other way round",
        setup: &[],
        write: &[(ON_UNHEALTHY, REBALANCE), (ON_DEREGISTRATION, NO_REBALANCE)],
        applied: false,
    },
    // A write that names neither half leaves the pair where it was, so it is applied.
    FailoverRow {
        case: "another attribute written while the pair holds together",
        setup: &[(ON_DEREGISTRATION, REBALANCE), (ON_UNHEALTHY, REBALANCE)],
        write: &[("send_tcp_reset.on_unhealthy.enabled", "true")],
        applied: true,
    },
];

/// RULE 1: the two `target_failover` keys hold the same value or the write is refused, and a
/// refused write leaves the pair exactly as it was.
#[tokio::test]
async fn the_two_target_failover_keys_are_written_together_or_not_at_all() {
    for (index, row) in FAILOVER_ROWS.iter().enumerate() {
        let case = row.case;
        let (router, _engine) = emulator();
        let group =
            create_target_group(&router, &format!("failover-{index}"), "GENEVE", "6081").await;
        if !row.setup.is_empty() {
            let prepared = write(&router, &group, row.setup).await;
            assert_eq!(
                prepared.status, 200,
                "case {case:?}: the preparatory write must be served, got {} body {}",
                prepared.status, prepared.body
            );
        }

        let before = [
            reported(&router, &group, ON_DEREGISTRATION).await,
            reported(&router, &group, ON_UNHEALTHY).await,
        ];
        let reply = write(&router, &group, row.write).await;
        let after = [
            reported(&router, &group, ON_DEREGISTRATION).await,
            reported(&router, &group, ON_UNHEALTHY).await,
        ];
        if row.applied {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: expected the write to be served, got {} code {} body {}",
                reply.status,
                reply.error_code(),
                reply.body
            );
            for (key, value) in row.write {
                let read = reported(&router, &group, key).await;
                assert_eq!(
                    read.as_deref(),
                    Some(*value),
                    "case {case:?}: expected a read to report {key} at {value:?}, got {read:?}"
                );
            }
            assert_eq!(
                after[0], after[1],
                "case {case:?}: an applied write leaves the pair holding one value, got {after:?}"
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
        assert_eq!(
            read,
            failover_sentence(),
            "case {case:?}: expected the refusal to name both keys, got {read:?}"
        );
        assert_eq!(
            after, before,
            "case {case:?}: a refused write must leave the pair at {before:?}, got {after:?}"
        );
    }
}

// The sticky-session kind is judged against the set the target group's own FAMILY admits, in
// the words that family's refusal states — the second rule of this change. It is read where the
// crate's table of that attribute already lives, so one table carries it rather than two:
// `control_plane_request_legality`'s
// `a_stickiness_type_is_refused_on_a_target_group_of_another_family`, whose rows are the three
// families, every kind each admits, the kinds another family brackets, the refusal code each
// family earns and now the sentence it states.
