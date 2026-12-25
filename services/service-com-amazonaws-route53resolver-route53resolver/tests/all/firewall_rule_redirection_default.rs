// SPDX-License-Identifier: CC0-1.0

//! The `FirewallDomainRedirectionAction` a rule carries through the BATCH create, and the one
//! a rule whose provisioning is asynchronous reports once it has SETTLED.
//!
//! The rule itself — the member's documented default, and every projection of a rule reporting
//! the value the rule holds — is pinned across the match sources by
//! [`super::firewall_rule_redirection_action`]. What is left to it, and is what this suite
//! adds rather than repeating, are the two positions that suite does not reach:
//!
//! * the OTHER create path. `BatchCreateFirewallRule` creates rules through the same store as
//!   the single create, so an entry that names no redirection action carries the default too,
//!   and one that names the other value keeps it — in the batch's own answer and in the
//!   listing of the group's rules;
//! * the instant AFTER a rule settles. An AutoAllowlist rule is `CREATING` while DNS Firewall
//!   reads each VPC's look-back window, and the lifecycle step the clock owes it must not move
//!   the redirection policy it holds: the value it reports once `COMPLETE` is the value its
//!   create reported.
//!
//! Every case goes over the wire this service speaks (awsJson1_1, `POST /` with
//! `X-Amz-Target: Route53Resolver.<OperationName>`) through the router the emulator mounts.

use serde_json::{json, Value};
use service_com_amazonaws_route53resolver_route53resolver::state::{
    FIREWALL_DOMAIN_REDIRECTION_INSPECT, FIREWALL_RULE_STATUS_COMPLETE,
};
use smithy_server_runtime::MultiServiceRouter;
use std::time::{Duration, Instant};

use super::harness::{emulator, ok, string_member};

/// The member every case reads.
const MEMBER: &str = "FirewallDomainRedirectionAction";

/// The other value the modelled enum carries
/// (`smithy_query(query="shape",shape="FirewallDomainRedirectionAction")`), which an entry may
/// state instead of the default.
const TRUST: &str = "TRUST_REDIRECTION_DOMAIN";

/// How long the poll below waits before it looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(10);

/// How long it keeps looking before it gives up: generous, so how fast the host runs never
/// decides the outcome.
const SETTLE_DEADLINE: Duration = Duration::from_secs(30);

/// Create one rule group and answer the id the service minted for it.
async fn rule_group(router: &MultiServiceRouter, name: &str) -> String {
    let created = ok(
        router,
        "CreateFirewallRuleGroup",
        json!({ "CreatorRequestId": format!("group-{name}"), "Name": name }),
    )
    .await;
    string_member(
        created
            .get("FirewallRuleGroup")
            .expect("the create answers with the FirewallRuleGroup"),
        "Id",
    )
}

/// Create one domain list of this account and answer its id.
async fn domain_list(router: &MultiServiceRouter, name: &str) -> String {
    let created = ok(
        router,
        "CreateFirewallDomainList",
        json!({ "CreatorRequestId": format!("list-{name}"), "Name": name }),
    )
    .await;
    string_member(
        created
            .get("FirewallDomainList")
            .expect("the create answers with the FirewallDomainList"),
        "Id",
    )
}

/// The rule named `name` as `ListFirewallRules` reports it in `group`.
async fn listed_rule(router: &MultiServiceRouter, group: &str, name: &str, case: &str) -> Value {
    let page = ok(
        router,
        "ListFirewallRules",
        json!({ "FirewallRuleGroupId": group }),
    )
    .await;
    page.get("FirewallRules")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: the listing carries FirewallRules, got {page}"))
        .iter()
        .find(|rule| string_member(rule, "Name") == name)
        .unwrap_or_else(|| panic!("case {case:?}: the listing reports the rule {name}, got {page}"))
        .clone()
}

