// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the redirection policy a DNS Firewall rule carries:
//! `FirewallRule$FirewallDomainRedirectionAction`.
//!
//! Every case goes over the wire the service actually speaks (awsJson1_1,
//! `POST /` with `X-Amz-Target: Route53Resolver.<OperationName>`), through the
//! shared [`super::harness`], so what is asserted is the HTTP behaviour and not
//! a handler called directly.
//!
//! What these cases pin is the rule the slice implements: the member has a
//! DOCUMENTED default — "`INSPECT_REDIRECTION_DOMAIN`: (Default) inspects all
//! domains in the redirection chain"
//! (`smithy_query(query="shape",shape="FirewallRule")`) — so a rule created
//! without it is STORED holding that default, and every projection of the rule
//! reports the value the rule holds. The default belongs to the member and not
//! to one match source: a rule matching a domain list, a built-in detector, an
//! Amazon Web Services-managed category or its own allowlist carries it alike —
//! and an AutoAllowlist rule, which "always inspects redirection domains" and
//! cannot state the member at all, carries exactly the same value.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53resolver_route53resolver::state::{
    FIREWALL_DOMAIN_REDIRECTION_INSPECT, MANAGED_FIREWALL_DOMAIN_LISTS,
};

use super::harness::{emulator, ok, string_member};

/// The member every case reads.
const MEMBER: &str = "FirewallDomainRedirectionAction";

/// The other value the modelled enum carries
/// (`smithy_query(query="shape",shape="FirewallDomainRedirectionAction")` —
/// `[INSPECT_REDIRECTION_DOMAIN, TRUST_REDIRECTION_DOMAIN]`), which a request
/// may state instead of the default.
const TRUST: &str = "TRUST_REDIRECTION_DOMAIN";

/// One Amazon Web Services-managed content category and one advanced threat
/// category, as `ListFirewallRuleTypes` publishes them for their variants
/// (`service::state::PUBLISHED_CONTENT_CATEGORIES`,
/// `service::state::PUBLISHED_THREAT_CATEGORIES`). Neither is a category the
/// recorded fixture named.
const CONTENT_CATEGORY: &str = "GAMBLING";
const THREAT_CATEGORY: &str = "BOTNET_COMMAND_AND_CONTROL";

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

/// The `FirewallRule` of a create or delete response.
fn rule_of(body: &Value) -> &Value {
    body.get("FirewallRule")
        .expect("the response carries a FirewallRule")
}

/// The rule named `name` as `ListFirewallRules` reports it in `group`.
async fn listed_rule(router: &MultiServiceRouter, group: &str, name: &str) -> Value {
    let listed = ok(
        router,
        "ListFirewallRules",
        json!({ "FirewallRuleGroupId": group }),
    )
    .await;
    listed
        .get("FirewallRules")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("the listing carries FirewallRules, got {listed}"))
        .iter()
        .find(|rule| string_member(rule, "Name") == name)
        .unwrap_or_else(|| panic!("the listing reports the rule {name:?}, got {listed}"))
        .clone()
}

/// One row of the redirection table: the match source the rule declares, what
/// the request states for the member, and the value every projection of the
/// rule must then report.
struct RedirectionCase {
    case: &'static str,
    /// What the request carries beside `CreatorRequestId`, `Name`, `Priority`
    /// and `FirewallRuleGroupId` — the match source and the settings it needs.
    members: Value,
    priority: i64,
    expected: &'static str,
    /// "A rule group can contain one AutoAllowlist rule", so such a row is
    /// created in a group of its own.
    own_group: bool,
}

/// The rows, built from the ids the service minted for the lists of the case.
fn redirection_cases(own_list: &str, managed_list: &str) -> Vec<RedirectionCase> {
    vec![
        RedirectionCase {
            case: "a domain-list rule that states no redirection action",
            members: json!({ "FirewallDomainListId": own_list, "Action": "ALERT" }),
            priority: 100,
            expected: FIREWALL_DOMAIN_REDIRECTION_INSPECT,
            own_group: false,
        },
        RedirectionCase {
            case: "a domain-list rule that trusts the redirection chain",
            members: json!({
                "FirewallDomainListId": own_list,
                "Action": "BLOCK",
                "BlockResponse": "NXDOMAIN",
                "Qtype": "AAAA",
                MEMBER: TRUST,
            }),
            priority: 200,
            expected: TRUST,
            own_group: false,
        },
        RedirectionCase {
            case: "a domain-list rule that states the default itself",
            members: json!({
                "FirewallDomainListId": own_list,
                "Action": "ALLOW",
                "Qtype": "MX",
                MEMBER: FIREWALL_DOMAIN_REDIRECTION_INSPECT,
            }),
            priority: 300,
            expected: FIREWALL_DOMAIN_REDIRECTION_INSPECT,
            own_group: false,
        },
        RedirectionCase {
            case: "a rule on a domain list DNS Firewall publishes itself",
            members: json!({ "FirewallDomainListId": managed_list, "Action": "ALERT" }),
            priority: 400,
            expected: FIREWALL_DOMAIN_REDIRECTION_INSPECT,
            own_group: false,
        },
        RedirectionCase {
            case: "a rule matching the flat DnsThreatProtection detector",
            members: json!({
                "DnsThreatProtection": "DGA",
                "ConfidenceThreshold": "HIGH",
                "Action": "ALERT",
            }),
            priority: 500,
            expected: FIREWALL_DOMAIN_REDIRECTION_INSPECT,
            own_group: false,
        },
        RedirectionCase {
            case: "a rule matching a detector through the rule-type union",
            members: json!({
                "FirewallRuleType": {
                    "DnsThreatProtection": {
                        "Value": "DNS_TUNNELING",
                        "ConfidenceThreshold": "LOW",
                    },
                },
                "Action": "BLOCK",
                "BlockResponse": "NODATA",
            }),
            priority: 600,
            expected: FIREWALL_DOMAIN_REDIRECTION_INSPECT,
            own_group: false,
        },
        RedirectionCase {
            case: "a rule matching a managed content category",
            members: json!({
                "FirewallRuleType": {
                    "FirewallAdvancedContentCategory": { "Category": CONTENT_CATEGORY },
                },
                "Action": "ALERT",
            }),
            priority: 700,
            expected: FIREWALL_DOMAIN_REDIRECTION_INSPECT,
            own_group: false,
        },
        RedirectionCase {
            case: "a rule matching a managed advanced threat category, trusting the chain",
            members: json!({
                "FirewallRuleType": {
                    "FirewallAdvancedThreatCategory": { "Category": THREAT_CATEGORY },
                },
                "Action": "BLOCK",
                "BlockResponse": "NODATA",
                MEMBER: TRUST,
            }),
            priority: 800,
            expected: TRUST,
            own_group: false,
        },
        RedirectionCase {
            case: "an AutoAllowlist rule, which cannot state the member at all",
            members: json!({
                "FirewallRuleType": { "AutoAllowlist": { "InitialDataTimeframeHours": 24 } },
                "Action": "ALLOW",
            }),
            priority: 900,
            expected: FIREWALL_DOMAIN_REDIRECTION_INSPECT,
            own_group: true,
        },
    ]
}

