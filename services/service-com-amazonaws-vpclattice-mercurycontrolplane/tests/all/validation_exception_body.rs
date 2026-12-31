// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the BODY of a `ValidationException`: the three members the model
//! declares for it, and the clause each of them is built from.
//!
//! Every case drives the emulator the way a client does — a restJson1 request through the
//! router that mounts the service — and reads the refusal off the wire, so nothing here can
//! pass on a canned body.
//!
//! The rule under test: a value outside a constraint the model declares is refused HTTP 400
//! `ValidationException` whose body carries all three of its modelled members —
//! `reason` `fieldValidationFailed`, one `fieldList` entry per refused member whose `name` is
//! that member's dotted path and whose `message` is the clause about it, and a `message` that
//! is the counted envelope over exactly those clauses. One clause is
//! `Value '<submitted value>' at '<member path>' failed to satisfy constraint: <requirement>`,
//! where the value is the one the REQUEST carried — a collection rendered as the entries it
//! holds, and anything longer than the service's own ceiling cut there and marked — and the
//! requirement is fixed per constraint kind.
//!
//! The rows differ along what that rule generalises over: the CONSTRAINT kind (a numeric
//! range at each of its two bounds, an enumerated value set, a string length, a list's
//! cardinality, a map's cardinality, a pattern), the member's POSITION in the request (a
//! top-level body member, a member of a nested structure, an element of a list, a query
//! parameter), the kind of VALUE quoted (a number, a short string, a 2049-character string, a
//! list of structures, a map of 201 entries), the COUNT of members refused in one request
//! (one, and two at once), and the operation that was called.

use crate::vpclattice_service_slice::{message_of, Answer, Lattice};

/// The member of a refusal body that says what class of refusal it is, and the value the
/// model gives a member whose value failed validation.
/// SOURCE: `smithy_query(query="shape",shape="ValidationExceptionReason")`.
const REASON_MEMBER: &str = "reason";
const REASON_FIELD_VALIDATION_FAILED: &str = "fieldValidationFailed";

/// An identifier of `prefix` that is well formed — the prefix plus 17 characters of the
/// modelled alphabet — so a row that refuses ANOTHER member of the same request reports only
/// the members it means to.
fn well_formed(prefix: &str) -> String {
    format!("{prefix}{}", "0".repeat(17))
}

/// How a row's refusal counts its clauses.
#[derive(Clone, Copy)]
enum Envelope {
    /// The count with the word INFLECTED, which every operation of this service but one
    /// writes.
    Inflected,
    /// The count with the PARENTHESISED plural, which the resource-endpoint-association
    /// listing writes (SOURCE: recorded AWS behaviour for that operation).
    FixedPlural,
}

impl Envelope {
    /// What a refusal stating `clauses` clauses opens with, up to and including the
    /// separator before the first clause.
    fn prefix(self, clauses: usize) -> String {
        match self {
            Self::Inflected if clauses == 1 => "1 validation error detected: ".to_string(),
            Self::Inflected => format!("{clauses} validation errors detected: "),
            Self::FixedPlural => format!("{clauses} validation error(s) detected: "),
        }
    }
}

/// How much of a refused value one clause of this service quotes, and what it writes where
/// the rest would stand.
///
/// SOURCE: recorded AWS behaviour — a refusal of a 2049-character member quotes the first 49
/// characters of what was sent and marks the rest; the marker names nothing about the value's
/// size.
const MAX_QUOTED_VALUE: usize = 49;
const QUOTED_VALUE_ELISION: &str = "... (truncated)";

/// `value` as a clause quotes it: itself when it fits, its first [`MAX_QUOTED_VALUE`]
/// characters plus the marker when it does not.
fn quoted(value: &str) -> String {
    if value.len() <= MAX_QUOTED_VALUE {
        return value.to_string();
    }
    format!("{}{QUOTED_VALUE_ELISION}", &value[..MAX_QUOTED_VALUE])
}

