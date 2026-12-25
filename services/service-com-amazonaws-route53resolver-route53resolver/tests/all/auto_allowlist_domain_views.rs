// SPDX-License-Identifier: CC0-1.0

//! The two VIEWS `ListFirewallRuleDomains` serves, and what addresses each.
//!
//! The operation reports the domains of ONE AutoAllowlist rule through two views: the rule's
//! own review view, named by `FirewallThreatProtectionId`, which reports every domain DNS
//! Firewall has on record for the rule with its review status; and the rule's MANAGED DOMAIN
//! LIST, named by `FirewallDomainListId`, which reports "the domains that the rule currently
//! allows". The rules these cases pin:
//!
//! * the two are mutually exclusive — a request names exactly one of them, and one that names
//!   both or neither is refused;
//! * `QueryOptions` filter and sort what the rule OBSERVED, so they belong to the review view
//!   alone and a request that states them for the managed list is refused;
//! * each refusal is the service's own coded sentence, closed with the trace clause of the
//!   request and echoing nothing of it, and leaves both views answering exactly as before.
//!
//! Every case goes over the wire this service speaks (awsJson1_1, `POST /` with
//! `X-Amz-Target: Route53Resolver.<OperationName>`) through the router the emulator mounts, so
//! what is asserted is the HTTP behaviour.

use serde_json::{json, Value};
use service_com_amazonaws_route53resolver_route53resolver::state::{
    firewall_domain_canonical, FIREWALL_DOMAIN_STATUS_ALLOWED,
};
use smithy_server_runtime::MultiServiceRouter;

use super::harness::{call, emulator, error_type, ok, string_member};

/// The `Message` a refusal of this service carries, whichever casing the envelope spells the
/// member in.
fn message(body: &Value) -> String {
    string_member(body, "Message") + &string_member(body, "message")
}

/// The sentence a request that does not name exactly one of the two views is refused with.
const SELECTOR_SENTENCE: &str =
    "[RSLVR-02213] Provide exactly one of FirewallThreatProtectionId or FirewallDomainListId.";

/// The sentence a request that states `QueryOptions` for the managed-list view is refused with.
const QUERY_OPTIONS_SENTENCE: &str = "[RSLVR-02214] QueryOptions are only supported with \
                                      FirewallThreatProtectionId (an AutoAllowlist rule).";

/// What the clause closing a Resolver refusal opens with: the trace of the request, which is
/// the only part of either sentence above that is not fixed text.
const TRACE_CLAUSE: &str = " Trace Id: \"";

/// The domain each case records on the managed list, so both views have something to report.
const RECORDED_DOMAIN: &str = "reviewed.example.test";

/// One AutoAllowlist rule, with the two members a request names its domains by.
struct Rule {
    group: String,
    threat_protection_id: String,
    list_id: String,
}

/// Create a rule group, one AutoAllowlist rule in it, and record [`RECORDED_DOMAIN`] on the
/// rule's managed domain list.
async fn auto_allowlist_rule(router: &MultiServiceRouter, name: &str) -> Rule {
    let group = ok(
        router,
        "CreateFirewallRuleGroup",
        json!({ "CreatorRequestId": format!("group-{name}"), "Name": name }),
    )
    .await;
    let group = string_member(
        group
            .get("FirewallRuleGroup")
            .expect("the create answers with the FirewallRuleGroup"),
        "Id",
    );
    let created = ok(
        router,
        "CreateFirewallRule",
        json!({
            "CreatorRequestId": format!("rule-{name}"),
            "FirewallRuleGroupId": group,
            "Name": name,
            "Priority": 100,
            "Action": "ALLOW",
            "FirewallRuleType": { "AutoAllowlist": { "InitialDataTimeframeHours": 1 } },
        }),
    )
    .await;
    let rule = created
        .get("FirewallRule")
        .expect("the create answers with the FirewallRule")
        .clone();
    let list_id = string_member(
        rule.get("FirewallRuleType")
            .and_then(|rule_type| rule_type.get("AutoAllowlist"))
            .unwrap_or_else(|| panic!("the rule carries FirewallRuleType.AutoAllowlist: {rule}")),
        "AutoAllowlistFirewallDomainListId",
    );
    ok(
        router,
        "UpdateFirewallDomains",
        json!({
            "FirewallDomainListId": list_id,
            "Operation": "ADD",
            "Domains": [RECORDED_DOMAIN],
        }),
    )
    .await;
    Rule {
        group,
        threat_protection_id: string_member(&rule, "FirewallThreatProtectionId"),
        list_id,
    }
}

/// The `DomainName`s one query reports.
async fn reported(router: &MultiServiceRouter, case: &str, body: Value) -> Vec<String> {
    let page = ok(router, "ListFirewallRuleDomains", body).await;
    page.get("Domains")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: the answer carries Domains, got {page}"))
        .iter()
        .map(|domain| string_member(domain, "DomainName"))
        .collect()
}

