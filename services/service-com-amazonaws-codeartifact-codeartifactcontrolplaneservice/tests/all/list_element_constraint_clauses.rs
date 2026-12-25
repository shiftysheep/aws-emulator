// SPDX-License-Identifier: CC0-1.0

//! Where a constraint one of a LIST member's ELEMENTS broke is reported, and what that
//! clause says — asserted end-to-end over the wire through the `MultiServiceRouter` the
//! production emulator serves with.
//!
//! THE RULE: a constraint declared on a list's ELEMENT shape is reported against the LIST
//! MEMBER — never against a synthesized `<member>.<position>.member` path — with the whole
//! list the request carried quoted as the value (`[<element>, …]`, the elements in position
//! order) and the requirements an element has to satisfy nested inside `Member must satisfy
//! constraint: [ … ]`: the element shape's WHOLE declared set, not just the constraint that
//! happened to fail. So one offending list is ONE validation error however many of its
//! positions, or of one element's constraints, were broken. It is the LIST half of the rule
//! `tests/all/map_value_constraint_clauses.rs` pins for a map's values.
//!
//! The rows differ along what the rule generalises over: the operation carrying the list
//! (four of them share `versions`, a fifth carries `tagKeys`), the ELEMENT SHAPE and
//! therefore the nested set, which constraint of that shape the element breaks (the
//! `@length` ceiling, its floor, the `@pattern`, and an element breaking two at once), how
//! many elements the list holds, and how many of them are offending.

use serde_json::{json, Value};

use crate::harness::{call, emulator, Answer};

/// The status and error code every row here must answer: `ValidationException`, which
/// `smithy_query(query="digest")` lists among this service's common errors with
/// `@httpError 400`.
const INVALID: (u16, &str) = (400, "ValidationException");

/// The list member the four batch package-version writes name the versions they act on by.
const VERSION_LIST: &str = "versions";

/// The list member the tagging surface names the tags it removes by.
const TAG_KEY_LIST: &str = "tagKeys";

/// Every requirement an ELEMENT of `PackageVersionList` has to satisfy, in the order a clause
/// states them: the `@length` ceiling the element shape declares, then its floor, then the
/// `@pattern` as this service ADVERTISES one — the model's expression without the whole-value
/// anchors and with the whitespace class it abbreviates written out as the two Unicode classes
/// this service publishes it as, the same substitution the recorded refusal for a package
/// version's revision shows. Source: `smithy_query(query="shape",
/// shape="PackageVersionList,PackageVersion")` — member `PackageVersion`, @length 1..255,
/// @pattern `^[^#/\s]+$`.
const VERSION_ELEMENT_REQUIREMENTS: [&str; 3] = [
    "Member must have length less than or equal to 255",
    "Member must have length greater than or equal to 1",
    r"Member must satisfy regular expression pattern: [^#/\p{C}\p{IsWhitespace}]+",
];

/// Every requirement an ELEMENT of `TagKeyList` has to satisfy, read the same way — its
/// expression names no abbreviated class, so it is advertised as the model writes it, anchors
/// aside. Source: `smithy_query(query="shape", shape="TagKeyList,TagKey")` — member `TagKey`,
/// @length 1..128, @pattern `^\P{C}+$`.
const TAG_KEY_ELEMENT_REQUIREMENTS: [&str; 3] = [
    "Member must have length less than or equal to 128",
    "Member must have length greater than or equal to 1",
    r"Member must satisfy regular expression pattern: \P{C}+",
];

/// The longest version `PackageVersion` admits, from the same shape.
const VERSION_MAX: usize = 255;

/// The longest tag key `TagKey` admits, from the same shape.
const TAG_KEY_MAX: usize = 128;

/// One row: a request whose list member carries at least one element outside the element
/// shape's declared set.
struct Case {
    label: &'static str,
    method: &'static str,
    uri: String,
    /// The member the clause must be stated at.
    member: &'static str,
    /// The requirements the clause must nest, in order.
    requirements: &'static [&'static str],
    /// The list the clause must quote, in position order.
    elements: Vec<String>,
    /// The request body, with the list member already written into it.
    body: Value,
}

