// SPDX-License-Identifier: CC0-1.0

//! What a web ACL's `DataProtectionConfig` leaves of a request in the data WAF keeps about
//! it, end to end over the wire.
//!
//! The rule asserted here: a web ACL's data protection applies to the web request data WAF
//! STORES and SHOWS — "the data protection that you configure for the web ACL alters the
//! data that's available for any other data collection activity"
//! (`smithy_query(query="shape",shape="DataProtectionConfig")`) — so a component a
//! protection names reads back from `GetSampledRequests` as what the protection's action
//! produces: the fixed token `REDACTED` for `SUBSTITUTION` ("Substitution example:
//! `REDACTED`", `DataProtection$Action`) and, for `HASH`, "a one-way hash" of the value —
//! the SHA-256 digest of it, shown as the 44 characters the standard base64 alphabet
//! renders those 32 bytes in. Everything the protection does not name reads back exactly as
//! the client sent it, and the request is still INSPECTED as it arrived: protecting a
//! component hides it from what WAF keeps, it does not stop a rule from matching on it.
//!
//! The table spans the component kinds a `FieldToProtect` can name and that a stored
//! sample shows — a named header, a named cookie, a named query argument and the whole
//! query string — crossed with both actions. The `BODY` component is protected by the same
//! pass over the same projection; a sample reports no body, so that row is asserted in the
//! unit table beside the pass itself.
//!
//! Every call goes through the router's front door with the harness in
//! [`crate::web_acl_lifecycle`], so what these tests observe is what an SDK observes.

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::service::edge::{self, InspectedRequest};

use crate::web_acl_lifecycle::{base64_of, visibility, Waf, TEST_REGION};

/// The namespace these web ACLs live in.
const SCOPE: &str = "REGIONAL";

/// The value the client sends in every component a row protects, so the assertion is
/// about what the store SHOWS rather than about which component held what.
const SENT_SECRET: &str = "sent-secret-value";

/// The token a `SUBSTITUTION` protection shows in place of it.
const SUBSTITUTION: &str = "REDACTED";

/// What one row protects and how.
struct Case {
    case: &'static str,
    /// `FieldToProtect$FieldType`.
    field_type: &'static str,
    /// `FieldToProtect$FieldKeys`, omitted entirely for the field types that take none.
    field_keys: &'static [&'static str],
    /// `DataProtection$Action`.
    action: &'static str,
    /// Whether the protected value shows in the sample's headers (otherwise in its URI,
    /// which carries the query string).
    in_headers: bool,
}

/// One row per protected component kind, crossed with both actions.
const CASES: &[Case] = &[
    Case {
        case: "a named header, substituted",
        field_type: "SINGLE_HEADER",
        field_keys: &["x-secret"],
        action: "SUBSTITUTION",
        in_headers: true,
    },
    Case {
        case: "a named header, hashed",
        field_type: "SINGLE_HEADER",
        field_keys: &["x-secret"],
        action: "HASH",
        in_headers: true,
    },
    Case {
        case: "a named cookie, substituted",
        field_type: "SINGLE_COOKIE",
        field_keys: &["session"],
        action: "SUBSTITUTION",
        in_headers: true,
    },
    Case {
        case: "a named cookie, hashed",
        field_type: "SINGLE_COOKIE",
        field_keys: &["session"],
        action: "HASH",
        in_headers: true,
    },
    Case {
        case: "a named query argument, substituted",
        field_type: "SINGLE_QUERY_ARGUMENT",
        field_keys: &["token"],
        action: "SUBSTITUTION",
        in_headers: false,
    },
    Case {
        case: "a named query argument, hashed",
        field_type: "SINGLE_QUERY_ARGUMENT",
        field_keys: &["token"],
        action: "HASH",
        in_headers: false,
    },
    Case {
        case: "the whole query string, substituted",
        field_type: "QUERY_STRING",
        field_keys: &[],
        action: "SUBSTITUTION",
        in_headers: false,
    },
    Case {
        case: "the whole query string, hashed",
        field_type: "QUERY_STRING",
        field_keys: &[],
        action: "HASH",
        in_headers: false,
    },
];

/// A stub protected resource: an API Gateway REST API stage, the one ARN form
/// `AssociateWebACLRequest$ResourceArn` documents for one. Each web ACL binds its own, so
/// no two of them decide one request.
fn stage_arn(row: &str) -> String {
    format!("arn:aws:apigateway:{TEST_REGION}::/restapis/{row}/stages/prod")
}