/// What the clause quotes where the submitted value goes.
enum Quoted {
    /// Exactly this text — the value the request carried, rendered as a value of its type.
    Exact(String),
    /// A COLLECTION, rendered as the entries it holds: the text opens and closes with the
    /// brackets of that collection and names every part listed here.
    Collection {
        open: char,
        close: char,
        parts: Vec<String>,
    },
    /// A value the service's own ceiling CUT: the text opens with this, names every part
    /// listed here, and ends with the elision marker.
    Held {
        opens_with: String,
        parts: Vec<String>,
    },
}

/// One clause a row's refusal has to state.
struct Clause {
    /// The dotted member path, as the request addressed the member.
    member: &'static str,
    /// What the clause quotes as the submitted value.
    quoted: Quoted,
    /// The requirement sentence, fixed per constraint kind.
    requirement: String,
}

/// One row: a request the model refuses, and every clause its refusal has to carry.
struct Row {
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<serde_json::Value>,
    envelope: Envelope,
    clauses: Vec<Clause>,
}

/// AWS's requirement sentence for each constraint kind, written out here rather than read
/// from the crate so a row pins the wire text and not whatever the code holds.
fn at_least(min: i64) -> String {
    format!("Member must have value greater than or equal to {min}")
}
fn at_most(max: i64) -> String {
    format!("Member must have value less than or equal to {max}")
}
fn no_longer_than(max: usize) -> String {
    format!("Member must have length less than or equal to {max}")
}
fn no_shorter_than(min: usize) -> String {
    format!("Member must have length greater than or equal to {min}")
}
fn one_of(values: &[&str]) -> String {
    format!("Member must satisfy enum value set: [{}]", values.join(", "))
}
fn matching(pattern: &str) -> String {
    format!("Member must satisfy regular expression pattern: {pattern}")
}

/// The `fieldList` of a refusal, as `(name, message)` pairs in the order the body carries
/// them.
fn field_list(case: &str, answer: &Answer) -> Vec<(String, String)> {
    answer.body["fieldList"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: a refused member is reported in fieldList, got {}",
                answer.body
            )
        })
        .iter()
        .map(|field| {
            let named = field["name"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: a fieldList entry names its member, got {field}")
            });
            let message = field["message"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: a fieldList entry states its clause, got {field}")
            });
            (named.to_string(), message.to_string())
        })
        .collect()
}

/// The value `clause` quotes, given the member path and requirement it is about — or a panic
/// naming the case when the clause is not the construction AWS states one in.
fn quoted_value(case: &str, clause: &str, member: &str, requirement: &str) -> String {
    let opening = "Value '";
    let closing = format!("' at '{member}' failed to satisfy constraint: {requirement}");
    assert!(
        clause.starts_with(opening) && clause.ends_with(&closing),
        "case {case:?}: expected a clause quoting the value at {member:?} and stating \
         {requirement:?}, got {clause:?}"
    );
    clause[opening.len()..clause.len() - closing.len()].to_string()
}

/// 201 tags, one past the modelled `TagMap` ceiling, as a request body member and as the
/// `<key>=<value>` parts the clause about them has to name.
fn tags_past_the_ceiling() -> (serde_json::Value, Vec<String>) {
    let keys: Vec<String> = (0..=200).map(|index| format!("k{index:03}")).collect();
    let body: serde_json::Map<String, serde_json::Value> = keys
        .iter()
        .map(|key| (key.clone(), serde_json::json!("v")))
        .collect();
    let parts = keys.iter().map(|key| format!("{key}=v")).collect();
    (serde_json::Value::Object(body), parts)
}

/// Six header matches, one past `HeaderMatchList`'s modelled ceiling, as the `headerMatches`
/// body member and as the parts the clause quoting that list has to name — only the parts
/// that fall inside what one clause quotes, since the rendering of six of them is longer than
/// that.
fn header_matches_past_the_ceiling() -> (serde_json::Value, Vec<String>) {
    let names: Vec<String> = (0..6).map(|index| format!("x-route-{index}")).collect();
    let matches: Vec<serde_json::Value> = names
        .iter()
        .map(|name| serde_json::json!({ "name": name, "match": { "exact": "v" } }))
        .collect();
    let parts = vec![
        format!("name={}", names[0]),
        // The nested match renders under its own shape's name, which is the one fact a
        // structure reached as a member of another one does not carry itself.
        "match=HeaderMatchTyp".to_string(),
    ];
    (serde_json::Value::Array(matches), parts)
}

