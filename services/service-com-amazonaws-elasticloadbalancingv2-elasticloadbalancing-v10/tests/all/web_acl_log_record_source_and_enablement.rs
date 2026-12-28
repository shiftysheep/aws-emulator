// SPDX-License-Identifier: CC0-1.0

//! What a web ACL in front of an Application Load Balancer records about a request NO RULE GROUP
//! decided: which rule of the web ACL itself ended the evaluation, WHERE the request arrived, and
//! what the logging configuration keeps out of the record.
//!
//! The rule under test: **while the web ACL associated with a load balancer carries a logging
//! configuration, the record of each request it evaluates names the rule that ENDED the evaluation
//! with its kind — a rule of the web ACL itself, or the web ACL's own `DefaultAction` where no rule
//! matched, both of kind `REGULAR` — carries an EMPTY `ruleGroupList` for a web ACL whose rules
//! reference no rule group, names the protected resource the request arrived at, and shows each
//! request component the configuration's `RedactedFields` names as redacted rather than as the
//! client sent it. Until a logging configuration is put, the same web ACL in front of the same
//! address decides requests and records nothing.**
//!
//! The grounds. A `LoggingConfiguration` "defines an association between logging destinations and a
//! web ACL resource, for logging from WAF" and `PutLoggingConfiguration` "enables the specified
//! LoggingConfiguration, to start logging from a web ACL", so a web ACL carrying none logs nothing;
//! `LoggingConfiguration$RedactedFields` are "the parts of the request that you want to keep out of
//! the logs… the `HEADER` field in the logs will be `REDACTED`"; and
//! `AssociateWebACLRequest$ResourceArn` names an Application Load Balancer as a protected resource
//! form, which is why the record names this service's resource as its source.
//!
//! What this suite adds beside its siblings: [`crate::web_acl_log_records_per_request`] pins that
//! every evaluated request leaves exactly one record, and
//! [`crate::web_acl_log_record_rule_group_attribution`] pins the attribution INSIDE the records of a
//! request a referenced rule GROUP decided. This one is the other half of the same rule — the
//! decisions that belong to the web ACL ITSELF, the resource the request arrived at, the redaction
//! applied to what is written, and the enablement the whole record depends on. It replaces the
//! second driving of these rows over the assembled router
//! (`core/router/tests/all/elbv2_published_address_logs_its_web_acl_decisions.rs`), which cost the
//! router's one test target its link budget for a rule the owning crate pins here.
//!
//! The rows differ along what the rule generalises over: WHICH rule of the web ACL ended the
//! evaluation (a rule of its own, its `DefaultAction`), the request COMPONENT that rule inspects
//! (the URI path, a single header), the ACTION applied (`BLOCK`, `ALLOW`), whether the web ACL has
//! any rules at all, and which components the configuration redacts (none, a header and the query
//! string).
//!
//! The wire harness, the WAFv2 and CloudWatch Logs resources and the reader of a destination come
//! from `web_acl_log_records_per_request` and `web_acl_enforcement`; the data-plane request and the
//! move to `active` are `alb_data_plane`'s. Nothing here restates them.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::service::logs::REDACTED;
use smithy_server_runtime::MultiServiceRouter;

use crate::alb_data_plane::{create_load_balancer, send, settle};
use crate::web_acl_enforcement::{byte_match, create_web_acl, rule, waf_ok, WebAcl, BLOCK_STATUS};
use crate::web_acl_log_records_per_request::{
    create_listener, emulator_with_waf_and_logs, header_shown, log_destination, log_to, records_in,
    DEFAULT_ACTION_RULE, PROBE_HEADER, REGULAR_TYPE, SERVED_BODY, SERVED_STATUS, WAF_LOGS_PREFIX,
};

/// The `httpSourceName` of a request that arrived at an Application Load Balancer, from the table
/// the service that WRITES the record keys by the owning service
/// (`services/service-com-amazonaws-wafv2-awswaf-20190729/src/service/logs.rs`, where
/// `elasticloadbalancing` is paired with it).
const ALB_SOURCE: &str = "ALB";

/// The two values the probe header carries: the one a blocking rule matches exactly, and one no
/// rule of any row matches.
const MATCHING_PROBE: &str = "deny-me";
const UNMATCHED_PROBE: &str = "let-me-in";

/// The web ACL rule that inspects the URI PATH, and the path it blocks.
const PATH_RULE: &str = "block-the-path";
const BLOCKED_PATH: &str = "/admin";

/// The web ACL rule that inspects a SINGLE HEADER.
const HEADER_RULE: &str = "block-the-probe";

