// SPDX-License-Identifier: CC0-1.0

//! Where a constraint broken by ONE ELEMENT of a list is reported, and what that clause says.
//!
//! RULE: a constraint the ELEMENT shape of a list declares is reported at THE LIST — the
//! containing collection's own member path, with no element position and no collection step —
//! with the value half quoting the whole collection the request carried, rendered as the
//! bracketed elements AWS renders one with, and the requirement half naming EVERY constraint
//! the element shape declares, nested inside `Member must satisfy constraint: [ … ]`. So a
//! caller reading the path is pointed at the field it sent, and one offending element and two
//! are one validation error about one member.
//!
//! The rows span what the rule generalises over: a list at a TOP-LEVEL member and one nested
//! inside a structure element of another list; the element at the first position and at a
//! later one; a collection holding one element and several; both ends of the element shape's
//! `@length` (a value past the maximum and an empty one); and the two element shapes this
//! service declares bounds for, whose bounds differ. The values that SATISFY those bounds are
//! rows too: they pass this check and reach the semantic one behind it, which is a different
//! refusal with a different code.
//!
//! Every case goes over the wire this service speaks (awsJson1_1, `POST /` with
//! `X-Amz-Target: Route53Resolver.<OperationName>`) through the router the emulator mounts, so
//! what is asserted is the HTTP behaviour.

use serde_json::{json, Value};

use super::harness::{call, emulator, error_type, ok, string_member};

/// The `Message` a refusal of this service carries, whichever casing the envelope spells the
/// member in.
fn message(body: &Value) -> String {
    string_member(body, "Message") + &string_member(body, "message")
}

/// The longest a domain of a firewall domain list may be, and the shortest
/// (`smithy_query(query="shape",shape="FirewallDomains")`: the list's member targets
/// `FirewallDomainName`, `@length` 1..255).
const DOMAIN_MAX: usize = 255;

/// The longest a filter value may be, and the shortest
/// (`smithy_query(query="shape",shape="FilterValues")`: the list's member targets
/// `FilterValue`, `@length` 1..600).
const FILTER_VALUE_MAX: usize = 600;

/// The longest ONE label of a domain name may be (RFC 1035 §2.3.4), which the names below are
/// built out of so that nothing but the whole name's length is at fault.
const MAX_LABEL: usize = 63;

/// A domain name of exactly `length` characters, built from labels no longer than a label may
/// be and ending in one of at least two characters, so the only thing that can be at fault is
/// the length of the whole name.
fn domain_of(length: usize) -> String {
    let labels = length.div_ceil(MAX_LABEL).max(1);
    let characters = length - (labels - 1);
    let mut name = String::new();
    for index in 0..labels {
        if index > 0 {
            name.push('.');
        }
        let size = characters / labels + usize::from(index < characters % labels);
        name.push_str(&"d".repeat(size));
    }
    name
}

/// The requirement a clause nests for a list whose element shape declares `@length`
/// `min`..`max`: every requirement that shape declares, the maximum first, as AWS's
/// element-constraint clauses state them.
fn length_set(max: usize, min: usize) -> String {
    format!(
        "Member must satisfy constraint: [Member must have length less than or equal to {max}, \
         Member must have length greater than or equal to {min}]"
    )
}

/// The whole message one refusal carries for one collection: the envelope AWS counts a single
/// violation in, around the clause stated at `collection` quoting `quoted`.
fn one_violation(collection: &str, quoted: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{quoted}' at '{collection}' failed to satisfy \
         constraint: {requirement}"
    )
}