#[tokio::test]
async fn a_refused_member_is_reported_in_the_message_the_reason_and_the_field_list() {
    let lattice = Lattice::new();
    let service_id = well_formed("svc-");
    let listener_id = well_formed("listener-");
    let rules_path = format!("/services/{service_id}/listeners/{listener_id}/rules");
    // One character past `HealthCheckPath`'s modelled maximum, every character of it inside
    // that member's own pattern, so the length is the one thing refused.
    let long_path = format!("/{}", "p".repeat(2048));
    // One character past `CertificateArn`'s modelled maximum, inside that member's pattern
    // for the same reason.
    let long_certificate = {
        let head = "arn:aws:acm::000000000000:certificate/";
        format!("{head}{}", "0".repeat(2049 - head.len()))
    };
    let (many_tags, tag_parts) = tags_past_the_ceiling();
    let (many_header_matches, header_parts) = header_matches_past_the_ceiling();

    let rows: Vec<Row> = vec![
        Row {
            case: "a rule priority below the modelled range",
            method: "POST",
            path: rules_path.clone(),
            body: Some(serde_json::json!({
                "name": "priority-under",
                "priority": 0,
                "match": { "httpMatch": {} },
                "action": { "fixedResponse": { "statusCode": 404 } },
            })),
            envelope: Envelope::Inflected,
            clauses: vec![Clause {
                member: "priority",
                quoted: Quoted::Exact("0".to_string()),
                // SOURCE: `smithy_query(query="shape",shape="RulePriority")` -> range 1..2000.
                requirement: at_least(1),
            }],
        },
        Row {
            case: "a rule priority above the modelled range",
            method: "POST",
            path: rules_path.clone(),
            body: Some(serde_json::json!({
                "name": "priority-over",
                "priority": 2001,
                "match": { "httpMatch": {} },
                "action": { "fixedResponse": { "statusCode": 404 } },
            })),
            envelope: Envelope::Inflected,
            clauses: vec![Clause {
                member: "priority",
                quoted: Quoted::Exact("2001".to_string()),
                requirement: at_most(2000),
            }],
        },
        Row {
            case: "two members of one request refused at once",
            method: "POST",
            path: rules_path.clone(),
            body: Some(serde_json::json!({
                "name": "ab",
                "priority": 0,
                "match": { "httpMatch": {} },
                "action": { "fixedResponse": { "statusCode": 404 } },
            })),
            envelope: Envelope::Inflected,
            clauses: vec![
                Clause {
                    member: "name",
                    quoted: Quoted::Exact("ab".to_string()),
                    // SOURCE: `smithy_query(query="shape",shape="RuleName")` -> length 3..63.
                    requirement: no_shorter_than(3),
                },
                Clause {
                    member: "priority",
                    quoted: Quoted::Exact("0".to_string()),
                    requirement: at_least(1),
                },
            ],
        },
        Row {
            case: "an IP address type outside the enumerated set",
            method: "POST",
            path: "/targetgroups".to_string(),
            body: Some(serde_json::json!({
                "name": "group-enum",
                "type": "IP",
                "config": { "ipAddressType": "DUALSTACK" },
            })),
            envelope: Envelope::Inflected,
            clauses: vec![Clause {
                member: "config.ipAddressType",
                quoted: Quoted::Exact("DUALSTACK".to_string()),
                // SOURCE: `smithy_query(query="shape",shape="IpAddressType")`.
                requirement: one_of(&["IPV4", "IPV6"]),
            }],
        },
        Row {
            case: "a health check path one character past the modelled maximum",
            method: "PATCH",
            path: format!("/targetgroups/{}", well_formed("tg-")),
            body: Some(serde_json::json!({ "healthCheck": { "path": long_path } })),
            envelope: Envelope::Inflected,
            clauses: vec![Clause {
                member: "healthCheck.path",
                quoted: Quoted::Exact(quoted(&long_path)),
                // SOURCE: `smithy_query(query="shape",shape="HealthCheckPath")` -> length ..2048.
                requirement: no_longer_than(2048),
            }],
        },
        Row {
            case: "a certificate ARN one character past the modelled maximum",
            method: "POST",
            path: "/services".to_string(),
            body: Some(serde_json::json!({
                "name": "cert-service",
                "certificateArn": long_certificate,
            })),
            envelope: Envelope::Inflected,
            clauses: vec![Clause {
                member: "certificateArn",
                quoted: Quoted::Exact(quoted(&long_certificate)),
                // SOURCE: `smithy_query(query="shape",shape="CertificateArn")` -> length ..2048.
                requirement: no_longer_than(2048),
            }],
        },
        Row {
            case: "a client token of characters the modelled pattern excludes",
            method: "POST",
            path: "/accesslogsubscriptions".to_string(),
            body: Some(serde_json::json!({
                "resourceIdentifier": well_formed("sn-"),
                "destinationArn": "arn:aws:s3:::lattice-logs",
                "clientToken": "   ",
            })),
            envelope: Envelope::Inflected,
            clauses: vec![Clause {
                member: "clientToken",
                quoted: Quoted::Exact("   ".to_string()),
                // SOURCE: `smithy_query(query="shape",shape="ClientToken")` -> pattern
                // `[!-~]+`, which the model leaves open at both ends: the whole-value
                // expression a refusal quotes spells out the run each open end admits.
                requirement: matching(".*[!-~]+.*"),
            }],
        },
        Row {
            case: "a VPC endpoint id whose hexadecimal is uppercase",
            method: "GET",
            path: format!(
                "/resourceendpointassociations?resourceConfigurationIdentifier={}\
                 &vpcEndpointId=vpce-0F1E2D3C4B5A69788",
                well_formed("rcfg-")
            ),
            body: None,
            envelope: Envelope::FixedPlural,
            clauses: vec![Clause {
                member: "vpcEndpointId",
                quoted: Quoted::Exact("vpce-0F1E2D3C4B5A69788".to_string()),
                // SOURCE: `smithy_query(query="shape",shape="VpcEndpointId")` -> pattern
                // `^vpce-[0-9a-f]{17}$`, anchored at both ends, so the whole-value
                // expression is the body of it.
                requirement: matching("vpce-[0-9a-f]{17}"),
            }],
        },
        Row {
            case: "a header match list one entry past the modelled maximum",
            method: "PATCH",
            path: rules_path.clone(),
            body: Some(serde_json::json!({
                "rules": [{
                    "ruleIdentifier": well_formed("rule-"),
                    "match": { "httpMatch": { "headerMatches": many_header_matches } },
                }],
            })),
            envelope: Envelope::Inflected,
            clauses: vec![Clause {
                member: "rules.1.member.match.httpMatch.headerMatches",
                quoted: Quoted::Held {
                    // The list is quoted as its ELEMENTS, each a structure printed under its
                    // shape's name — not as a count of them — up to the ceiling.
                    opens_with: "[HeaderMatch(".to_string(),
                    parts: header_parts,
                },
                // SOURCE: `smithy_query(query="shape",shape="HttpMatch")` -> `headerMatches`
                // length 1..5.
                requirement: no_longer_than(5),
            }],
        },
        Row {
            case: "a tag map one entry past the modelled maximum",
            method: "POST",
            path: "/services".to_string(),
            body: Some(serde_json::json!({ "name": "tag-service", "tags": many_tags })),
            envelope: Envelope::Inflected,
            clauses: vec![Clause {
                // The ceiling on a tag map is applied by the layer that APPLIES the tags,
                // which names its own member (SOURCE: recorded AWS behaviour).
                member: "addedTags",
                quoted: Quoted::Collection {
                    open: '{',
                    close: '}',
                    parts: tag_parts,
                },
                // SOURCE: `smithy_query(query="shape",shape="TagMap")` -> length ..200.
                requirement: no_longer_than(200),
            }],
        },
    ];

    for row in rows {
        let case = row.case;
        let answer = lattice.call(row.method, &row.path, row.body).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected 400, got {} / {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code.as_deref(),
            Some("ValidationException"),
            "case {case:?}: expected the ValidationException wire code, got {:?} / {}",
            answer.error_code,
            answer.body
        );
        assert_eq!(
            answer.body[REASON_MEMBER].as_str(),
            Some(REASON_FIELD_VALIDATION_FAILED),
            "case {case:?}: a refused member is reported with the modelled reason, got {}",
            answer.body
        );
        let fields = field_list(case, &answer);
        assert_eq!(
            fields.len(),
            row.clauses.len(),
            "case {case:?}: expected {} fieldList entries, got {fields:?}",
            row.clauses.len()
        );
        for clause in &row.clauses {
            let (_, stated) = fields
                .iter()
                .find(|(named, _)| named == clause.member)
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected a fieldList entry naming {:?}, got {fields:?}",
                        clause.member
                    )
                });
            let value = quoted_value(case, stated, clause.member, &clause.requirement);
            assert!(
                !value.contains("bytes]"),
                "case {case:?}: the clause quotes the submitted value, not a measurement of \
                 it, got {value:?}"
            );
            match &clause.quoted {
                Quoted::Exact(expected) => assert_eq!(
                    &value, expected,
                    "case {case:?}: wrong value quoted at {:?}",
                    clause.member
                ),
                Quoted::Collection { open, close, parts } => {
                    assert!(
                        value.starts_with(*open) && value.ends_with(*close),
                        "case {case:?}: a collection is quoted as the entries it holds, got \
                         {value:?}"
                    );
                    for part in parts {
                        assert!(
                            value.contains(part.as_str()),
                            "case {case:?}: the quoted collection must carry {part:?}, got \
                             {value:?}"
                        );
                    }
                }
                Quoted::Held { opens_with, parts } => {
                    assert!(
                        value.starts_with(opens_with.as_str())
                            && value.ends_with(QUOTED_VALUE_ELISION),
                        "case {case:?}: a value past the ceiling opens with {opens_with:?} and \
                         is marked where it was cut, got {value:?}"
                    );
                    for part in parts {
                        assert!(
                            value.contains(part.as_str()),
                            "case {case:?}: the quoted value must carry {part:?}, got {value:?}"
                        );
                    }
                }
            }
        }
        // The message is the envelope over exactly the clauses the field list states, so the
        // two halves of one refusal cannot describe different members.
        let clauses: Vec<String> = fields.iter().map(|(_, stated)| stated.clone()).collect();
        assert_eq!(
            message_of(case, &answer),
            format!(
                "{}{}",
                row.envelope.prefix(clauses.len()),
                clauses.join("; ")
            ),
            "case {case:?}: the message must be the envelope over {clauses:?}"
        );
    }
}

#[tokio::test]
async fn a_request_the_model_admits_carries_neither_half() {
    let lattice = Lattice::new();

    // Each row satisfies every constraint its members declare, so none of them is refused as
    // a validation error: the refusals above come from the values, not from a layer that
    // refuses every request. A well-formed identifier that names nothing is a not-found, and
    // a well-formed create succeeds.
    let answered = lattice
        .call(
            "GET",
            &format!("/targetgroups/{}", well_formed("tg-")),
            None,
        )
        .await;
    assert_eq!(
        answered.status, 404,
        "case a well-formed identifier that names nothing: expected 404, got {} / {}",
        answered.status, answered.body
    );
    assert!(
        answered.body.get("fieldList").is_none() && answered.body.get(REASON_MEMBER).is_none(),
        "case a well-formed identifier that names nothing: a refusal about no member carries \
         neither half, got {}",
        answered.body
    );

    let created = lattice
        .call(
            "POST",
            "/services",
            Some(serde_json::json!({
                "name": "admitted-service",
                "certificateArn": "arn:aws:acm::000000000000:certificate/abc-123",
                "clientToken": "admitted-token",
                "tags": { "owner": "team" },
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "case a request every constraint admits: expected 201, got {} / {}",
        created.status, created.body
    );
}
