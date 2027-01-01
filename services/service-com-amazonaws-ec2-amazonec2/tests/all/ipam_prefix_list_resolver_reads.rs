// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the READ surface of an IPAM prefix list resolver —
//! `GetIpamPrefixListResolverRules`, `GetIpamPrefixListResolverVersions` and
//! `GetIpamPrefixListResolverVersionEntries` — driven over `ec2Query` (README.md /
//! OPERATIONS.md "Wire protocol").
//!
//! The rules under test:
//!
//! * A report of a resolver's CIDR selection rules answers the set its create accepted, in the
//!   resolver's own rule order, with every filter the request names then holding.
//! * A resolver that has come up has created its first version, and that version holds a SNAPSHOT
//!   of what its rules selected at that moment — so a report of its versions answers that version
//!   and a report of the version's entries answers those CIDRs. A request naming no version is
//!   answered with the latest, which "if not specified, the latest version is used" makes of the
//!   member.
//! * Each of those reads refuses a value that is no resolver id at all with
//!   `InvalidIpamPrefixListResolverId.Malformed` and HTTP 400, an id the account holds no resolver
//!   for with `InvalidIpamPrefixListResolverId.NotFound` and HTTP 400 — each message naming the id
//!   the request sent — and a `DryRun` request with `DryRunOperation`, which is answered BEFORE
//!   the id is read at all, so a malformed id does not pre-empt it. None of those is a server
//!   fault.
//!
//! The tables span what those rules generalise over: each rule type of the modelled catalog, a
//! rule with and without conditions, one rule and several, both address families, a version named
//! explicitly and one left to the default, and every one of the three reads.

use std::time::Instant;

use ec2::ops::types::IPAM_PREFIX_LIST_RESOLVER_RULE_TYPE_VALUES;
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{
    POLL_INTERVAL, call, element, emulator, error_code, error_message, poll_deadline,
};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The `AddressFamily` a created resolver selects in.
const ADDRESS_FAMILY_IPV4: &str = "ipv4";

/// A second family, so the table covers more than one.
const ADDRESS_FAMILY_IPV6: &str = "ipv6";

/// The rule types of the modelled catalog, spelled out here rather than imported so the service
/// cannot make this suite pass by agreeing with itself;
/// [`the_asserted_rule_types_are_the_models_own`] holds each to the catalog.
const RULE_TYPE_STATIC_CIDR: &str = "static-cidr";
const RULE_TYPE_IPAM_RESOURCE_CIDR: &str = "ipam-resource-cidr";
const RULE_TYPE_IPAM_POOL_CIDR: &str = "ipam-pool-cidr";

/// The state a resolver that has come up reports.
const CREATE_COMPLETE: &str = "create-complete";

/// The number of the first version a resolver creates.
const FIRST_VERSION: i64 = 1;

/// EC2's code for a value that is no prefix list resolver id at all.
const RESOLVER_ID_MALFORMED: &str = "InvalidIpamPrefixListResolverId.Malformed";

/// EC2's code for a prefix list resolver id the account holds no resolver for.
const RESOLVER_ID_NOT_FOUND: &str = "InvalidIpamPrefixListResolverId.NotFound";

/// How EC2 spells this resource kind in a refusal: its modelled resource type.
const RESOLVER_RESOURCE_TYPE: &str = "ipam-prefix-list-resolver";

/// EC2's code for a parameter value the service cannot read.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// EC2's code for a `DryRun` request that would otherwise have been served, and the status this
/// emulator answers it with.
const DRY_RUN_OPERATION: &str = "DryRunOperation";
const DRY_RUN_STATUS: u16 = 412;

/// A resolver id this account holds no resolver for.
const UNKNOWN_RESOLVER_ID: &str = "ipam-plr-00000000000000000";

/// A `(key, value)` request parameter.
fn p(key: &str, value: &str) -> (String, String) {
    (key.to_string(), value.to_string())
}

