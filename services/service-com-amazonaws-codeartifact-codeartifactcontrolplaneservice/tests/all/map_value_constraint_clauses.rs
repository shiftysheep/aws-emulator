// SPDX-License-Identifier: CC0-1.0

//! Where a constraint one of a MAP member's VALUES broke is reported, and what that clause
//! says — asserted end-to-end over the wire through the `MultiServiceRouter` the production
//! emulator serves with.
//!
//! THE RULE: a constraint declared on a map's VALUE shape is reported against the MAP MEMBER
//! — never against a synthesized `<map member>.<key>` path — with the whole map the request
//! carried quoted as the value (`{<key>=<value>, …}`, the entries in the order the request
//! wrote them) and the requirements a value of that map has to satisfy nested inside `Map
//! value must satisfy constraint: [ … ]`: the value shape's WHOLE declared set, not just the
//! constraint that happened to fail, closed — where that shape is judged by BOUNDS or an
//! EXPRESSION rather than by a declared value SET — with the presence requirement an entry of a
//! map that is not `@sparse` carries. So one offending map is ONE validation error however many
//! of its entries, or of one value's constraints, were broken.
//!
//! The rows differ along what the rule generalises over: the operation carrying the map
//! (three of them share `versionRevisions`), which constraint of the value shape the entry
//! breaks (the `@length` ceiling, its floor, the `@pattern`, and a value breaking two at
//! once), how many entries the map holds, and how many of them are offending.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, emulator, Answer};

/// The status and error code every row here must answer: `ValidationException`, which
/// `smithy_query(query="digest")` lists among this service's common errors with
/// `@httpError 400`.
const INVALID: (u16, &str) = (400, "ValidationException");

/// The map member the three batch package-version writes declare for its per-version
/// revision preconditions, and the member a clause about one of its values is stated at.
const REVISION_MAP: &str = "versionRevisions";

/// Every requirement a VALUE of `PackageVersionRevisionMap` has to satisfy, in the order a
/// clause states them: the `@length` ceiling its value shape declares, its floor, the
/// `@pattern` as this service ADVERTISES it, and last the presence requirement an entry of a
/// map that is not `@sparse` carries, which closes the set of a value judged by bounds and an
/// expression. Source:
/// `smithy_query(query="shape", shape="PackageVersionRevisionMap")` — value
/// `PackageVersionRevision` (@length 1..50, @pattern `^\S+$`, which is what a value is
/// CHECKED against); the service advertises that class as the non-control, non-whitespace one
/// it writes out elsewhere in the same model (`PackageGroupPattern`,
/// `^[^\p{C}\p{IsWhitespace}]+$`). The KEY shape `PackageVersion` declares bounds of its own
/// (@length 1..255, @pattern `^[^#/\s]+$`) which no clause about a VALUE states.
const REVISION_VALUE_REQUIREMENTS: [&str; 4] = [
    "Member must have length less than or equal to 50",
    "Member must have length greater than or equal to 1",
    r"Member must satisfy regular expression pattern: [^\p{C}\p{IsWhitespace}]+",
    VALUE_NOT_NULL,
];

/// Every requirement a VALUE of `PackageGroupOriginRestrictionTypeRestrictionsMap` has to
/// satisfy: the one constraint its value shape declares, an enumerated type's value set.
/// Source: `smithy_query(query="shape", shape="PackageGroupOriginRestrictionMode")` — declared
/// ALLOW, ALLOW_SPECIFIC_REPOSITORIES, BLOCK, INHERIT, listed below in the order this service
/// lists an enumerated set in (the one `tests/all/constraint_message_rules.rs` pins).
const RESTRICTION_VALUE_REQUIREMENTS: [&str; 1] =
    ["Member must satisfy enum value set: [ALLOW, BLOCK, INHERIT, ALLOW_SPECIFIC_REPOSITORIES]"];

/// The requirement an entry of a map that is not `@sparse` carries beyond the constraints its
/// value shape declares: it closes the set of a value judged by BOUNDS or an EXPRESSION, and no
/// clause nests it after an enumerated type's value SET, which is stated as the model declares
/// it and nothing besides.
const VALUE_NOT_NULL: &str = "Member must not be null";

/// The longest revision `PackageVersionRevision` admits, from the same shape.
const REVISION_MAX: usize = 50;