/// A rule of the web ACL itself blocking [`BLOCKED_PATH`] on the URI path.
fn own_path_rule() -> Value {
    json!([rule(
        PATH_RULE,
        byte_match(json!({ "UriPath": {} }), BLOCKED_PATH, "EXACTLY"),
        json!({ "Block": {} }),
    )])
}

/// A rule of the web ACL itself blocking [`MATCHING_PROBE`] on the probe header.
fn own_header_rule() -> Value {
    json!([rule(
        HEADER_RULE,
        byte_match(
            json!({ "SingleHeader": { "Name": PROBE_HEADER } }),
            MATCHING_PROBE,
            "EXACTLY",
        ),
        json!({ "Block": {} }),
    )])
}

/// One row: the web ACL in front of the load balancer, the request the client sends on the
/// published address, and what the record that request leaves must say.
struct Row {
    case: &'static str,
    /// The log group this row's record is delivered into, which doubles as the name of the row's
    /// own web ACL. A WAF logging destination's name must begin with the prefix WAF requires.
    group: &'static str,
    /// `WebACL$DefaultAction`.
    default_action: fn() -> Value,
    /// `WebACL$Rules` — never a rule group reference, which is this suite's subject.
    rules: fn() -> Value,
    /// `LoggingConfiguration$RedactedFields`, left off where the row configures none.
    redacted_fields: Option<fn() -> Value>,
    /// The request: the target it asks for and the value the probe header carries.
    target: &'static str,
    probe: &'static str,
    /// The status the client is answered with on the published address.
    status: u16,
    /// What the record must say about the decision the request was given.
    decided: Decided,
    /// What the record's `httpRequest` must show for the path, the query string and the probe
    /// header the client sent.
    uri: &'static str,
    args: &'static str,
    header: &'static str,
}

/// What the record must say about the DECISION one request was given: the action applied and the
/// rule that ended the evaluation.
struct Decided {
    action: &'static str,
    terminating: &'static str,
}

/// The decision a row expects, written as the record reports it.
fn decided(action: &'static str, terminating: &'static str) -> Decided {
    Decided {
        action,
        terminating,
    }
}

/// A row whose web ACL allows by default and redacts nothing.
fn row(
    case: &'static str,
    group: &'static str,
    rules: fn() -> Value,
    target: &'static str,
    probe: &'static str,
    status: u16,
    decided: Decided,
) -> Row {
    Row {
        case,
        group,
        default_action: || json!({ "Allow": {} }),
        rules,
        redacted_fields: None,
        target,
        probe,
        status,
        decided,
        uri: target,
        args: "",
        header: probe,
    }
}

/// Every row of the table.
fn rows() -> Vec<Row> {
    vec![
        row(
            "a rule of the web ACL itself, on the URI path, ends the evaluation",
            "aws-waf-logs-alb-own-path-blocked",
            own_path_rule,
            BLOCKED_PATH,
            UNMATCHED_PROBE,
            BLOCK_STATUS,
            decided("BLOCK", PATH_RULE),
        ),
        Row {
            // The same web ACL and a path its rule does not match, with a query string the
            // configuration redacts nothing of: the default action decides and the record shows
            // the request as the client sent it.
            args: "let=me",
            uri: "/allowed",
            ..row(
                "the same web ACL's own rule matching nothing, so the default action allows",
                "aws-waf-logs-alb-own-path-allowed",
                own_path_rule,
                "/allowed?let=me",
                UNMATCHED_PROBE,
                SERVED_STATUS,
                decided("ALLOW", DEFAULT_ACTION_RULE),
            )
        },
        row(
            "a rule of the web ACL itself, on a single header, ends the evaluation",
            "aws-waf-logs-alb-own-header-blocked",
            own_header_rule,
            "/header-blocked",
            MATCHING_PROBE,
            BLOCK_STATUS,
            decided("BLOCK", HEADER_RULE),
        ),
        Row {
            default_action: || json!({ "Block": {} }),
            ..row(
                "a web ACL with no rules at all, whose default action blocks",
                "aws-waf-logs-alb-no-rules-blocked",
                || json!([]),
                "/no-rules",
                UNMATCHED_PROBE,
                BLOCK_STATUS,
                decided("BLOCK", DEFAULT_ACTION_RULE),
            )
        },
        Row {
            redacted_fields: Some(|| {
                json!([
                    { "SingleHeader": { "Name": PROBE_HEADER } },
                    { "QueryString": {} },
                ])
            }),
            uri: "/redacted",
            args: REDACTED,
            header: REDACTED,
            ..row(
                "the components the configuration redacts are kept out of the record",
                "aws-waf-logs-alb-redacted",
                own_header_rule,
                "/redacted?token=secret",
                MATCHING_PROBE,
                BLOCK_STATUS,
                decided("BLOCK", HEADER_RULE),
            )
        },
    ]
}

