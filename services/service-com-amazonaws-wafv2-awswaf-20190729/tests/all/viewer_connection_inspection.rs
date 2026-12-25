// SPDX-License-Identifier: CC0-1.0

//! What a web ACL at the CLOUDFRONT edge makes of the CONNECTION a viewer request arrived
//! on, and what a `Monetize` rule answers the request it matched.
//!
//! Two rules, each asserted over a table that spans its class rather than one recorded
//! request:
//!
//! * a statement over `FieldToMatch$JA3Fingerprint` compares the fingerprint the serving
//!   plane STATED for the connection — "a 32-character hexadecimal string" — so a rule
//!   written for one client stack matches that stack and no other, and the field's
//!   `FallbackBehavior` decides only where no fingerprint was stated at all (a request that
//!   reached the plane over a connection whose handshake it did not read);
//! * a rule whose action is `Monetize` terminates the request at the edge with "an HTTP 402
//!   Payment Required response containing pricing information that the requesting client
//!   uses to complete payment" (`MonetizeAction`), while a request the rule does not match
//!   is let through to the origin.
//!
//! The web ACLs are built over the wire through WAFv2's own control plane and the requests
//! are driven through the data plane's own entry point for a resource that names its web ACL
//! in its own configuration
//! ([`service_com_amazonaws_wafv2_awswaf_20190729::service::edge::decide_against_connection`]),
//! which is how a CloudFront distribution asks: "for Amazon CloudFront, don't use this call.
//! Instead, use your CloudFront distribution configuration" (`AssociateWebACL`).

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::service::edge::{
    self, EdgeAction, InspectedRequest, ViewerContext, IN_PROCESS_CLIENT_IP,
    PAYMENT_REQUIRED_HEADER, PAYMENT_REQUIRED_STATUS,
};

use crate::web_acl_lifecycle::{base64_of, visibility, Waf};

/// The one namespace monetization and the TLS-fingerprint fields are served in: both are
/// CloudFront-delivery features ("this action is available only for web ACLs associated with
/// Amazon CloudFront distributions", `MonetizeAction`).
const SCOPE: &str = "CLOUDFRONT";

/// A JA3 fingerprint no TLS client produces: the width `FieldToMatch$JA3Fingerprint`
/// documents ("a 32-character hexadecimal string") with every digit zero.
const NEVER_PRODUCED_JA3: &str = "00000000000000000000000000000000";

/// One viewer request the edge inspects, carrying `headers`.
fn viewer_request(headers: &[(&str, &str)]) -> InspectedRequest {
    InspectedRequest::of_parts(
        "GET",
        "/object.txt",
        "",
        headers
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect(),
        Vec::new(),
        IN_PROCESS_CLIENT_IP,
    )
}

/// The connection such a request arrived on: the id the serving plane gave the request, the
/// scheme the viewer dialled, the distribution that took it and the TLS fingerprint that
/// plane read off the handshake, where it read one.
fn connection(ja3: Option<&str>) -> ViewerContext {
    ViewerContext {
        request_id: Some("EXAMPLEEDGEREQUESTID".to_string()),
        source_id: Some("E1EXAMPLEDIST".to_string()),
        scheme: Some("https".to_string()),
        ja3_fingerprint: ja3.map(str::to_string),
        ja4_fingerprint: ja3.map(|_| "t13d1516h2_8daaf6152771_b186095e22b6".to_string()),
    }
}