/// One row: a request whose `versionRevisions` carries at least one value outside the value
/// shape's declared set, and the map the clause must quote.
struct Case {
    label: &'static str,
    uri: String,
    /// The `versionRevisions` entries, in the order the request writes them.
    revisions: Vec<(&'static str, String)>,
    /// The members the operation requires beside the map, as its body carries them.
    body: Value,
}

/// The nested requirement a clause about a map's values carries: the value shape's whole
/// declared set.
fn map_value_requirement(requirements: &[&str]) -> String {
    format!(
        "Map value must satisfy constraint: [{}]",
        requirements.join(", ")
    )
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

/// A map as a clause quotes one: `{<key>=<value>, …}` in the order the request wrote the
/// entries.
fn rendered(entries: &[(&str, String)]) -> String {
    let pairs: Vec<String> = entries
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect();
    format!("{{{}}}", pairs.join(", "))
}

/// The body of `case`, with its `versionRevisions` map written in the row's own order.
fn body_of(case: &Case) -> Value {
    let mut body = case.body.clone();
    let mut map = serde_json::Map::new();
    for (key, value) in &case.revisions {
        map.insert((*key).to_string(), Value::String(value.clone()));
    }
    body["versionRevisions"] = Value::Object(map);
    body
}

/// Assert one row, naming the case and the actual answer on every failure.
fn assert_case(case: &Case, answer: &Answer) {
    let label = case.label;
    assert_eq!(
        (answer.status, answer.code()),
        (INVALID.0, INVALID.1.to_string()),
        "case {label:?}: expected {INVALID:?}, got {answer:?}"
    );
    let expected = envelope(&[clause(
        &rendered(&case.revisions),
        REVISION_MAP,
        &map_value_requirement(&REVISION_VALUE_REQUIREMENTS),
    )]);
    assert_eq!(
        answer.message(),
        expected,
        "case {label:?}: expected {expected:?}, got {:?}",
        answer.message()
    );
}

/// The rows: the same rule over three operations, four ways of breaking the value shape's
/// set, and maps of one and two entries.
fn cases() -> Vec<Case> {
    let coordinate = "domain=ok-domain&format=generic&package=artifact";
    let over_the_ceiling = "q".repeat(REVISION_MAX + 1);
    vec![
        Case {
            label: "CopyPackageVersions, one entry past the revision ceiling",
            uri: format!(
                "/v1/package/versions/copy?{coordinate}&source-repository=src-repo\
                 &destination-repository=dst-repo"
            ),
            revisions: vec![("2.1.0", over_the_ceiling.clone())],
            body: json!({}),
        },
        Case {
            label: "DisposePackageVersions, one entry past the revision ceiling",
            uri: format!("/v1/package/versions/dispose?{coordinate}&repository=ok-repo"),
            revisions: vec![("2.1.0", over_the_ceiling.clone())],
            body: json!({ "versions": ["2.1.0"] }),
        },
        Case {
            label: "UpdatePackageVersionsStatus, one entry past the revision ceiling",
            uri: format!("/v1/package/versions/update_status?{coordinate}&repository=ok-repo"),
            revisions: vec![("2.1.0", over_the_ceiling.clone())],
            body: json!({ "versions": ["2.1.0"], "targetStatus": "Archived" }),
        },
        Case {
            label: "CopyPackageVersions, an empty revision (under the floor and off the \
                    expression)",
            uri: format!(
                "/v1/package/versions/copy?{coordinate}&source-repository=src-repo\
                 &destination-repository=dst-repo"
            ),
            revisions: vec![("1.0.0", String::new())],
            body: json!({}),
        },
        Case {
            label: "DisposePackageVersions, a revision carrying whitespace",
            uri: format!("/v1/package/versions/dispose?{coordinate}&repository=ok-repo"),
            revisions: vec![("10.20.30", "rev one".to_string())],
            body: json!({ "versions": ["10.20.30"] }),
        },
        Case {
            label: "UpdatePackageVersionsStatus, two entries of which one is offending",
            uri: format!("/v1/package/versions/update_status?{coordinate}&repository=ok-repo"),
            revisions: vec![
                ("3.1.4", "Zm9vYmFyCg".to_string()),
                ("2.1.0", over_the_ceiling.clone()),
            ],
            body: json!({ "versions": ["3.1.4", "2.1.0"], "targetStatus": "Published" }),
        },
        Case {
            label: "CopyPackageVersions, two offending entries are still one error",
            uri: format!(
                "/v1/package/versions/copy?{coordinate}&source-repository=src-repo\
                 &destination-repository=dst-repo"
            ),
            revisions: vec![
                ("0.0.1+build.7", "rev one".to_string()),
                ("2.1.0", over_the_ceiling),
            ],
            body: json!({}),
        },
    ]
}

/// THE RULE, over the whole table.
#[tokio::test]
async fn a_map_values_constraint_is_reported_at_the_map_member() {
    let router = emulator();
    for case in cases() {
        let answer = call(&router, "POST", &case.uri, Some(body_of(&case))).await;
        assert_case(&case, &answer);
    }
}

/// The grouped clause rides the SAME counted envelope as every other clause: a request that
/// breaks a scalar member's constraint and a map value's at once is one refusal counting two
/// validation errors, one clause for the member and one for the map.
#[tokio::test]
async fn a_grouped_clause_is_counted_with_the_other_clauses_of_one_request() {
    let router = emulator();
    let revisions = vec![("2.1.0", "rev one".to_string())];
    // `domain` is `DomainName` (@length 2..50, @pattern `^[a-z][a-z0-9\-]{0,48}[a-z0-9]$`), so
    // a single character breaks its floor and its expression — two clauses — beside the map's
    // one.
    let answer = call(
        &router,
        "POST",
        "/v1/package/versions/dispose?domain=d&format=generic&package=artifact\
         &repository=ok-repo",
        Some(json!({
            "versions": ["2.1.0"],
            "versionRevisions": { "2.1.0": "rev one" },
        })),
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
        "the map's clause is counted with the member's two: got {message:?}"
    );
    let grouped = clause(
        &rendered(&revisions),
        REVISION_MAP,
        &map_value_requirement(&REVISION_VALUE_REQUIREMENTS),
    );
    assert!(
        message.contains(&grouped),
        "expected the grouped clause {grouped:?} in {message:?}"
    );
    assert!(
        message.contains("at 'domain' failed to satisfy constraint: Member must have length \
                          greater than or equal to 2"),
        "expected the member's own clause beside it, got {message:?}"
    );
    assert!(
        !message.contains(&format!("at '{REVISION_MAP}.")),
        "no clause names a synthesized per-entry path, got {message:?}"
    );
}

/// A map every entry of which satisfies the value shape's set earns NO clause at all: this
/// layer words a refusal, it does not make one. The request is otherwise valid, so it reaches
/// the handler and is refused for the resource it names instead.
#[tokio::test]
async fn a_map_within_its_declared_set_is_not_refused_for_its_values() {
    let router: MultiServiceRouter = emulator();
    let answer = call(
        &router,
        "POST",
        "/v1/package/versions/dispose?domain=ok-domain&format=generic&package=artifact\
         &repository=ok-repo",
        Some(json!({
            "versions": ["2.1.0"],
            "versionRevisions": { "2.1.0": "Zm9vYmFyCg" },
        })),
    )
    .await;
    assert_ne!(
        (answer.status, answer.code()),
        (INVALID.0, INVALID.1.to_string()),
        "a revision inside the declared set is no constraint failure, got {answer:?}"
    );
}

/// The other half of the advertised-expression rule: a clause about a member carrying ONE
/// value of that shape advertises the same class the nested set does.
///
/// `GetPackageVersionAsset$packageVersionRevision` (the query parameter `revision`) targets
/// `PackageVersionRevision`, the same shape `versionRevisions` holds as its values
/// (`smithy_query(query="operation", operation="GetPackageVersionAsset")`), so the expression
/// a refusal advertises for it is the one the grouped clause nests. The value is CHECKED
/// against the model's own expression either way: a revision carrying whitespace is refused
/// here as it is anywhere.
#[tokio::test]
async fn the_revision_input_advertises_the_same_expression() {
    let router = emulator();
    let answer = call(
        &router,
        "GET",
        "/v1/package/version/asset?domain=ok-domain&repository=ok-repo&format=generic\
         &package=artifact&version=2.1.0&asset=content.txt&revision=rev%20one",
        None,
    )
    .await;
    assert_eq!(
        (answer.status, answer.code()),
        (INVALID.0, INVALID.1.to_string()),
        "expected {INVALID:?}, got {answer:?}"
    );
    let expected = envelope(&[clause(
        "rev one",
        "packageVersionRevision",
        REVISION_VALUE_REQUIREMENTS[2],
    )]);
    assert_eq!(
        answer.message(),
        expected,
        "expected {expected:?}, got {:?}",
        answer.message()
    );
}

/// The same rule over a map whose VALUE shape is an enumerated type rather than a bounded
/// string, on another operation and another HTTP method: the clause is stated at the map
/// member with the whole map quoted and the type's admissible values listed in the order this
/// service lists an enumerated set in, nested inside the same wrapper.
///
/// `UpdatePackageGroupOriginConfiguration$restrictions` targets a map whose value is
/// `PackageGroupOriginRestrictionMode` (declared ALLOW, ALLOW_SPECIFIC_REPOSITORIES, BLOCK,
/// INHERIT, and keyed by `PackageGroupOriginRestrictionType`). Source:
/// `smithy_query(query="operation", operation="UpdatePackageGroupOriginConfiguration")` and
/// `smithy_query(query="shape", shape="PackageGroupOriginRestrictionMode")`. The ORDER below
/// is this service's, the one `tests/all/constraint_message_rules.rs` pins for every clause
/// that lists a value set.
#[tokio::test]
async fn a_map_of_enum_values_is_reported_at_the_map_member_too() {
    let router = emulator();
    let entries = vec![("PUBLISH", "DENY".to_string())];
    let answer = call(
        &router,
        "PUT",
        "/v1/package-group-origin-configuration?domain=ok-domain&package-group=%2Fnpm%2F*",
        Some(json!({ "restrictions": { "PUBLISH": "DENY" } })),
    )
    .await;
    assert_eq!(
        (answer.status, answer.code()),
        (INVALID.0, INVALID.1.to_string()),
        "expected {INVALID:?}, got {answer:?}"
    );
    let expected = envelope(&[clause(
        &rendered(&entries),
        "restrictions",
        &map_value_requirement(&RESTRICTION_VALUE_REQUIREMENTS),
    )]);
    assert_eq!(
        answer.message(),
        expected,
        "expected {expected:?}, got {:?}",
        answer.message()
    );
}

/// One row of [`a_grouped_clause_nests_the_declared_set_alone`]: a request whose map member
/// `member` carries an offending entry, and the requirements the clause about it must nest.
struct SetCase {
    label: &'static str,
    method: &'static str,
    uri: String,
    /// The members the operation requires beside the map, as its body carries them.
    body: Value,
    /// The map member the offending entry belongs to, and the member the clause names.
    member: &'static str,
    /// The map's entries, in the order the request writes them.
    entries: Vec<(&'static str, String)>,
    /// The value shape's declared requirements, in the order a clause states them.
    requirements: &'static [&'static str],
}

/// THE NESTED SET: a grouped clause lists exactly the requirements the map's VALUE SHAPE
/// declares, closed with the presence requirement an entry of a non-sparse map carries where
/// that shape is judged by BOUNDS or an EXPRESSION — and never after an enumerated type's value
/// SET, which is stated as the model declares it and nothing besides.
///
/// The rows are every map member this model declares a constrained value shape for, so they
/// differ along the value shape's CLASS (a bounded string carrying an expression against an
/// enumerated type), the number of requirements the set therefore holds (four against one),
/// whether the presence requirement closes it, the operation and its HTTP method, and the
/// number of entries the offending map carries.
#[tokio::test]
async fn a_grouped_clause_nests_the_declared_set_alone() {
    let router = emulator();
    let coordinate = "domain=ok-domain&format=generic&package=artifact";
    let rows = vec![
        SetCase {
            label: "versionRevisions, a bounded string carrying an expression",
            method: "POST",
            uri: format!("/v1/package/versions/dispose?{coordinate}&repository=ok-repo"),
            body: json!({ "versions": ["2.1.0", "3.1.4"] }),
            member: REVISION_MAP,
            entries: vec![
                ("2.1.0", "rev one".to_string()),
                ("3.1.4", "Zm9vYmFyCg".to_string()),
            ],
            requirements: &REVISION_VALUE_REQUIREMENTS,
        },
        SetCase {
            label: "restrictions, an enumerated type",
            method: "PUT",
            uri: "/v1/package-group-origin-configuration?domain=ok-domain\
                  &package-group=%2Fnpm%2F*"
                .to_string(),
            body: json!({}),
            member: "restrictions",
            entries: vec![("PUBLISH", "DENY".to_string())],
            requirements: &RESTRICTION_VALUE_REQUIREMENTS,
        },
    ];
    for row in rows {
        let SetCase {
            label,
            method,
            uri,
            body,
            member,
            entries,
            requirements,
        } = &row;
        let mut sent = body.clone();
        let mut map = serde_json::Map::new();
        for (key, value) in entries {
            map.insert((*key).to_string(), Value::String(value.clone()));
        }
        sent[*member] = Value::Object(map);
        let answer = call(&router, method, uri, Some(sent)).await;
        assert_eq!(
            (answer.status, answer.code()),
            (INVALID.0, INVALID.1.to_string()),
            "case {label:?}: expected {INVALID:?}, got {answer:?}"
        );
        let expected = envelope(&[clause(
            &rendered(entries),
            member,
            &map_value_requirement(requirements),
        )]);
        assert_eq!(
            answer.message(),
            expected,
            "case {label:?}: expected {expected:?}, got {:?}",
            answer.message()
        );
        assert_eq!(
            answer.message().contains(VALUE_NOT_NULL),
            requirements.contains(&VALUE_NOT_NULL),
            "case {label:?}: only a value judged by bounds or an expression closes its set \
             with the presence requirement, got {:?}",
            answer.message()
        );
    }
}