/// The identity a record names the protected resource by: the ACCOUNT that holds the load balancer
/// and the load balancer's own identity, BOTH read out of the load balancer's own ARN (its account
/// field and the resource segment after the resource type), so the expectation holds for a load
/// balancer held under any account rather than under the harness's own.
fn source_id(lb_arn: &str) -> String {
    let fields: Vec<&str> = lb_arn.splitn(6, ':').collect();
    let account = fields
        .get(4)
        .copied()
        .unwrap_or_else(|| panic!("the load balancer ARN {lb_arn} names no account"));
    let resource = fields
        .get(5)
        .copied()
        .unwrap_or_else(|| panic!("the load balancer ARN {lb_arn} names no resource"));
    let identity = resource
        .split_once('/')
        .map(|(_, rest)| rest)
        .unwrap_or_else(|| panic!("the load balancer ARN {lb_arn} carries no resource type"));
    format!("{account}-{identity}")
}

/// Put the web ACL `row` describes in front of `lb_arn`, point its logging at `destination`, and
/// answer its ARN. Every resource is written through the API that owns it.
async fn web_acl_of(
    router: &MultiServiceRouter,
    row: &Row,
    lb_arn: &str,
    destination: &str,
) -> String {
    let arn = create_web_acl(
        router,
        row.group,
        &WebAcl {
            default_action: (row.default_action)(),
            rules: (row.rules)(),
            custom_response_bodies: None,
        },
    )
    .await;
    // A second association REPLACES the first, so each row's request is decided by its own.
    waf_ok(
        router,
        "AssociateWebACL",
        json!({ "ResourceArn": lb_arn, "WebACLArn": arn }),
    )
    .await;
    match row.redacted_fields {
        None => log_to(router, &arn, destination).await,
        Some(redacted) => {
            waf_ok(
                router,
                "PutLoggingConfiguration",
                json!({
                    "LoggingConfiguration": {
                        "ResourceArn": arn,
                        "LogDestinationConfigs": [destination],
                        "RedactedFields": redacted(),
                    }
                }),
            )
            .await;
        }
    }
    arn
}

/// RULE: see the module docs — the record of a request no rule group decided names the rule of the
/// web ACL itself (or its `DefaultAction`) that ended the evaluation, as a `REGULAR` rule, with no
/// rule group named, the resource the request arrived at, and every redacted component withheld.
#[tokio::test]
async fn the_record_names_the_web_acls_own_decision_and_the_resource_it_protects() {
    let (router, engine) = emulator_with_waf_and_logs();
    let (lb_arn, dns_name) = create_load_balancer(&router, "waf-own-rule-alb").await;
    create_listener(&router, &lb_arn).await;
    // The move to `active` the clock owes the load balancer, placed rather than slept for.
    settle(&engine, &lb_arn, SystemTime::now() - Duration::from_secs(1));
    let expected_source = source_id(&lb_arn);

    for row in rows() {
        let case = row.case;
        assert!(
            row.group.starts_with(WAF_LOGS_PREFIX),
            "case {case:?}: a WAF logging destination's name must start with \
             {WAF_LOGS_PREFIX:?}, got {:?}",
            row.group
        );
        let destination = log_destination(&router, row.group).await;
        let web_acl = web_acl_of(&router, &row, &lb_arn, &destination).await;

        let answered = send(
            &router,
            "GET",
            &dns_name,
            row.target,
            &[(PROBE_HEADER, row.probe)],
        )
        .await;
        assert_eq!(
            answered.status, row.status,
            "case {case:?}: expected HTTP {} on the published address, got {} body {:?}",
            row.status, answered.status, answered.body
        );
        assert_eq!(
            answered.body.contains(SERVED_BODY),
            row.decided.action == "ALLOW",
            "case {case:?}: expected the listener's own answer only for a request the web ACL \
             let through, got {:?}",
            answered.body
        );

        let delivered = records_in(&router, case, row.group, 1).await;
        assert_eq!(
            delivered.len(),
            1,
            "case {case:?}: one decided request is one record, got {delivered:?}"
        );
        let record = &delivered[0];
        assert_eq!(
            record["webaclId"],
            json!(web_acl),
            "case {case:?}: expected the record to name the web ACL that decided, got {record}"
        );
        assert_eq!(
            record["action"],
            json!(row.decided.action),
            "case {case:?}: expected the action {:?}, got {record}",
            row.decided.action
        );
        assert_eq!(
            record["terminatingRuleId"],
            json!(row.decided.terminating),
            "case {case:?}: expected the terminating rule {:?}, got {record}",
            row.decided.terminating
        );
        assert_eq!(
            record["terminatingRuleType"],
            json!(REGULAR_TYPE),
            "case {case:?}: a decision of the web ACL's own is a {REGULAR_TYPE} rule, got {record}"
        );
        assert_eq!(
            record["ruleGroupList"],
            json!([]),
            "case {case:?}: a web ACL referencing no rule group names none, got {record}"
        );
        // WHERE the request arrived: the kind of resource the association names, and that
        // resource as the service holding it identifies it.
        assert_eq!(
            record["httpSourceName"],
            json!(ALB_SOURCE),
            "case {case:?}: expected the source {ALB_SOURCE:?}, got {record}"
        );
        assert_eq!(
            record["httpSourceId"],
            json!(expected_source),
            "case {case:?}: expected the source id {expected_source:?}, got {record}"
        );
        // ... and the request itself, as the configuration's redaction leaves it.
        assert_eq!(
            record["httpRequest"]["uri"],
            json!(row.uri),
            "case {case:?}: expected the uri {:?}, got {record}",
            row.uri
        );
        assert_eq!(
            record["httpRequest"]["args"],
            json!(row.args),
            "case {case:?}: expected the query string {:?}, got {record}",
            row.args
        );
        assert_eq!(
            header_shown(record, PROBE_HEADER).as_deref(),
            Some(row.header),
            "case {case:?}: expected the header {PROBE_HEADER} to show {:?}, got {record}",
            row.header
        );
    }
}