/// Every projection of a created rule reports the redirection action the rule
/// holds — the value the request stated, or the member's documented default
/// when the request stated none.
///
/// The rows span what the rule generalises over: each match source a rule may
/// declare (a domain list of the account, one DNS Firewall publishes itself, the
/// flat detector, each variant of the rule-type union, and the AutoAllowlist
/// rule that cannot carry the member), each value the modelled enum declares,
/// and the member left out. The three readers of one rule — the create, the
/// listing and the delete — are asserted to agree for every row.
#[tokio::test]
async fn every_projection_of_a_rule_reports_the_redirection_action_it_holds() {
    let router = emulator();
    let shared_group = rule_group(&router, "redirection-group").await;
    let own_list = domain_list(&router, "redirection-list").await;
    // The first list DNS Firewall publishes to every account, which a rule may
    // name exactly as it names one of this account's own.
    let managed_list = MANAGED_FIREWALL_DOMAIN_LISTS[0].id();

    for (index, row) in redirection_cases(&own_list, managed_list)
        .into_iter()
        .enumerate()
    {
        let RedirectionCase {
            case,
            members,
            priority,
            expected,
            own_group,
        } = row;
        let group = if own_group {
            rule_group(&router, &format!("redirection-group-{index}")).await
        } else {
            shared_group.clone()
        };
        let name = format!("redirection-rule-{index}");

        let mut body = json!({
            "CreatorRequestId": format!("redirection-{index}"),
            "FirewallRuleGroupId": group,
            "Name": name,
            "Priority": priority,
        });
        let object = body.as_object_mut().expect("the request body is an object");
        for (member, value) in members
            .as_object()
            .expect("the case's members are an object")
            .clone()
        {
            object.insert(member, value);
        }

        let created = ok(&router, "CreateFirewallRule", body).await;
        let made = rule_of(&created).clone();
        assert_eq!(
            made.get(MEMBER).and_then(Value::as_str),
            Some(expected),
            "case {case:?}: the create must report {MEMBER} {expected:?}, got {made}"
        );

        let listed = listed_rule(&router, &group, &name).await;
        assert_eq!(
            listed.get(MEMBER).and_then(Value::as_str),
            Some(expected),
            "case {case:?}: the listing must report {MEMBER} {expected:?}, got {listed}"
        );

        // The delete names the rule by the source it matches on, which is the
        // domain list for a domain-list rule and the threat-protection id for
        // every other kind, and by the query type it evaluates.
        let mut selector = json!({ "FirewallRuleGroupId": group });
        let selector_object = selector.as_object_mut().expect("the selector is an object");
        match made.get("FirewallDomainListId") {
            Some(list_id) => {
                selector_object.insert("FirewallDomainListId".to_string(), list_id.clone());
            }
            None => {
                selector_object.insert(
                    "FirewallThreatProtectionId".to_string(),
                    made.get("FirewallThreatProtectionId")
                        .unwrap_or_else(|| {
                            panic!(
                                "case {case:?}: a rule matching no domain list reports a \
                                 FirewallThreatProtectionId, got {made}"
                            )
                        })
                        .clone(),
                );
            }
        }
        if let Some(qtype) = made.get("Qtype") {
            selector_object.insert("Qtype".to_string(), qtype.clone());
        }
        let deleted = ok(&router, "DeleteFirewallRule", selector).await;
        let gone = rule_of(&deleted).clone();
        assert_eq!(
            gone.get(MEMBER).and_then(Value::as_str),
            Some(expected),
            "case {case:?}: the delete must report {MEMBER} {expected:?}, got {gone}"
        );
    }
}