/// RULE: a rule the BATCH create makes carries the same redirection action a rule the single
/// create makes does — the documented default where the entry names none, and the value the
/// entry states where it names one — in the batch's own answer and in the listing.
#[tokio::test]
async fn the_batch_create_applies_the_same_redirection_action() {
    let router = emulator();
    let group = rule_group(&router, "batch-redirection").await;
    let defaulted_list = domain_list(&router, "batch-redirection-defaulted").await;
    let stated_list = domain_list(&router, "batch-redirection-stated").await;

    let body = ok(
        &router,
        "BatchCreateFirewallRule",
        json!({
            "CreateFirewallRuleEntries": [
                {
                    "CreatorRequestId": "batch-redirection-defaulted",
                    "FirewallRuleGroupId": group,
                    "FirewallDomainListId": defaulted_list,
                    "Name": "batch-defaulted",
                    "Priority": 100,
                    "Action": "BLOCK",
                    "BlockResponse": "NODATA",
                },
                {
                    "CreatorRequestId": "batch-redirection-stated",
                    "FirewallRuleGroupId": group,
                    "FirewallDomainListId": stated_list,
                    "Name": "batch-stated",
                    "Priority": 200,
                    "Action": "BLOCK",
                    "BlockResponse": "NODATA",
                    MEMBER: TRUST,
                },
            ],
        }),
    )
    .await;
    let created = body
        .get("CreatedFirewallRules")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| panic!("the batch answers CreatedFirewallRules, got {body}"));

    // (case, the rule's Name, the value it must carry)
    for (case, name, expected) in [
        (
            "an entry that names no redirection action",
            "batch-defaulted",
            FIREWALL_DOMAIN_REDIRECTION_INSPECT,
        ),
        (
            "an entry that names the other value",
            "batch-stated",
            TRUST,
        ),
    ] {
        let answered = created
            .iter()
            .find(|rule| string_member(rule, "Name") == name)
            .unwrap_or_else(|| panic!("case {case:?}: the batch created {name}, got {body}"));
        assert_eq!(
            string_member(answered, MEMBER),
            expected,
            "case {case:?}: the batch's own answer must report {expected}, got {answered}"
        );
        let listed = listed_rule(&router, &group, name, case).await;
        assert_eq!(
            string_member(&listed, MEMBER),
            expected,
            "case {case:?}: the listing must report {expected}, got {listed}"
        );
    }
}

/// RULE: the lifecycle step the clock owes a rule does not move the redirection policy it
/// holds — a rule that is still provisioning and the same rule once it is `COMPLETE` report
/// the value its create reported.
#[tokio::test]
async fn a_settling_rule_keeps_the_redirection_action_its_create_reported() {
    let router = emulator();
    let group = rule_group(&router, "settling-redirection").await;
    let name = "settling";
    let created = ok(
        &router,
        "CreateFirewallRule",
        json!({
            "CreatorRequestId": "settling-redirection",
            "FirewallRuleGroupId": group,
            "Name": name,
            "Priority": 100,
            "Action": "ALLOW",
            "FirewallRuleType": { "AutoAllowlist": { "InitialDataTimeframeHours": 24 } },
        }),
    )
    .await;
    let rule = created
        .get("FirewallRule")
        .expect("the create answers with the FirewallRule")
        .clone();
    assert_eq!(
        string_member(&rule, MEMBER),
        FIREWALL_DOMAIN_REDIRECTION_INSPECT,
        "the create of a rule that is still provisioning reports the default, got {rule}"
    );

    // Look at the rule again until it reports the step it settles in — the CONDITION, never a
    // span of the clock, so how fast the host runs decides nothing.
    let deadline = Instant::now() + SETTLE_DEADLINE;
    let settled = loop {
        let listed = listed_rule(&router, &group, name, "the settled rule").await;
        if string_member(&listed, "Status") == FIREWALL_RULE_STATUS_COMPLETE {
            break listed;
        }
        assert!(
            Instant::now() < deadline,
            "the rule must settle, it still reports {:?}",
            string_member(&listed, "Status")
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };
    assert_eq!(
        string_member(&settled, MEMBER),
        FIREWALL_DOMAIN_REDIRECTION_INSPECT,
        "the settled rule must report the value its create reported, got {settled}"
    );

    let deleted = ok(
        &router,
        "DeleteFirewallRule",
        json!({
            "FirewallRuleGroupId": group,
            "FirewallThreatProtectionId": string_member(&rule, "FirewallThreatProtectionId"),
        }),
    )
    .await;
    let deleted = deleted
        .get("FirewallRule")
        .expect("the delete answers with the FirewallRule")
        .clone();
    assert_eq!(
        string_member(&deleted, MEMBER),
        FIREWALL_DOMAIN_REDIRECTION_INSPECT,
        "the deleted rule must report the value it held, got {deleted}"
    );
}