/// Create the web ACL of one row, associate it with its own stage, and answer
/// `(web ACL ARN, stage ARN)`.
async fn in_front(waf: &Waf, name: &str, data_protection: Value) -> (String, String) {
    let created = waf
        .ok(
            "CreateWebACL",
            json!({
                "Name": name,
                "Scope": SCOPE,
                "DefaultAction": { "Allow": {} },
                "VisibilityConfig": visibility(name),
                "Rules": [],
                "DataProtectionConfig": data_protection,
            }),
        )
        .await;
    let web_acl_arn = created["Summary"]["ARN"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateWebACL {name} must answer Summary.ARN"))
        .to_string();
    let stage = stage_arn(name);
    waf.ok(
        "AssociateWebACL",
        json!({ "WebACLArn": &web_acl_arn, "ResourceArn": &stage }),
    )
    .await;
    (web_acl_arn, stage)
}

/// Seconds since the Unix epoch, now.
fn now_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64)
}

/// The samples `GetSampledRequests` holds for the `metric` dimension of `web_acl_arn`.
async fn samples(waf: &Waf, web_acl_arn: &str, metric: &str) -> Vec<Value> {
    let now = now_seconds();
    let answered = waf
        .ok(
            "GetSampledRequests",
            json!({
                "WebAclArn": web_acl_arn,
                "RuleMetricName": metric,
                "Scope": SCOPE,
                "MaxItems": 500,
                "TimeWindow": { "StartTime": now - 300, "EndTime": now + 300 },
            }),
        )
        .await;
    answered["SampledRequests"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The value the sample shows for the header `name`.
fn header_of(sample: &Value, name: &str) -> String {
    sample["Request"]["Headers"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .find(|header| {
            header["Name"]
                .as_str()
                .is_some_and(|header| header.eq_ignore_ascii_case(name))
        })
        .and_then(|header| header["Value"].as_str().map(str::to_string))
        .unwrap_or_default()
}

/// Whether `shown` is a one-way hash of something rather than a value a client wrote: the
/// 44 characters the standard base64 alphabet renders a 32-byte digest in, which is what
/// a client that stores, compares or decodes the shown token reads.
fn is_one_way_hash(shown: &str) -> bool {
    shown.len() == 44
        && ::base64::Engine::decode(&::base64::engine::general_purpose::STANDARD, shown)
            .is_ok_and(|digest| digest.len() == 32)
}

/// A protected component reads back from a stored sample as what the protection's action
/// produces, and every component the protection does not name reads back as sent.
#[tokio::test]
async fn a_protected_component_is_never_shown_as_the_client_sent_it() {
    let (waf, engine) = Waf::sharing_engine();
    for (row, case) in CASES.iter().enumerate() {
        let name = format!("protected-{row}");
        let mut field = json!({ "FieldType": case.field_type });
        if !case.field_keys.is_empty() {
            field["FieldKeys"] = json!(case.field_keys);
        }
        let (web_acl_arn, stage) = in_front(
            &waf,
            &name,
            json!({ "DataProtections": [{ "Field": field, "Action": case.action }] }),
        )
        .await;

        // One request carrying the same secret in a header, in a cookie and in a query
        // argument, so each row protects one of them and leaves the others alone.
        let request = InspectedRequest::of_parts(
            "GET",
            "/prod/orders",
            &format!("token={SENT_SECRET}&page=2"),
            vec![
                ("X-Secret".to_string(), SENT_SECRET.to_string()),
                (
                    "Cookie".to_string(),
                    format!("session={SENT_SECRET}; page=2"),
                ),
            ],
            Vec::new(),
            edge::IN_PROCESS_CLIENT_IP,
        );
        let decision = edge::decide(&*engine, &stage, &request)
            .unwrap_or_else(|| panic!("case {:?}: the associated web ACL must decide", case.case));
        assert!(
            decision.action.is_allow(),
            "case {:?}: the web ACL allows by default, got {:?}",
            case.case,
            decision.action
        );

        let held = samples(&waf, &web_acl_arn, &name).await;
        let sample = held
            .first()
            .unwrap_or_else(|| panic!("case {:?}: the request must be sampled, got {held:?}", case.case));
        let shown = if case.in_headers {
            match case.field_type {
                "SINGLE_HEADER" => header_of(sample, "x-secret"),
                // A protected cookie is shown inside the `Cookie` header the client sent.
                _ => header_of(sample, "cookie"),
            }
        } else {
            sample["Request"]["URI"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        };
        assert!(
            !shown.contains(SENT_SECRET),
            "case {:?}: expected the protected component to hide {SENT_SECRET:?}, got \
             {shown:?}",
            case.case
        );
        match case.action {
            "SUBSTITUTION" => assert!(
                shown.contains(SUBSTITUTION),
                "case {:?}: expected the substitution token {SUBSTITUTION:?}, got {shown:?}",
                case.case
            ),
            _ => {
                // The protected component shows a digest of the value WHEREVER it sat:
                // on its own for a whole-component protection, and in place of the one
                // value for a protection that names a key inside a component. The token
                // itself carries the `=` base64 pads a digest with, so each piece is
                // tested both whole and as the value of a `key=value` pair.
                let hashed = shown
                    .split(['?', '&', ';', ' '])
                    .flat_map(|piece| {
                        [
                            piece,
                            piece.split_once('=').map_or(piece, |(_key, value)| value),
                        ]
                    })
                    .any(is_one_way_hash);
                assert!(
                    hashed,
                    "case {:?}: expected a one-way hash of the value, got {shown:?}",
                    case.case
                );
            }
        }

        // The components this row does NOT protect are the ones the client sent: a
        // protection reaches the component it names and nothing around it.
        if case.field_type != "SINGLE_HEADER" {
            assert_eq!(
                header_of(sample, "x-secret"),
                SENT_SECRET,
                "case {:?}: expected the unprotected header to read back as sent",
                case.case
            );
        }
        if case.field_type != "SINGLE_COOKIE" {
            assert!(
                header_of(sample, "cookie").contains(SENT_SECRET),
                "case {:?}: expected the unprotected cookie to read back as sent, got {:?}",
                case.case,
                header_of(sample, "cookie")
            );
        }
        if case.field_type == "SINGLE_QUERY_ARGUMENT" {
            // The argument beside the protected one is untouched, punctuation included.
            let uri = sample["Request"]["URI"].as_str().unwrap_or_default();
            assert!(
                uri.starts_with("/prod/orders?token=") && uri.ends_with("&page=2"),
                "case {:?}: expected the other query argument to read back as sent, got \
                 {uri:?}",
                case.case
            );
        }
    }
}

/// Data protection hides a component from what WAF KEEPS; it does not stop WAF from
/// inspecting it. A rule matching on the protected header still blocks the request whose
/// sample shows the protection's value instead of what the client sent.
#[tokio::test]
async fn a_protected_component_is_still_inspected() {
    let (waf, engine) = Waf::sharing_engine();
    let name = "protected-and-inspected";
    let created = waf
        .ok(
            "CreateWebACL",
            json!({
                "Name": name,
                "Scope": SCOPE,
                "DefaultAction": { "Allow": {} },
                "VisibilityConfig": visibility(name),
                "DataProtectionConfig": {
                    "DataProtections": [{
                        "Field": { "FieldType": "SINGLE_HEADER", "FieldKeys": ["x-secret"] },
                        "Action": "SUBSTITUTION",
                    }],
                },
                "Rules": [{
                    "Name": "block-the-secret",
                    "Priority": 0,
                    "Statement": {
                        "ByteMatchStatement": {
                            "FieldToMatch": { "SingleHeader": { "Name": "x-secret" } },
                            "SearchString": base64_of(SENT_SECRET),
                            "PositionalConstraint": "EXACTLY",
                            "TextTransformations": [{ "Priority": 0, "Type": "NONE" }],
                        },
                    },
                    "Action": { "Block": {} },
                    "VisibilityConfig": visibility("block-the-secret"),
                }],
            }),
        )
        .await;
    let web_acl_arn = created["Summary"]["ARN"]
        .as_str()
        .expect("CreateWebACL must answer Summary.ARN")
        .to_string();
    let stage = stage_arn(name);
    waf.ok(
        "AssociateWebACL",
        json!({ "WebACLArn": &web_acl_arn, "ResourceArn": &stage }),
    )
    .await;

    let request = InspectedRequest::of_parts(
        "GET",
        "/prod/orders",
        "",
        vec![("X-Secret".to_string(), SENT_SECRET.to_string())],
        Vec::new(),
        edge::IN_PROCESS_CLIENT_IP,
    );
    let decision = edge::decide(&*engine, &stage, &request)
        .expect("the associated web ACL must decide the request");
    assert!(
        !decision.action.is_allow(),
        "case a rule inspecting a protected header: expected the request to be blocked, \
         got {:?}",
        decision.action
    );

    let held = samples(&waf, &web_acl_arn, "block-the-secret").await;
    let sample = held
        .first()
        .unwrap_or_else(|| panic!("case the blocked request: it must be sampled, got {held:?}"));
    assert_eq!(
        header_of(sample, "x-secret"),
        SUBSTITUTION,
        "case the blocked request: expected the sample to show {SUBSTITUTION:?}, got {sample}"
    );
}