/// The nested requirement a clause about a list's elements carries: the element shape's whole
/// declared set.
fn element_requirement(requirements: &[&str]) -> String {
    format!("Member must satisfy constraint: [{}]", requirements.join(", "))
}

/// The one clause a constraint violation contributes.
fn clause(value: &str, member: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{member}' failed to satisfy constraint: {requirement}")
}

/// The counted envelope over `clauses`, joined the way AWS joins them.
fn envelope(clauses: &[String]) -> String {
    match clauses.len() {
        1 => format!("1 validation error detected: {}", clauses[0]),
        n => format!("{n} validation errors detected: {}", clauses.join("; ")),
    }
}

/// A list as a clause quotes one: `[<element>, …]` in position order.
fn rendered(elements: &[String]) -> String {
    format!("[{}]", elements.join(", "))
}

/// The message `case` must be refused with: one clause, at the list member, quoting the whole
/// list and nesting the element shape's declared set.
fn expected_message(case: &Case) -> String {
    envelope(&[clause(
        &rendered(&case.elements),
        case.member,
        &element_requirement(case.requirements),
    )])
}

/// The rows: the same rule over five operations, two element shapes, four ways of breaking an
/// element's set, and lists of one, two and three elements.
fn cases() -> Vec<Case> {
    let coordinate = "domain=ok-domain&format=generic&package=artifact";
    let copy = format!(
        "/v1/package/versions/copy?{coordinate}&source-repository=src-repo\
         &destination-repository=dst-repo"
    );
    let over_the_ceiling = "9".repeat(VERSION_MAX + 1);
    let long_key = "k".repeat(TAG_KEY_MAX + 1);
    vec![
        Case {
            label: "CopyPackageVersions, one version off the expression",
            method: "POST",
            uri: copy.clone(),
            member: VERSION_LIST,
            requirements: &VERSION_ELEMENT_REQUIREMENTS,
            elements: vec!["2.4/1".to_string()],
            body: json!({ "versions": ["2.4/1"] }),
        },
        Case {
            label: "CopyPackageVersions, one offending version among three",
            method: "POST",
            uri: copy.clone(),
            member: VERSION_LIST,
            requirements: &VERSION_ELEMENT_REQUIREMENTS,
            elements: vec![
                "1.0.0".to_string(),
                "2.0.0-rc.1".to_string(),
                "has space".to_string(),
            ],
            body: json!({ "versions": ["1.0.0", "2.0.0-rc.1", "has space"] }),
        },
        Case {
            label: "CopyPackageVersions, two offending versions are still one error",
            method: "POST",
            uri: copy,
            member: VERSION_LIST,
            requirements: &VERSION_ELEMENT_REQUIREMENTS,
            elements: vec!["a#b".to_string(), "c/d".to_string()],
            body: json!({ "versions": ["a#b", "c/d"] }),
        },
        Case {
            label: "DeletePackageVersions, a version past its ceiling",
            method: "POST",
            uri: format!("/v1/package/versions/delete?{coordinate}&repository=ok-repo"),
            member: VERSION_LIST,
            requirements: &VERSION_ELEMENT_REQUIREMENTS,
            elements: vec![over_the_ceiling.clone()],
            body: json!({ "versions": [over_the_ceiling.clone()] }),
        },
        Case {
            label: "DisposePackageVersions, an empty version (under the floor and off the \
                    expression)",
            method: "POST",
            uri: format!("/v1/package/versions/dispose?{coordinate}&repository=ok-repo"),
            member: VERSION_LIST,
            requirements: &VERSION_ELEMENT_REQUIREMENTS,
            elements: vec![String::new()],
            body: json!({ "versions": [""] }),
        },
        Case {
            label: "UpdatePackageVersionsStatus, a version carrying a path separator",
            method: "POST",
            uri: format!("/v1/package/versions/update_status?{coordinate}&repository=ok-repo"),
            member: VERSION_LIST,
            requirements: &VERSION_ELEMENT_REQUIREMENTS,
            elements: vec!["1.0.0".to_string(), "2.4/1".to_string()],
            body: json!({ "versions": ["1.0.0", "2.4/1"], "targetStatus": "Archived" }),
        },
        Case {
            label: "UntagResource, a tag key past its ceiling",
            method: "POST",
            uri: format!(
                "/v1/untag?resourceArn={}",
                crate::harness::package_group_arn("ok-domain", "/npm/*")
                    .replace(':', "%3A")
                    .replace('/', "%2F")
            ),
            member: TAG_KEY_LIST,
            requirements: &TAG_KEY_ELEMENT_REQUIREMENTS,
            elements: vec!["env".to_string(), long_key.clone()],
            body: json!({ "tagKeys": ["env", long_key] }),
        },
    ]
}

