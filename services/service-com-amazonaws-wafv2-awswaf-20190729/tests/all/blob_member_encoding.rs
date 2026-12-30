// SPDX-License-Identifier: CC0-1.0

//! The base64 text a BLOB member travels as, end to end over the wire.
//!
//! `ByteMatchStatement$SearchString` is the one member this service models as a blob
//! (`smithy_query(query="shape",shape="ByteMatchStatement,SearchString")`), and a JSON body
//! carries a blob as base64 text. The rule asserted here is: WAF reads that text as the
//! bytes its base64 digits carry — padding optional, characters outside the alphabet
//! skipped — so a rule carrying such a value is SIZED and SAVED like the same rule spelled
//! in canonical padded base64, rather than refused for its encoding, and the bytes the
//! digits carry are the bytes the saved rule holds.
//!
//! Every call goes through the same front door a real client uses (the `Waf` harness in
//! [`crate::web_acl_lifecycle`]), so what these tests observe is what an SDK observes.

use serde_json::{json, Value};

use crate::web_acl_lifecycle::{base64_of, visibility, Waf};

/// The text the rules below search for. Its base64 is the canonical spelling every row is
/// compared against.
const SEARCHED_FOR: &str = "blocked";

/// One spelling of the same bytes, as a request can carry them.
struct Spelling {
    case: &'static str,
    /// The text the request carries at the blob member.
    carried: String,
}

/// The spellings a caller can send for [`SEARCHED_FOR`], each carrying the same digits.
///
/// The rows differ along what the rule generalises over: the padding (present, left off),
/// the characters outside the alphabet (a trailing line break, an inner space, both), and
/// the alphabet itself (URL-safe digits, which the standard alphabet does not spell and
/// which are therefore skipped like any other character outside it).
fn spellings() -> Vec<Spelling> {
    let canonical = base64_of(SEARCHED_FOR);
    let unpadded = canonical.trim_end_matches('=').to_string();
    vec![
        Spelling {
            case: "canonical padded base64",
            carried: canonical.clone(),
        },
        Spelling {
            case: "the same digits with the padding left off",
            carried: unpadded.clone(),
        },
        Spelling {
            case: "a trailing line break",
            carried: format!("{canonical}\n"),
        },
        Spelling {
            case: "a line break inside the digits",
            carried: format!("{}\n{}", &unpadded[..4], &unpadded[4..]),
        },
        Spelling {
            case: "a space inside the digits",
            carried: format!("{} {}", &unpadded[..4], &unpadded[4..]),
        },
        Spelling {
            case: "URL-safe digits after the run, which the standard alphabet skips",
            carried: format!("{unpadded}-_"),
        },
    ]
}

/// A rule whose statement searches for `carried` in the URI path, blocking with a custom
/// response — the shape of rule a caller sizes before it saves it.
fn searching_rule(name: &str, carried: &str) -> Value {
    json!({
        "Name": name,
        "Priority": 0,
        "Statement": {
            "ByteMatchStatement": {
                "SearchString": carried,
                "FieldToMatch": { "UriPath": {} },
                "TextTransformations": [{ "Priority": 0, "Type": "NONE" }],
                "PositionalConstraint": "EXACTLY",
            }
        },
        "Action": {
            "Block": {
                "CustomResponse": {
                    "ResponseCode": 403,
                    "ResponseHeaders": [{ "Name": "x-reason", "Value": "blocked" }],
                }
            }
        },
        "VisibilityConfig": visibility(name),
    })
}

/// RULE: `CheckCapacity` sizes a rule whose blob member is spelled any of the ways WAF
/// reads, and reports the SAME capacity for every one of them — the capacity is a property
/// of the rule, not of how its blob was spelled.
#[tokio::test]
async fn check_capacity_sizes_a_rule_however_its_blob_is_spelled() {
    let waf = Waf::new();
    let mut canonical_capacity: Option<i64> = None;
    for spelling in spellings() {
        let case = spelling.case;
        let (status, body) = waf
            .call(
                "CheckCapacity",
                json!({
                    "Scope": "REGIONAL",
                    "Rules": [searching_rule("sized", &spelling.carried)],
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the rule to be sized, got status {status} and body \
             {body}"
        );
        let capacity = body["Capacity"].as_i64().unwrap_or_else(|| {
            panic!("case {case:?}: expected a Capacity, got {body}")
        });
        assert!(
            capacity > 0,
            "case {case:?}: expected the rule's own cost, got {capacity}"
        );
        match canonical_capacity {
            None => canonical_capacity = Some(capacity),
            Some(expected) => assert_eq!(
                capacity, expected,
                "case {case:?}: expected the capacity of the same rule ({expected}), got \
                 {capacity}"
            ),
        }
    }
}

/// RULE: a save takes the same spellings, and the rule it stores carries the BYTES the
/// digits spell — read back through `GetWebACL` as the canonical padded base64 of exactly
/// those bytes, whichever spelling the request used.
#[tokio::test]
async fn a_saved_rule_holds_the_bytes_its_blob_digits_spell() {
    let waf = Waf::new();
    let canonical = base64_of(SEARCHED_FOR);
    for (row, spelling) in spellings().into_iter().enumerate() {
        let case = spelling.case;
        let name = format!("blob-spelling-{row}");
        let created = waf
            .ok(
                "CreateWebACL",
                json!({
                    "Name": &name,
                    "Scope": "REGIONAL",
                    "DefaultAction": { "Allow": {} },
                    "VisibilityConfig": visibility(&name),
                    "Rules": [searching_rule("searching", &spelling.carried)],
                }),
            )
            .await;
        let id = created["Summary"]["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected Summary.Id, got {created}"))
            .to_string();
        let read = waf
            .ok(
                "GetWebACL",
                json!({ "Name": &name, "Scope": "REGIONAL", "Id": &id }),
            )
            .await;
        let stored = read["WebACL"]["Rules"][0]["Statement"]["ByteMatchStatement"]
            ["SearchString"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected the stored SearchString, got {read}"))
            .to_string();
        assert_eq!(
            stored, canonical,
            "case {case:?}: expected the stored rule to hold the bytes the digits spell \
             ({canonical}), got {stored}"
        );
    }
}