/// One call of `action` signed for the Region above.
async fn invoke(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// One call of `action` that must be served, as its body.
async fn served(
    case: &str,
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = invoke(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {action} to be served, got {status} with body {body}"
    );
    body
}

/// The text of the `name` child element of `node`, read with a real XML parser because a reported
/// rule NESTS a list of its own (`conditionSet`, whose entries are `item` elements too).
fn child_text(node: roxmltree::Node<'_, '_>, name: &str) -> Option<String> {
    node.children()
        .find(|child| child.is_element() && child.tag_name().name() == name)
        .and_then(|child| child.text())
        .map(str::to_string)
}

/// The `members` of every item of the `set` element of `body`, in the order the response reported
/// them. An absent member is the empty string, and a member that is a nested list is reported as
/// how many entries it holds.
fn reported_items(case: &str, body: &str, set: &str, members: &[&str]) -> Vec<Vec<String>> {
    let document = roxmltree::Document::parse(body)
        .unwrap_or_else(|error| panic!("case {case:?}: {body} is not XML: {error}"));
    let Some(node) = document
        .descendants()
        .find(|node| node.is_element() && node.tag_name().name() == set)
    else {
        return Vec::new();
    };
    node.children()
        .filter(roxmltree::Node::is_element)
        .map(|item| {
            members
                .iter()
                .map(|member| {
                    if let Some(set) = member.strip_suffix("Set") {
                        let held = item
                            .children()
                            .find(|child| {
                                child.is_element()
                                    && child.tag_name().name() == format!("{set}Set")
                            })
                            .map(|held| {
                                held.children().filter(roxmltree::Node::is_element).count()
                            })
                            .unwrap_or_default();
                        return held.to_string();
                    }
                    child_text(item, member).unwrap_or_default()
                })
                .collect()
        })
        .collect()
}

/// One IPAM the resolvers are created in: the id a create names it by and one of the scopes it
/// came up with, which a rule may select from.
struct CreatedIpam {
    id: String,
    scope: String,
}

/// Create one IPAM through the operation that owns it, and answer what it is named by.
async fn create_ipam(case: &str, router: &MultiServiceRouter) -> CreatedIpam {
    let body = served(case, router, "CreateIpam", &[]).await;
    let read = |name: &str| -> String {
        element(&body, name)
            .unwrap_or_else(|| panic!("case {case:?}: no <{name}> on the created IPAM in {body}"))
    };
    CreatedIpam {
        id: read("ipamId"),
        scope: read("privateDefaultScopeId"),
    }
}

/// One requested CIDR selection rule: its type and the members that type carries.
struct RuleRequest {
    rule_type: &'static str,
    static_cidr: Option<&'static str>,
    /// Whether the rule selects from the IPAM's own default scope.
    scope: bool,
    resource_type: Option<&'static str>,
    /// `(operation, cidr)` of each condition the rule carries.
    conditions: &'static [(&'static str, &'static str)],
}

/// The form fields for `rules`, as ec2Query flattens the `Rules` list into indexed `Rule.N` keys.
fn rule_params(rules: &[RuleRequest], ipam: &CreatedIpam) -> Vec<(String, String)> {
    let mut params = Vec::new();
    for (index, rule) in rules.iter().enumerate() {
        let position = index + 1;
        params.push(p(&format!("Rule.{position}.RuleType"), rule.rule_type));
        if let Some(cidr) = rule.static_cidr {
            params.push(p(&format!("Rule.{position}.StaticCidr"), cidr));
        }
        if rule.scope {
            params.push(p(&format!("Rule.{position}.IpamScopeId"), &ipam.scope));
        }
        if let Some(resource_type) = rule.resource_type {
            params.push(p(
                &format!("Rule.{position}.ResourceType"),
                resource_type,
            ));
        }
        for (condition, (operation, cidr)) in rule.conditions.iter().enumerate() {
            let condition = condition + 1;
            params.push(p(
                &format!("Rule.{position}.Condition.{condition}.Operation"),
                operation,
            ));
            params.push(p(
                &format!("Rule.{position}.Condition.{condition}.Cidr"),
                cidr,
            ));
        }
    }
    params
}

/// Create one resolver in `ipam` with `rules`, wait for it to come up, and answer its id.
async fn create_resolver(
    case: &str,
    router: &MultiServiceRouter,
    ipam: &CreatedIpam,
    address_family: &str,
    rules: &[RuleRequest],
) -> String {
    let mut params = vec![
        p("IpamId", &ipam.id),
        p("AddressFamily", address_family),
    ];
    params.extend(rule_params(rules, ipam));
    let body = served(case, router, "CreateIpamPrefixListResolver", &params).await;
    let resolver_id = element(&body, "ipamPrefixListResolverId")
        .unwrap_or_else(|| panic!("case {case:?}: the created resolver has no id: {body}"));
    poll_until_resolver_state(case, router, &resolver_id, CREATE_COMPLETE).await;
    resolver_id
}

/// Look again until the resolver reports `wanted`, or [`poll_deadline`] passes: what is waited on
/// is the STATE the resolver reports, never a span of time.
async fn poll_until_resolver_state(
    case: &str,
    router: &MultiServiceRouter,
    resolver_id: &str,
    wanted: &str,
) {
    let deadline = Instant::now() + poll_deadline();
    loop {
        let body = served(
            case,
            router,
            "DescribeIpamPrefixListResolvers",
            &[p("IpamPrefixListResolverId.1", resolver_id)],
        )
        .await;
        let reported = element(&body, "state").unwrap_or_default();
        if reported == wanted {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {resolver_id} never reached {wanted:?}, last reported {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Every `(ruleType, staticCidr, ipamScopeId, conditions)` row `GetIpamPrefixListResolverRules`
/// reports, with `extra` form fields.
async fn reported_rules(
    case: &str,
    router: &MultiServiceRouter,
    resolver_id: &str,
    extra: &[(String, String)],
) -> Vec<Vec<String>> {
    let mut params = vec![p("IpamPrefixListResolverId", resolver_id)];
    params.extend(extra.iter().cloned());
    let body = served(case, router, "GetIpamPrefixListResolverRules", &params).await;
    reported_items(
        case,
        &body,
        "ruleSet",
        &["ruleType", "staticCidr", "ipamScopeId", "conditionSet"],
    )
}

/// Every version number `GetIpamPrefixListResolverVersions` reports, with `extra` form fields.
async fn reported_versions(
    case: &str,
    router: &MultiServiceRouter,
    resolver_id: &str,
    extra: &[(String, String)],
) -> Vec<String> {
    let mut params = vec![p("IpamPrefixListResolverId", resolver_id)];
    params.extend(extra.iter().cloned());
    let body = served(case, router, "GetIpamPrefixListResolverVersions", &params).await;
    reported_items(
        case,
        &body,
        "ipamPrefixListResolverVersionSet",
        &["version"],
    )
    .into_iter()
    .map(|members| members[0].clone())
    .collect()
}

/// Every CIDR `GetIpamPrefixListResolverVersionEntries` reports, with `extra` form fields.
async fn reported_entries(
    case: &str,
    router: &MultiServiceRouter,
    resolver_id: &str,
    extra: &[(String, String)],
) -> Vec<String> {
    let mut params = vec![p("IpamPrefixListResolverId", resolver_id)];
    params.extend(extra.iter().cloned());
    let body = served(
        case,
        router,
        "GetIpamPrefixListResolverVersionEntries",
        &params,
    )
    .await;
    reported_items(case, &body, "entrySet", &["cidr"])
        .into_iter()
        .map(|members| members[0].clone())
        .collect()
}

/// The rule types this suite asserts on are the model's own, so a row cannot pin a word the API
/// does not have.
#[test]
fn the_asserted_rule_types_are_the_models_own() {
    for word in [
        RULE_TYPE_STATIC_CIDR,
        RULE_TYPE_IPAM_RESOURCE_CIDR,
        RULE_TYPE_IPAM_POOL_CIDR,
    ] {
        assert!(
            IPAM_PREFIX_LIST_RESOLVER_RULE_TYPE_VALUES.contains(&word),
            "expected {word:?} to be a member of the modelled catalog, which carries {catalog:?}",
            catalog = IPAM_PREFIX_LIST_RESOLVER_RULE_TYPE_VALUES
        );
    }
}

/// A report of a resolver's rules answers the set its create accepted, in the resolver's own rule
/// order, and the version it created snapshots what those rules selected.
#[tokio::test]
async fn a_resolver_reports_its_rules_and_the_snapshot_of_its_first_version() {
    // Each row is a distinct rule set — one rule and several, each rule type of the catalog, with
    // and without conditions, both address families — paired with the rules the report must
    // answer and the CIDRs the version must have snapshotted. A `static-cidr` rule names its
    // prefix outright, so what it selects is that prefix; a rule selecting from the IPAM's scope
    // selects the resource CIDRs IPAM monitors there, and a fresh account holds no resource at
    // all, so such a rule selects nothing.
    struct Row {
        case: &'static str,
        address_family: &'static str,
        rules: Vec<RuleRequest>,
        /// `(ruleType, staticCidr, names a scope, how many conditions)` per reported rule.
        expected_rules: Vec<(&'static str, &'static str, bool, usize)>,
        expected_entries: Vec<&'static str>,
    }
    let rows = vec![
        Row {
            case: "one static prefix",
            address_family: ADDRESS_FAMILY_IPV4,
            rules: vec![RuleRequest {
                rule_type: RULE_TYPE_STATIC_CIDR,
                static_cidr: Some("10.0.0.0/16"),
                scope: false,
                resource_type: None,
                conditions: &[],
            }],
            expected_rules: vec![(RULE_TYPE_STATIC_CIDR, "10.0.0.0/16", false, 0)],
            expected_entries: vec!["10.0.0.0/16"],
        },
        Row {
            case: "two static prefixes and a resource rule with a condition",
            address_family: ADDRESS_FAMILY_IPV4,
            rules: vec![
                RuleRequest {
                    rule_type: RULE_TYPE_STATIC_CIDR,
                    static_cidr: Some("192.0.2.0/24"),
                    scope: false,
                    resource_type: None,
                    conditions: &[],
                },
                RuleRequest {
                    rule_type: RULE_TYPE_IPAM_RESOURCE_CIDR,
                    static_cidr: None,
                    scope: true,
                    resource_type: Some("vpc"),
                    conditions: &[("equals", "10.1.0.0/16")],
                },
                RuleRequest {
                    rule_type: RULE_TYPE_STATIC_CIDR,
                    static_cidr: Some("10.2.0.0/16"),
                    scope: false,
                    resource_type: None,
                    conditions: &[],
                },
            ],
            expected_rules: vec![
                (RULE_TYPE_STATIC_CIDR, "192.0.2.0/24", false, 0),
                (RULE_TYPE_IPAM_RESOURCE_CIDR, "", true, 1),
                (RULE_TYPE_STATIC_CIDR, "10.2.0.0/16", false, 0),
            ],
            // Ascending prefix order, which is how the snapshot is held.
            expected_entries: vec!["10.2.0.0/16", "192.0.2.0/24"],
        },
        Row {
            case: "a pool rule over the IPAM's scope, which holds no provisioned range",
            address_family: ADDRESS_FAMILY_IPV6,
            rules: vec![RuleRequest {
                rule_type: RULE_TYPE_IPAM_POOL_CIDR,
                static_cidr: None,
                scope: true,
                resource_type: None,
                conditions: &[],
            }],
            expected_rules: vec![(RULE_TYPE_IPAM_POOL_CIDR, "", true, 0)],
            expected_entries: Vec::new(),
        },
    ];

    for row in rows {
        let case = row.case;
        let (router, _engine) = emulator();
        let ipam = create_ipam(case, &router).await;
        let resolver_id =
            create_resolver(case, &router, &ipam, row.address_family, &row.rules).await;

        let reported = reported_rules(case, &router, &resolver_id, &[]).await;
        let expected: Vec<Vec<String>> = row
            .expected_rules
            .iter()
            .map(|(rule_type, static_cidr, scope, conditions)| {
                vec![
                    (*rule_type).to_string(),
                    (*static_cidr).to_string(),
                    if *scope {
                        ipam.scope.clone()
                    } else {
                        String::new()
                    },
                    conditions.to_string(),
                ]
            })
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the rules {expected:?}, got {reported:?}"
        );

        let versions = reported_versions(case, &router, &resolver_id, &[]).await;
        assert_eq!(
            versions,
            vec![FIRST_VERSION.to_string()],
            "case {case:?}: a resolver that has come up has created its first version, got \
             {versions:?}"
        );

        // The version named explicitly and the zero a client sends for an unset long — the only
        // form "if not specified" can take, the member being modelled `@required` — answer the
        // same snapshot.
        for (named, extra) in [
            ("the version named explicitly", {
                vec![p(
                    "IpamPrefixListResolverVersion",
                    &FIRST_VERSION.to_string(),
                )]
            }),
            (
                "no particular version, which is the latest",
                vec![p("IpamPrefixListResolverVersion", "0")],
            ),
        ] {
            let entries = reported_entries(case, &router, &resolver_id, &extra).await;
            assert_eq!(
                entries,
                row.expected_entries
                    .iter()
                    .map(|cidr| (*cidr).to_string())
                    .collect::<Vec<_>>(),
                "case {case:?} with {named}: expected the snapshot \
                 {expected:?}, got {entries:?}",
                expected = row.expected_entries
            );
        }
    }
}

/// The rule report narrows to the filter the request names and pages in the resolver's own rule
/// order.
#[tokio::test]
async fn the_rule_report_filters_and_pages() {
    let (router, _engine) = emulator();
    let case = "three rules of two types";
    let ipam = create_ipam(case, &router).await;
    let resolver_id = create_resolver(
        case,
        &router,
        &ipam,
        ADDRESS_FAMILY_IPV4,
        &[
            RuleRequest {
                rule_type: RULE_TYPE_STATIC_CIDR,
                static_cidr: Some("10.0.0.0/16"),
                scope: false,
                resource_type: None,
                conditions: &[],
            },
            RuleRequest {
                rule_type: RULE_TYPE_IPAM_RESOURCE_CIDR,
                static_cidr: None,
                scope: true,
                resource_type: Some("subnet"),
                conditions: &[],
            },
            RuleRequest {
                rule_type: RULE_TYPE_STATIC_CIDR,
                static_cidr: Some("10.1.0.0/16"),
                scope: false,
                resource_type: None,
                conditions: &[],
            },
        ],
    )
    .await;

    for (case, filters, expected) in [
        (
            "the static rules",
            vec![
                p("Filter.1.Name", "rule-type"),
                p("Filter.1.Value.1", RULE_TYPE_STATIC_CIDR),
            ],
            vec!["10.0.0.0/16", "10.1.0.0/16"],
        ),
        (
            "one static prefix by value",
            vec![
                p("Filter.1.Name", "static-cidr"),
                p("Filter.1.Value.1", "10.1.0.0/16"),
            ],
            vec!["10.1.0.0/16"],
        ),
    ] {
        let reported = reported_rules(case, &router, &resolver_id, &filters).await;
        let prefixes: Vec<String> = reported.iter().map(|rule| rule[1].clone()).collect();
        assert_eq!(
            prefixes,
            expected
                .iter()
                .map(|cidr| (*cidr).to_string())
                .collect::<Vec<_>>(),
            "case {case:?}: expected {expected:?}, got {reported:?}"
        );
    }

    let case = "a filter name the operation does not resolve";
    let (status, body) = invoke(
        &router,
        "GetIpamPrefixListResolverRules",
        &[
            p("IpamPrefixListResolverId", &resolver_id),
            p("Filter.1.Name", "not-a-filter"),
            p("Filter.1.Value.1", "anything"),
        ],
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, INVALID_PARAMETER_VALUE),
        "case {case:?}: expected HTTP 400 {INVALID_PARAMETER_VALUE}, got {status} with body {body}"
    );

    let case = "a page of two";
    let body = served(
        case,
        &router,
        "GetIpamPrefixListResolverRules",
        &[
            p("IpamPrefixListResolverId", &resolver_id),
            p("MaxResults", "2"),
        ],
    )
    .await;
    let token = element(&body, "nextToken").unwrap_or_default();
    assert!(
        !token.is_empty(),
        "case {case:?}: a page with a rule behind it carries a token, got body {body}"
    );
    let resumed = reported_rules(
        case,
        &router,
        &resolver_id,
        &[p("MaxResults", "2"), p("NextToken", &token)],
    )
    .await;
    assert_eq!(
        resumed.len(),
        1,
        "case {case:?}: the walk resumes after the rule the token names, got {resumed:?}"
    );
    assert_eq!(
        resumed[0][1], "10.1.0.0/16",
        "case {case:?}: the last rule of the resolver's own order follows, got {resumed:?}"
    );
}

/// Each of the three reads refuses an unknown resolver id with the resource's own `NotFound` and
/// HTTP 400, answers a `DryRun` request with `DryRunOperation`, and refuses a version the
/// resolver holds no snapshot of.
#[tokio::test]
async fn the_reads_refuse_what_they_cannot_report() {
    let actions = [
        ("GetIpamPrefixListResolverRules", Vec::new()),
        ("GetIpamPrefixListResolverVersions", Vec::new()),
        (
            "GetIpamPrefixListResolverVersionEntries",
            vec![p("IpamPrefixListResolverVersion", "1")],
        ),
    ];

    let (router, _engine) = emulator();
    let case = "a resolver the account really holds";
    let ipam = create_ipam(case, &router).await;
    let held = create_resolver(
        case,
        &router,
        &ipam,
        ADDRESS_FAMILY_IPV4,
        &[RuleRequest {
            rule_type: RULE_TYPE_STATIC_CIDR,
            static_cidr: Some("10.0.0.0/16"),
            scope: false,
            resource_type: None,
            conditions: &[],
        }],
    )
    .await;

    for (action, extra) in &actions {
        let mut params = vec![p("IpamPrefixListResolverId", UNKNOWN_RESOLVER_ID)];
        params.extend(extra.iter().cloned());
        let (status, body) = invoke(&router, action, &params).await;
        let case = format!("{action} with an id the account holds nothing for");
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, RESOLVER_ID_NOT_FOUND),
            "case {case:?}: expected HTTP 400 {RESOLVER_ID_NOT_FOUND}, got {status} with body \
             {body}"
        );
        assert_eq!(
            error_message(&body),
            format!("The {RESOLVER_RESOURCE_TYPE} ID '{UNKNOWN_RESOLVER_ID}' does not exist"),
            "case {case:?}: the refusal names the id the request sent, got body {body}"
        );

        // Each kind of value that is outside the form this service issues: the resource's full
        // type spelled as a prefix, a bare word, a suffix that is not hexadecimal, and the empty
        // string.
        for (form, id) in [
            (
                "the resource type spelled as a prefix",
                "ipam-prefix-list-resolver-0aaaaaaaaaaaaaaaa",
            ),
            ("a bare word", "not-a-resolver"),
            ("a suffix that is not hexadecimal", "ipam-plr-zzzzzzzz"),
            ("the empty string", ""),
        ] {
            let mut params = vec![p("IpamPrefixListResolverId", id)];
            params.extend(extra.iter().cloned());
            let (status, body) = invoke(&router, action, &params).await;
            let case = format!("{action} with {form}");
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, RESOLVER_ID_MALFORMED),
                "case {case:?}: expected HTTP 400 {RESOLVER_ID_MALFORMED}, got {status} with body \
                 {body}"
            );
            assert_eq!(
                error_message(&body),
                format!("The {RESOLVER_RESOURCE_TYPE} ID '{id}' is malformed"),
                "case {case:?}: the refusal names the value the request sent, got body {body}"
            );

            // The SAME request as a dry run is answered for the CALLER instead: the flag is
            // answered before the id is read at all.
            let mut params = vec![p("IpamPrefixListResolverId", id), p("DryRun", "true")];
            params.extend(extra.iter().cloned());
            let (status, body) = invoke(&router, action, &params).await;
            let case = format!("{action} as a dry run with {form}");
            assert_eq!(
                (status, error_code(&body).as_str()),
                (DRY_RUN_STATUS, DRY_RUN_OPERATION),
                "case {case:?}: expected HTTP {DRY_RUN_STATUS} {DRY_RUN_OPERATION}, got {status} \
                 with body {body}"
            );
        }

        let mut params = vec![p("IpamPrefixListResolverId", &held), p("DryRun", "true")];
        params.extend(extra.iter().cloned());
        let (status, body) = invoke(&router, action, &params).await;
        let case = format!("{action} as a dry run");
        assert_eq!(
            (status, error_code(&body).as_str()),
            (DRY_RUN_STATUS, DRY_RUN_OPERATION),
            "case {case:?}: expected HTTP {DRY_RUN_STATUS} {DRY_RUN_OPERATION}, got {status} with \
             body {body}"
        );
    }

    // A version number the resolver holds no snapshot of: one past the only version it created,
    // and one far beyond it.
    for (case, version) in [
        ("the version after the only one", "2"),
        ("a version far beyond the resolver's own", "4096"),
    ] {
        let (status, body) = invoke(
            &router,
            "GetIpamPrefixListResolverVersionEntries",
            &[
                p("IpamPrefixListResolverId", &held),
                p("IpamPrefixListResolverVersion", version),
            ],
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, INVALID_PARAMETER_VALUE),
            "case {case:?}: expected HTTP 400 {INVALID_PARAMETER_VALUE}, got {status} with body \
             {body}"
        );
    }

    // A version number the resolver holds no snapshot of selects NOTHING in the version report,
    // which filters rather than refuses: "specific version numbers to retrieve".
    let case = "a version report narrowed to a number the resolver has no version of";
    let versions = reported_versions(
        case,
        &router,
        &held,
        &[p("IpamPrefixListResolverVersion.1", "7")],
    )
    .await;
    assert!(
        versions.is_empty(),
        "case {case:?}: expected no version back, got {versions:?}"
    );
}