/// Create the CLOUDFRONT-scope web ACL `name` with `rules` and whatever `extra` members the
/// row carries, and answer its ARN — the value a distribution's `WebACLId` names it by.
async fn web_acl_in_front(waf: &Waf, name: &str, rules: Value, extra: Value) -> String {
    let mut body = json!({
        "Name": name,
        "Scope": SCOPE,
        "DefaultAction": { "Allow": {} },
        "VisibilityConfig": visibility(name),
        "Rules": rules,
    });
    for (member, value) in extra.as_object().cloned().unwrap_or_default() {
        body[member] = value;
    }
    let created = waf.ok("CreateWebACL", body).await;
    created["Summary"]["ARN"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateWebACL {name} must answer Summary.ARN"))
        .to_string()
}

/// RULE: a statement over the viewer's JA3 fingerprint compares the fingerprint the serving
/// plane stated for the connection, and the field's `FallbackBehavior` decides only where
/// the plane stated none — so an exact-match rule written for one fingerprint matches
/// exactly the clients that present it, whatever the fallback says.
///
/// The rows differ along the two things that decide the statement: the fingerprint the
/// connection stated (none, the one the rule hunts for, and another the rule does not), and
/// the `FallbackBehavior` the field carries.
#[tokio::test]
async fn a_ja3_statement_compares_the_fingerprint_the_connection_stated() {
    /// One row: the case, the fallback the field carries, the fingerprint the connection
    /// states, and the action the web ACL must settle on.
    struct Case {
        case: &'static str,
        fallback: &'static str,
        stated: Option<&'static str>,
        action: EdgeAction,
    }

    let rows = [
        Case {
            case: "a real fingerprint the rule does not hunt for, with MATCH",
            fallback: "MATCH",
            stated: Some("cd08e31494f9531f560d64c695473da9"),
            action: EdgeAction::Allow,
        },
        Case {
            case: "the very fingerprint the rule hunts for",
            fallback: "MATCH",
            stated: Some(NEVER_PRODUCED_JA3),
            action: EdgeAction::Block,
        },
        Case {
            case: "a connection that stated none, with MATCH",
            fallback: "MATCH",
            stated: None,
            action: EdgeAction::Block,
        },
        Case {
            case: "a connection that stated none, with NO_MATCH",
            fallback: "NO_MATCH",
            stated: None,
            action: EdgeAction::Allow,
        },
        Case {
            case: "a real fingerprint the rule does not hunt for, with NO_MATCH",
            fallback: "NO_MATCH",
            stated: Some("e7d705a3286e19ea42f587b344ee6865"),
            action: EdgeAction::Allow,
        },
    ];
    let (waf, engine) = Waf::sharing_engine();
    for (row, case) in rows.iter().enumerate() {
        let name = format!("ja3-exact-{row}");
        let web_acl_arn = web_acl_in_front(
            &waf,
            &name,
            json!([{
                "Name": "ja3-exact",
                "Priority": 0,
                "Statement": {
                    "ByteMatchStatement": {
                        "SearchString": base64_of(NEVER_PRODUCED_JA3),
                        "FieldToMatch": {
                            "JA3Fingerprint": { "FallbackBehavior": case.fallback },
                        },
                        "TextTransformations": [{ "Priority": 0, "Type": "NONE" }],
                        "PositionalConstraint": "EXACTLY",
                    }
                },
                "Action": { "Block": {} },
                "VisibilityConfig": visibility("ja3-exact"),
            }]),
            json!({}),
        )
        .await;
        let decided = edge::decide_against_connection(
            &*engine,
            &web_acl_arn,
            &viewer_request(&[("host", "d111111abcdef8.test")]),
            &connection(case.stated),
        )
        .unwrap_or_else(|| panic!("case {:?}: the web ACL must decide the request", case.case));
        assert_eq!(
            decided.action, case.action,
            "case {:?}: expected {:?}, got {:?}",
            case.case, case.action, decided.action
        );
    }
}

/// RULE: a rule whose action is `Monetize` terminates the request it matched at the edge
/// with the payment-required status and the price the web ACL's `MonetizationConfig`
/// configures, carrying none of the origin's bytes, while a viewer the rule does not match
/// is let through to the origin by the web ACL's own `DefaultAction`.
///
/// The rows differ along what decides whether the rule matches — the header the viewer sent
/// — and along the multiplier the rule applies to the configured base price.
#[tokio::test]
async fn a_monetize_rule_charges_the_requests_it_matches_and_lets_the_others_through() {
    /// One row: the case, the multiplier the rule carries, the header the viewer sent, and
    /// the amount the offer must name (in the asset's base units) for a charged request.
    struct Case {
        case: &'static str,
        multiplier: &'static str,
        agent: Option<&'static str>,
        charged: Option<&'static str>,
    }

    let rows = [
        Case {
            case: "the agent the rule matches",
            multiplier: "1",
            agent: Some("bot"),
            charged: Some("10000"),
        },
        Case {
            case: "the same agent at a tenfold price",
            multiplier: "10",
            agent: Some("bot"),
            charged: Some("100000"),
        },
        Case {
            case: "an agent the rule does not match",
            multiplier: "1",
            agent: Some("browser"),
            charged: None,
        },
        Case {
            case: "a viewer stating no agent at all",
            multiplier: "1",
            agent: None,
            charged: None,
        },
    ];
    let (waf, engine) = Waf::sharing_engine();
    for (row, case) in rows.iter().enumerate() {
        let name = format!("monetize-{row}");
        let web_acl_arn = web_acl_in_front(
            &waf,
            &name,
            json!([{
                "Name": "charge-the-bot",
                "Priority": 0,
                "Statement": {
                    "ByteMatchStatement": {
                        "SearchString": base64_of("bot"),
                        "FieldToMatch": { "SingleHeader": { "Name": "x-agent" } },
                        "TextTransformations": [{ "Priority": 0, "Type": "NONE" }],
                        "PositionalConstraint": "EXACTLY",
                    }
                },
                "Action": { "Monetize": { "PriceMultiplier": case.multiplier } },
                "VisibilityConfig": visibility("charge-the-bot"),
            }]),
            json!({
                "MonetizationConfig": {
                    "CryptoConfig": {
                        "PaymentNetworks": [{
                            "Chain": "BASE_SEPOLIA",
                            "WalletAddress": "0x0000000000000000000000000000000000000402",
                            "Prices": [{ "Amount": "0.01", "Currency": "USDC" }],
                        }],
                    },
                    "CurrencyMode": "TEST",
                },
            }),
        )
        .await;
        let mut headers: Vec<(&str, &str)> = vec![("host", "d111111abcdef8.test")];
        if let Some(agent) = case.agent {
            headers.push(("x-agent", agent));
        }
        let decided = edge::decide_against_connection(
            &*engine,
            &web_acl_arn,
            &viewer_request(&headers),
            &connection(Some("cd08e31494f9531f560d64c695473da9")),
        )
        .unwrap_or_else(|| panic!("case {:?}: the web ACL must decide the request", case.case));
        let Some(expected) = case.charged else {
            assert_eq!(
                decided.action,
                EdgeAction::Allow,
                "case {:?}: expected the request let through, got {:?}",
                case.case,
                decided.action
            );
            assert!(
                decided.custom_response.is_none(),
                "case {:?}: expected no answer of WAF's own, got {:?}",
                case.case,
                decided.custom_response
            );
            continue;
        };
        assert_eq!(
            decided.action,
            EdgeAction::Monetize,
            "case {:?}: expected the request charged, got {:?}",
            case.case,
            decided.action
        );
        let served = decided
            .custom_response
            .unwrap_or_else(|| panic!("case {:?}: expected WAF's own answer", case.case));
        assert_eq!(
            served.status, PAYMENT_REQUIRED_STATUS,
            "case {:?}: expected status {PAYMENT_REQUIRED_STATUS}, got {}",
            case.case, served.status
        );
        let requirements = served
            .headers
            .iter()
            .find(|(header, _)| header == PAYMENT_REQUIRED_HEADER)
            .map(|(_, value)| value.clone())
            .unwrap_or_else(|| {
                panic!("case {:?}: expected the payment requirements", case.case)
            });
        let decoded = ::base64::Engine::decode(
            &::base64::engine::general_purpose::STANDARD,
            &requirements,
        )
        .unwrap_or_else(|_| panic!("case {:?}: the requirements must be base64", case.case));
        let document: Value = serde_json::from_slice(&decoded)
            .unwrap_or_else(|_| panic!("case {:?}: the requirements must be JSON", case.case));
        let offer = &document["accepts"][0];
        assert_eq!(
            (
                offer["amount"].as_str(),
                offer["payTo"].as_str(),
                offer["scheme"].as_str(),
            ),
            (
                Some(expected),
                Some("0x0000000000000000000000000000000000000402"),
                Some("exact"),
            ),
            "case {:?}: expected {expected} payable to the configured wallet, got {document}",
            case.case
        );
        // The resource the offer is FOR: the URL the viewer asked for, composed from the
        // scheme it dialled and the host it addressed.
        assert_eq!(
            document["resource"]["url"].as_str(),
            Some("https://d111111abcdef8.test/object.txt"),
            "case {:?}: expected the requested URL as the resource, got {document}",
            case.case
        );
    }
}