/// Assert one row, naming the case and the actual answer on every failure.
fn assert_case(case: &Case, answer: &Answer) {
    let label = case.label;
    assert_eq!(
        (answer.status, answer.code()),
        (INVALID.0, INVALID.1.to_string()),
        "case {label:?}: expected {INVALID:?}, got {answer:?}"
    );
    let expected = expected_message(case);
    assert_eq!(
        answer.message(),
        expected,
        "case {label:?}: expected {expected:?}, got {:?}",
        answer.message()
    );
}

/// THE RULE, over the whole table.
#[tokio::test]
async fn a_list_elements_constraint_is_reported_at_the_list_member() {
    let router = emulator();
    for case in cases() {
        assert_case(
            &case,
            &call(&router, case.method, &case.uri, Some(case.body.clone())).await,
        );
    }
}

/// The grouped clause rides the SAME counted envelope as every other clause: a request that
/// breaks a scalar member's constraints and a list element's at once is one refusal counting
/// every clause, the list's among them.
#[tokio::test]
async fn a_grouped_list_clause_is_counted_with_the_other_clauses_of_one_request() {
    let router = emulator();
    // `domain` is `DomainName` (@length 2..50, @pattern `^[a-z][a-z0-9\-]{0,48}[a-z0-9]$`), so
    // a single character breaks its floor and its expression — two clauses — beside the
    // list's one.
    let answer = call(
        &router,
        "POST",
        "/v1/package/versions/dispose?domain=d&format=generic&package=artifact\
         &repository=ok-repo",
        Some(json!({ "versions": ["2.4/1"] })),
    )
    .await;
    assert_eq!(
        (answer.status, answer.code()),
        (INVALID.0, INVALID.1.to_string()),
        "expected {INVALID:?}, got {answer:?}"
    );
    let message = answer.message();
    assert!(
        message.starts_with("3 validation errors detected: "),
        "the list's clause is counted with the member's two: got {message:?}"
    );
    let grouped = clause(
        &rendered(&["2.4/1".to_string()]),
        VERSION_LIST,
        &element_requirement(&VERSION_ELEMENT_REQUIREMENTS),
    );
    assert!(
        message.contains(&grouped),
        "expected the grouped clause {grouped:?} in {message:?}"
    );
}

/// A list whose every element satisfies the element shape's set earns no clause at all: the
/// grouping states the collection a constraint was broken IN, never one the request merely
/// carried.
#[tokio::test]
async fn a_well_formed_list_earns_no_clause() {
    let router = emulator();
    let answer = call(
        &router,
        "POST",
        "/v1/package/versions/dispose?domain=d&format=generic&package=artifact\
         &repository=ok-repo",
        Some(json!({ "versions": ["1.0.0", "2.0.0"] })),
    )
    .await;
    let message = answer.message();
    assert!(
        !message.contains(&format!("at '{VERSION_LIST}'")),
        "a well-formed list is not named in {message:?}"
    );
}