/// RULE: a request that does not name exactly one of the two views, and one that states
/// `QueryOptions` for the managed-list view, is refused HTTP 400 `ValidationException` with the
/// service's own coded sentence for that fault and the trace clause of the request.
///
/// The rows span what the rules generalise over: both views named together and neither named,
/// each with and without `QueryOptions`; and the managed list named beside each `QueryOptions`
/// member the structure declares, beside several of them at once, and beside a structure
/// carrying none of them at all — the options are the request's whichever of them it states.
#[tokio::test]
async fn the_two_views_refuse_a_request_that_addresses_neither_of_them() {
    let router = emulator();
    let rule = auto_allowlist_rule(&router, "mixed-selectors").await;

    // (case, the request, the sentence it is refused with)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "both views named",
            json!({
                "FirewallRuleGroupId": rule.group,
                "FirewallDomainListId": rule.list_id,
                "FirewallThreatProtectionId": rule.threat_protection_id,
            }),
            SELECTOR_SENTENCE,
        ),
        (
            "both views named beside QueryOptions",
            json!({
                "FirewallRuleGroupId": rule.group,
                "FirewallDomainListId": rule.list_id,
                "FirewallThreatProtectionId": rule.threat_protection_id,
                "QueryOptions": { "DomainStatus": "OBSERVED" },
            }),
            SELECTOR_SENTENCE,
        ),
        (
            "neither view named",
            json!({ "FirewallRuleGroupId": rule.group }),
            SELECTOR_SENTENCE,
        ),
        (
            "neither view named beside QueryOptions",
            json!({
                "FirewallRuleGroupId": rule.group,
                "QueryOptions": { "SortOrder": "ASC" },
            }),
            SELECTOR_SENTENCE,
        ),
        (
            "the managed list beside a review status",
            json!({
                "FirewallRuleGroupId": rule.group,
                "FirewallDomainListId": rule.list_id,
                "QueryOptions": { "DomainStatus": "OBSERVED" },
            }),
            QUERY_OPTIONS_SENTENCE,
        ),
        (
            "the managed list beside a sort attribute",
            json!({
                "FirewallRuleGroupId": rule.group,
                "FirewallDomainListId": rule.list_id,
                "QueryOptions": { "SortBy": "TIME_ADDED" },
            }),
            QUERY_OPTIONS_SENTENCE,
        ),
        (
            "the managed list beside a sort order",
            json!({
                "FirewallRuleGroupId": rule.group,
                "FirewallDomainListId": rule.list_id,
                "QueryOptions": { "SortOrder": "DESC" },
            }),
            QUERY_OPTIONS_SENTENCE,
        ),
        (
            "the managed list beside a name filter",
            json!({
                "FirewallRuleGroupId": rule.group,
                "FirewallDomainListId": rule.list_id,
                "QueryOptions": { "DomainNameFilter": "example" },
            }),
            QUERY_OPTIONS_SENTENCE,
        ),
        (
            "the managed list beside every option at once",
            json!({
                "FirewallRuleGroupId": rule.group,
                "FirewallDomainListId": rule.list_id,
                "QueryOptions": {
                    "DomainStatus": FIREWALL_DOMAIN_STATUS_ALLOWED,
                    "SortBy": "TIME_ADDED",
                    "SortOrder": "ASC",
                    "DomainNameFilter": "example",
                },
            }),
            QUERY_OPTIONS_SENTENCE,
        ),
        (
            "the managed list beside options carrying nothing",
            json!({
                "FirewallRuleGroupId": rule.group,
                "FirewallDomainListId": rule.list_id,
                "QueryOptions": {},
            }),
            QUERY_OPTIONS_SENTENCE,
        ),
    ];

    for (case, body, sentence) in rows {
        let (status, parsed) = call(&router, "ListFirewallRuleDomains", body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: the request must be refused, got {status}: {parsed}"
        );
        assert!(
            error_type(&parsed).contains("ValidationException"),
            "case {case:?}: the refusal must name ValidationException, got {parsed}"
        );
        let said = message(&parsed);
        let (stated, traced) = said
            .split_once(TRACE_CLAUSE)
            .unwrap_or_else(|| panic!("case {case:?}: the refusal states no trace clause: {said}"));
        assert_eq!(
            stated, sentence,
            "case {case:?}: expected the sentence {sentence:?}, got {stated:?}"
        );
        assert!(
            traced.ends_with('"') && traced.len() > 1,
            "case {case:?}: the trace clause carries the request's trace id, got {said:?}"
        );
        for echoed in [
            rule.group.as_str(),
            rule.list_id.as_str(),
            rule.threat_protection_id.as_str(),
        ] {
            assert!(
                !stated.contains(echoed),
                "case {case:?}: the sentence echoes nothing of the request, got {stated:?}"
            );
        }
    }

    // Both views still answer exactly what they held: the managed list reports the domain it
    // was given, rooted, and the review view reports it as the status that list gives it.
    let by_list = reported(
        &router,
        "the managed list after the refusals",
        json!({
            "FirewallRuleGroupId": rule.group,
            "FirewallDomainListId": rule.list_id,
        }),
    )
    .await;
    assert_eq!(
        by_list,
        vec![firewall_domain_canonical(RECORDED_DOMAIN)],
        "the managed-list view still reports the domain the rule allows, got {by_list:?}"
    );
    let by_rule = reported(
        &router,
        "the review view after the refusals",
        json!({
            "FirewallRuleGroupId": rule.group,
            "FirewallThreatProtectionId": rule.threat_protection_id,
            "QueryOptions": { "DomainStatus": FIREWALL_DOMAIN_STATUS_ALLOWED },
        }),
    )
    .await;
    assert_eq!(
        by_rule,
        vec![RECORDED_DOMAIN.to_string()],
        "the review view still reports the rule's own domains, got {by_rule:?}"
    );
}