/// RULE: the record is what the LOGGING CONFIGURATION produces — the same web ACL in front of the
/// same published address decides a request and records nothing until one is put, and records it
/// from then on.
#[tokio::test]
async fn nothing_is_recorded_about_the_published_address_until_a_configuration_is_put() {
    let (router, engine) = emulator_with_waf_and_logs();
    let (lb_arn, dns_name) = create_load_balancer(&router, "waf-unlogged-alb").await;
    create_listener(&router, &lb_arn).await;
    settle(&engine, &lb_arn, SystemTime::now() - Duration::from_secs(1));

    let group = "aws-waf-logs-alb-enabled-later";
    let destination = log_destination(&router, group).await;
    let web_acl = create_web_acl(&router, group, &WebAcl::allowing(own_header_rule())).await;
    waf_ok(
        &router,
        "AssociateWebACL",
        json!({ "ResourceArn": lb_arn, "WebACLArn": web_acl }),
    )
    .await;

    // The web ACL decides the request — the client is refused at the edge — and the destination
    // it was never pointed at takes nothing. The count asserted after the configuration is put
    // is what makes that hold either way: a record about THIS request arriving late would make
    // that count two rather than one.
    let case = "no logging configuration";
    let refused = send(
        &router,
        "GET",
        &dns_name,
        "/before",
        &[(PROBE_HEADER, MATCHING_PROBE)],
    )
    .await;
    assert_eq!(
        refused.status, BLOCK_STATUS,
        "case {case:?}: expected HTTP {BLOCK_STATUS} from the web ACL, got {} body {:?}",
        refused.status, refused.body
    );
    let records = records_in(&router, case, group, 0).await;
    assert!(
        records.is_empty(),
        "case {case:?}: a web ACL carrying no logging configuration records nothing, got \
         {records:?}"
    );

    log_to(&router, &web_acl, &destination).await;

    let case = "the configuration put";
    let served = send(
        &router,
        "GET",
        &dns_name,
        "/after",
        &[(PROBE_HEADER, UNMATCHED_PROBE)],
    )
    .await;
    assert_eq!(
        served.status, SERVED_STATUS,
        "case {case:?}: expected the listener's own answer, got {} body {:?}",
        served.status, served.body
    );
    let delivered = records_in(&router, case, group, 1).await;
    assert_eq!(
        delivered.len(),
        1,
        "case {case:?}: only the request made after the configuration was put is recorded, got \
         {delivered:?}"
    );
    assert_eq!(
        delivered[0]["httpRequest"]["uri"],
        json!("/after"),
        "case {case:?}: expected the record of the request made after the put, got {}",
        delivered[0]
    );
    assert_eq!(
        delivered[0]["action"],
        json!("ALLOW"),
        "case {case:?}: expected the record of the allowed request, got {}",
        delivered[0]
    );
    // Looked at once more, after the record of the second request has been read: the request made
    // BEFORE the configuration was put left no record of its own, so the destination still holds
    // exactly the one.
    let again = records_in(&router, case, group, 1).await;
    assert_eq!(
        again.len(),
        1,
        "case {case:?}: the request made before the configuration was put leaves no record of its \
         own, got {again:?}"
    );
}