/// RULE: a constraint broken by a scalar element of a list is refused HTTP 400
/// `ValidationException` with one clause, stated at the list, quoting the collection and
/// nesting the element shape's whole constraint set.
#[tokio::test]
async fn an_element_constraint_is_reported_at_its_own_list() {
    let router = emulator();
    // A real domain list, so a request whose domains pass the element bound is answered on its
    // own grounds rather than for a list that is not there.
    let created = ok(
        &router,
        "CreateFirewallDomainList",
        json!({ "CreatorRequestId": "element-clauses", "Name": "element-clauses" }),
    )
    .await;
    let list_id = string_member(
        created
            .get("FirewallDomainList")
            .expect("the create answers with the FirewallDomainList"),
        "Id",
    );
    let over = domain_of(DOMAIN_MAX + 1);
    let at_the_maximum = domain_of(DOMAIN_MAX);
    let inside = domain_of(DOMAIN_MAX - 1);
    let long_value = "v".repeat(FILTER_VALUE_MAX + 1);

    // (case, operation, request, the message the refusal carries)
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a domain past the element maximum",
            "UpdateFirewallDomains",
            json!({
                "FirewallDomainListId": list_id,
                "Operation": "ADD",
                "Domains": [over],
            }),
            one_violation("domains", &format!("[{over}]"), &length_set(DOMAIN_MAX, 1)),
        ),
        (
            "an empty domain, below the element minimum",
            "UpdateFirewallDomains",
            json!({
                "FirewallDomainListId": list_id,
                "Operation": "ADD",
                "Domains": [""],
            }),
            one_violation("domains", "[]", &length_set(DOMAIN_MAX, 1)),
        ),
        (
            "one offending domain beside an admissible one",
            "UpdateFirewallDomains",
            json!({
                "FirewallDomainListId": list_id,
                "Operation": "ADD",
                "Domains": ["kept.example.test", over],
            }),
            one_violation(
                "domains",
                &format!("[kept.example.test, {over}]"),
                &length_set(DOMAIN_MAX, 1),
            ),
        ),
        (
            "two offending domains of one list",
            "UpdateFirewallDomains",
            json!({
                "FirewallDomainListId": list_id,
                "Operation": "ADD",
                "Domains": ["", ""],
            }),
            one_violation("domains", "[, ]", &length_set(DOMAIN_MAX, 1)),
        ),
        (
            "a filter value past the element maximum",
            "ListResolverDnssecConfigs",
            json!({
                "Filters": [{ "Name": "ResourceId", "Values": [long_value] }],
            }),
            one_violation(
                "filters.1.member.values",
                &format!("[{long_value}]"),
                &length_set(FILTER_VALUE_MAX, 1),
            ),
        ),
        (
            "an empty filter value, below the element minimum",
            "ListResolverDnssecConfigs",
            json!({
                "Filters": [{ "Name": "ResourceId", "Values": [""] }],
            }),
            one_violation(
                "filters.1.member.values",
                "[]",
                &length_set(FILTER_VALUE_MAX, 1),
            ),
        ),
        (
            "a filter value of a LATER filter",
            "ListResolverDnssecConfigs",
            json!({
                "Filters": [
                    { "Name": "ResourceId", "Values": ["vpc-kept"] },
                    { "Name": "ResourceId", "Values": ["vpc-kept", &long_value] },
                ],
            }),
            one_violation(
                "filters.2.member.values",
                &format!("[vpc-kept, {long_value}]"),
                &length_set(FILTER_VALUE_MAX, 1),
            ),
        ),
    ];

    for (case, operation, body, expected) in rows {
        let (status, parsed) = call(&router, operation, body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: the request must be refused, got {status}: {parsed}"
        );
        assert!(
            error_type(&parsed).contains("ValidationException"),
            "case {case:?}: the refusal must name ValidationException, got {parsed}"
        );
        let said = message(&parsed);
        assert_eq!(
            said, expected,
            "case {case:?}: expected {expected:?}, got {said:?}"
        );
    }

    // A value INSIDE the element's bounds passes this check and reaches the semantic one
    // behind it, which is a different refusal with a different code — so the bound is what
    // these clauses are about and not the request as a whole.
    for (case, operation, body, error, code) in [
        (
            "a domain at the greatest admissible length",
            "UpdateFirewallDomains",
            json!({
                "FirewallDomainListId": list_id,
                "Operation": "ADD",
                "Domains": [at_the_maximum],
            }),
            "ValidationException",
            "[RSLVR-02020]",
        ),
        (
            "a filter value of the greatest admissible length",
            "ListResolverDnssecConfigs",
            json!({
                "Filters": [{ "Name": "ResourceId", "Values": ["v".repeat(FILTER_VALUE_MAX)] }],
            }),
            "InvalidParameterException",
            "[RSLVR-01809]",
        ),
        (
            "a filter value of the smallest admissible length",
            "ListResolverDnssecConfigs",
            json!({
                "Filters": [{ "Name": "ResourceId", "Values": ["v"] }],
            }),
            "InvalidParameterException",
            "[RSLVR-01809]",
        ),
    ] {
        let (status, parsed) = call(&router, operation, body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: the request is refused on its own grounds, got {status}: {parsed}"
        );
        assert!(
            error_type(&parsed).contains(error),
            "case {case:?}: the refusal must name {error}, got {parsed}"
        );
        let said = message(&parsed);
        assert!(
            said.starts_with(code),
            "case {case:?}: the refusal must state {code:?}, got {said:?}"
        );
        assert!(
            !said.contains("failed to satisfy constraint"),
            "case {case:?}: an admissible value breaks no modelled constraint, got {said:?}"
        );
    }

    // …and a domain the element bound admits and the service accepts is STORED, which is the
    // other side of the same bound.
    ok(
        &router,
        "UpdateFirewallDomains",
        json!({
            "FirewallDomainListId": list_id,
            "Operation": "ADD",
            "Domains": [inside],
        }),
    )
    .await;
    let held = ok(
        &router,
        "ListFirewallDomains",
        json!({ "FirewallDomainListId": list_id }),
    )
    .await;
    let domains = held
        .get("Domains")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        domains.len(),
        1,
        "a domain inside the element bound is stored, got {held}"
    );
}
