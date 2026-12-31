// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the refusal envelope the surfaces of this service that state
//! one diagnostic per offending member answer a modelled input-constraint violation in — the
//! ORGANIZATIONAL, PREFERENCE, agent-profile CONTEXT, recommendation GENERATION and
//! recommendation ITEMS surfaces.
//!
//! The rule pinned here, over a TABLE of inputs rather than one recorded request: a request
//! to one of those operations that breaks a modelled input constraint is refused `400
//! ValidationException` whose `@required` `Message` is the class sentence `One or more
//! fields failed validation`, whose `Reason` is the modelled `FIELD_VALIDATION_FAILED`, and
//! whose `Fields` carries one entry per offending member — its `Name` the PATH from the
//! input member the value arrived in down to the member that broke the rule (the input
//! member as the model declares it, then each step into the value: a list element's position
//! and the collection step, then the element's own member) and its `Message` the diagnostic
//! of the constraint class that member broke (an unsatisfied `@pattern`, either `@length`
//! bound, either `@range` bound, a value outside an enumerated type's set, and a `@required`
//! member the request does not carry).
//!
//! A value that IS an element of a collection has no member of its own below it, so the
//! finding names the COLLECTION MEMBER the request carried and states that the member does
//! not admit the value.
//!
//! Every request goes through the real `MultiServiceRouter`, so the boundary walk
//! (deserialize, then constraint validation) is exercised exactly as it is in production —
//! which is where these refusals are raised, every one of these operations still being
//! scaffolded.
//!
//! The REST of this service words a refusal as the rule that was broken, so the last test
//! here pins that split: a surface outside this plane keeps its own envelope.

use serde_json::{json, Value};

use super::workload_harness::{encode_path_segment, Answer, Client, SIGNED_REGION};

/// The wire error code every refusal in this file must carry.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The `Message` the whole plane states, whatever the operation and whatever the class.
const CLASS_SENTENCE: &str = "One or more fields failed validation";

/// The modelled classification the whole plane states.
const REASON: &str = "FIELD_VALIDATION_FAILED";

/// The per-class diagnostics, as the recorded refusals of this plane word them.
const FORMAT: &str = "Value does not match the required format";
const TOO_SHORT: &str = "Value is too short";
const TOO_LONG: &str = "Value is too long";
const NOT_PERMITTED: &str = "Value is not a permitted value";
const REQUIRED: &str = "Field is required";
const BELOW_MINIMUM: &str = "Value is below the minimum";
const ABOVE_MAXIMUM: &str = "Value is above the maximum";
const INVALID_VALUE: &str = "Value is invalid";

/// A well-formed `AgentRecommendationArn` for this harness's signing Region that names no
/// recommendation (`^arn:aws([a-z0-9-]+)?:wellarchitected:[a-z0-9-]{6,64}:\d{12}:agent-recommendation/<uuid>$`,
/// `smithy_query(query="operation", operation="ListAgentRecommendationItems")`): a page size
/// is judged before the path's resource is resolved, so a row about the page size needs no
/// recommendation of its own.
fn recommendation_arn() -> String {
    format!(
        "arn:aws:wellarchitected:{SIGNED_REGION}:123456789012:agent-recommendation/\
         0123abcd-4567-89ef-0123-456789abcdef"
    )
}

/// A `UUID`-shaped report id (`^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$`,
/// `smithy_query(query="operation", operation="GetAgentOrganizationalReport")`), so a
/// request aimed at a path carrying a `reportId` label is refused for the member under test
/// and not for its URI.
const REPORT_ID: &str = "0123abcd-4567-89ef-0123-456789abcdef";

/// One row of a refusal table: the case name, the HTTP method, the URI, the request body,
/// and the member the refusal must name.
type MemberCase = (
    &'static str,
    &'static str,
    String,
    Option<Value>,
    &'static str,
);

/// [`MemberCase`] plus the diagnostic the refusal must state for that member, for a table
/// whose rows span more than one constraint class.
type DiagnosticCase = (
    &'static str,
    &'static str,
    String,
    Option<Value>,
    &'static str,
    &'static str,
);

/// A well-formed `AgentProfileArn` for this harness's signing Region, so the accepted rows
/// below are accepted for the ARN they carry rather than refused for it.
fn profile_arn(name: &str) -> String {
    format!("arn:aws:wellarchitected:{SIGNED_REGION}:123456789012:agent-profile/{name}")
}

/// Assert the whole envelope of one refusal: the status, the wire code, the class sentence,
/// the classification and the exact `Fields` list.
fn assert_field_diagnostics(case: &str, answer: &Answer, fields: &Value) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {answer:?}"
    );
    assert_eq!(
        answer.error_code, VALIDATION_EXCEPTION,
        "case {case:?}: expected the error code {VALIDATION_EXCEPTION}, got {answer:?}"
    );
    assert_eq!(
        answer.body.get("Message").and_then(Value::as_str),
        Some(CLASS_SENTENCE),
        "case {case:?}: Message must be the class sentence, got {answer:?}"
    );
    assert_eq!(
        answer.body.get("Reason").and_then(Value::as_str),
        Some(REASON),
        "case {case:?}: a per-member diagnostic is a field validation, got {answer:?}"
    );
    assert_eq!(
        answer.body.get("Fields"),
        Some(fields),
        "case {case:?}: Fields must name the member and its diagnostic, got {answer:?}"
    );
}

/// One row: the member whose constraint the request breaks, and the diagnostic its class
/// states.
fn one_field(name: &str, diagnostic: &str) -> Value {
    json!([{ "Name": name, "Message": diagnostic }])
}

/// A member whose value does not satisfy its `@pattern` is refused naming that member with
/// the format diagnostic.
///
/// Rows differ along the operation, along the member (`profileArn`, `reportId`,
/// `bucketArn`, `nextToken`, `name`), along where the value is bound (a path label, the
/// query string, the body) and along the FORM the malformed value takes — a value of a
/// different shape entirely, one of the right shape with a wrong segment, one with a
/// character the expression bars, and the empty value.
#[tokio::test]
async fn a_value_outside_a_members_pattern_is_refused_with_the_format_diagnostic() {
    let client = Client::new();

    // Each row is (case, method, uri, body, member). The patterns are the model's
    // (`smithy_query(query="operation", operation="UpdateAgentOrganizationalProfile,
    // GetAgentOrganizationalReport,DeleteAgentOrganizationalReport,
    // SendAgentOrganizationalReportDataToS3,ListAgentOrganizationalReports,
    // CreateAgentOrganizationalProfile")`).
    let rows: Vec<MemberCase> = vec![
        (
            "profileArn/not-an-arn",
            "PUT",
            "/api/v1/agent-organizational-profiles/not-an-arn".to_string(),
            Some(json!({})),
            "profileArn",
        ),
        (
            "profileArn/another-service",
            "PUT",
            format!(
                "/api/v1/agent-organizational-profiles/{}",
                encode_path_segment("arn:aws:s3:::a-bucket")
            ),
            Some(json!({})),
            "profileArn",
        ),
        (
            "profileArn/right-shape-wrong-resource",
            "PUT",
            format!(
                "/api/v1/agent-organizational-profiles/{}",
                encode_path_segment(
                    "arn:aws:wellarchitected:us-west-2:123456789012:workload/abc"
                )
            ),
            Some(json!({})),
            "profileArn",
        ),
        (
            "reportId/not-a-uuid",
            "GET",
            "/api/v1/agent-organizational-reports/not-a-uuid".to_string(),
            None,
            "reportId",
        ),
        (
            "reportId/uppercase-hex",
            "GET",
            "/api/v1/agent-organizational-reports/0123ABCD-4567-89EF-0123-456789ABCDEF"
                .to_string(),
            None,
            "reportId",
        ),
        (
            "reportId/one-digit-short",
            "DELETE",
            "/api/v1/agent-organizational-reports/0123abcd-4567-89ef-0123-456789abcde"
                .to_string(),
            None,
            "reportId",
        ),
        (
            "reportId/braced-uuid",
            "DELETE",
            format!(
                "/api/v1/agent-organizational-reports/{}",
                encode_path_segment(&format!("{{{REPORT_ID}}}"))
            ),
            None,
            "reportId",
        ),
        (
            // A member the issue did not cite, on an operation it did not cite: the rule is
            // the plane's, not the cited operations'.
            "bucketArn/not-an-s3-arn",
            "POST",
            format!("/api/v1/agent-organizational-reports/{REPORT_ID}/send-to-s3"),
            Some(json!({
                "format": "CSV",
                "bucketArn": "not-an-arn",
                "objectKey": "reports/report.csv",
            })),
            "bucketArn",
        ),
        (
            "nextToken/character-the-pattern-bars",
            "GET",
            "/api/v1/agent-organizational-reports?nextToken=has%20a%20space".to_string(),
            None,
            "nextToken",
        ),
        (
            "name/character-the-pattern-bars",
            "POST",
            "/api/v1/agent-organizational-profiles".to_string(),
            Some(json!({ "name": "a name with spaces", "pillars": ["SECURITY"] })),
            "name",
        ),
    ];

    for (case, method, uri, body, member) in rows {
        let answer = client.send(method, &uri, body).await;
        assert_field_diagnostics(case, &answer, &one_field(member, FORMAT));
    }
}

/// A value outside either `@length` bound of its member is refused naming that member with
/// the matching length diagnostic, whether the bound counts a STRING's characters or a
/// LIST's entries.
///
/// Rows differ along the operation, the member, the bound that was broken, how far past it
/// the value is, and whether the bounded value is a string or a collection. Each published
/// bound is also exercised ON the bound, where the value must not be refused.
#[tokio::test]
async fn a_value_outside_a_members_length_is_refused_with_the_length_diagnostic() {
    let client = Client::new();

    // Bounds from the model (`smithy_query(query="operation",
    // operation="CreateAgentOrganizationalReport,PutAgentPreferences,
    // CreateAgentOrganizationalProfile,SendAgentOrganizationalReportDataToS3")`):
    // CreateAgentOrganizationalReport label @length(1..500),
    // PutAgentPreferences preferences @length(1..50),
    // CreateAgentOrganizationalProfile name @length(3..128),
    // SendAgentOrganizationalReportDataToS3 objectKey @length(1..1024).
    // `PreferenceUpdate` requires `key` (a `PreferenceKey`) and `state` (a
    // `PreferenceState`): `smithy_query(query="shape", shape="PreferenceUpdate")`.
    let one_preference = json!({ "key": "ORG_INTEGRATION", "state": "ENABLED" });
    let preferences =
        |count: usize| -> Value { Value::Array(vec![one_preference.clone(); count]) };

    let rows: Vec<DiagnosticCase> = vec![
        (
            "label/empty",
            "POST",
            "/api/v1/agent-organizational-reports".to_string(),
            Some(json!({ "label": "" })),
            "label",
            TOO_SHORT,
        ),
        (
            "label/one-past-the-maximum",
            "POST",
            "/api/v1/agent-organizational-reports".to_string(),
            Some(json!({ "label": "l".repeat(501) })),
            "label",
            TOO_LONG,
        ),
        (
            "label/far-past-the-maximum",
            "POST",
            "/api/v1/agent-organizational-reports".to_string(),
            Some(json!({ "label": "l".repeat(5_000) })),
            "label",
            TOO_LONG,
        ),
        (
            "preferences/empty-list",
            "PUT",
            "/api/v1/agent-preferences".to_string(),
            Some(json!({ "preferences": [] })),
            "preferences",
            TOO_SHORT,
        ),
        (
            "preferences/one-past-the-maximum",
            "PUT",
            "/api/v1/agent-preferences".to_string(),
            Some(json!({ "preferences": preferences(51) })),
            "preferences",
            TOO_LONG,
        ),
        (
            "objectKey/empty",
            "POST",
            format!("/api/v1/agent-organizational-reports/{REPORT_ID}/send-to-s3"),
            Some(json!({
                "format": "CSV",
                "bucketArn": "arn:aws:s3:::a-bucket",
                "objectKey": "",
            })),
            "objectKey",
            TOO_SHORT,
        ),
    ];

    for (case, method, uri, body, member, diagnostic) in rows {
        let answer = client.send(method, &uri, body).await;
        assert_field_diagnostics(case, &answer, &one_field(member, diagnostic));
    }

    // ON each published bound the value is not refused: the boundary lets it through to the
    // handler, which answers whatever that operation answers — the 501 channel for one still
    // scaffolded, its own success or refusal for one that is implemented. What matters here
    // is that the answer is not this plane's field-validation refusal.
    for (case, method, uri, body) in [
        (
            "label/at-the-minimum",
            "POST",
            "/api/v1/agent-organizational-reports".to_string(),
            Some(json!({ "label": "l" })),
        ),
        (
            "label/at-the-maximum",
            "POST",
            "/api/v1/agent-organizational-reports".to_string(),
            Some(json!({ "label": "l".repeat(500) })),
        ),
        (
            "preferences/at-the-minimum",
            "PUT",
            "/api/v1/agent-preferences".to_string(),
            Some(json!({ "preferences": preferences(1) })),
        ),
        (
            "preferences/at-the-maximum",
            "PUT",
            "/api/v1/agent-preferences".to_string(),
            Some(json!({ "preferences": preferences(50) })),
        ),
    ] {
        let answer = client.send(method, &uri, body).await;
        assert_ne!(
            answer.error_code, "ValidationException",
            "case {case:?}: a value on the published bound must reach the handler, got {answer:?}"
        );
    }
}

/// A value outside the set an enumerated member's type publishes is refused naming that
/// member with the not-permitted diagnostic, whether the value reaches the service in the
/// query string or in the body.
///
/// Rows differ along the operation, the binding (query string, body, a member of a body
/// list's element), and the form the unpublished value takes — a token of another
/// vocabulary, a published value in the wrong case, and a value the SIBLING type publishes
/// and this one does not.
#[tokio::test]
async fn a_value_outside_an_enum_is_refused_with_the_not_permitted_diagnostic() {
    let client = Client::new();

    // `format` targets `OrganizationalReportFormat`
    // (`smithy_query(query="shape", shape="OrganizationalReportFormat")`), bound to the
    // query string on GetAgentOrganizationalReportData and to the body on
    // SendAgentOrganizationalReportDataToS3; `state` targets `OrganizationalReportState` on
    // the list read.
    let rows: Vec<MemberCase> = vec![
        (
            "format/not-a-format",
            "GET",
            format!("/api/v1/agent-organizational-reports/{REPORT_ID}/data?format=NOT_A_FORMAT"),
            None,
            "format",
        ),
        (
            "format/lowercased",
            "GET",
            format!("/api/v1/agent-organizational-reports/{REPORT_ID}/data?format=csv"),
            None,
            "format",
        ),
        (
            "format/in-the-body",
            "POST",
            format!("/api/v1/agent-organizational-reports/{REPORT_ID}/send-to-s3"),
            Some(json!({
                "format": "NOT_A_FORMAT",
                "bucketArn": "arn:aws:s3:::a-bucket",
                "objectKey": "reports/report.csv",
            })),
            "format",
        ),
        (
            // Inside a body LIST's element: the finding names the PATH to the member that
            // broke the rule — the list member, the element's position, the collection step,
            // then the element's member — so a caller is told which of the updates to fix and
            // which half of it.
            "key/not-a-preference-key",
            "PUT",
            "/api/v1/agent-preferences".to_string(),
            Some(json!({ "preferences": [{ "key": "NOT_A_KEY", "state": "ENABLED" }] })),
            "preferences.1.member.key",
        ),
        (
            // `FAILED` is a `PreferenceStatus` a read reports and NOT a `PreferenceState` a
            // write may ask for (`smithy_query(query="shape", shape="PreferenceState")`).
            "state/an-observed-only-state",
            "PUT",
            "/api/v1/agent-preferences".to_string(),
            Some(json!({ "preferences": [{ "key": "ORG_INTEGRATION", "state": "FAILED" }] })),
            "preferences.1.member.state",
        ),
        (
            // The SECOND element of the list: the position is what tells two offending
            // elements apart, so a well-formed first element does not move the finding.
            "key/not-a-preference-key-in-the-second-element",
            "PUT",
            "/api/v1/agent-preferences".to_string(),
            Some(json!({
                "preferences": [
                    { "key": "ORG_INTEGRATION", "state": "ENABLED" },
                    { "key": "NOT_A_KEY", "state": "ENABLED" },
                ],
            })),
            "preferences.2.member.key",
        ),
        (
            "state/not-a-state",
            "GET",
            "/api/v1/agent-organizational-reports?state=NOT_A_STATE".to_string(),
            None,
            "state",
        ),
    ];

    for (case, method, uri, body, member) in rows {
        let answer = client.send(method, &uri, body).await;
        assert_field_diagnostics(case, &answer, &one_field(member, NOT_PERMITTED));
    }
}

/// A member the shape REQUIRES and the request does not carry is refused naming that member
/// with the required diagnostic — the same envelope a value that broke a rule is refused in,
/// because on this plane every finding is a field finding.
///
/// Rows differ along the operation, along which required member is absent — a bounded list,
/// a patterned string, an enumerated list and an enumerated query parameter — and along
/// where that member binds; the last case omits two required members at once.
#[tokio::test]
async fn an_absent_required_member_is_refused_with_the_required_diagnostic() {
    let client = Client::new();

    for (case, method, uri, body, member) in [
        (
            // Bound to the QUERY string rather than to the body: the framework's route
            // lookup withholds this route from a request that leaves the member out, so the
            // operation is resolved from its method and path and the absent member is
            // refused here.
            "format/omitted-from-the-query",
            "GET",
            format!("/api/v1/agent-organizational-reports/{REPORT_ID}/data"),
            None,
            "format",
        ),
        (
            "preferences/omitted-from-the-body",
            "PUT",
            "/api/v1/agent-preferences".to_string(),
            Some(json!({})),
            "preferences",
        ),
        (
            "name/omitted-from-the-body",
            "POST",
            "/api/v1/agent-organizational-profiles".to_string(),
            Some(json!({ "pillars": ["SECURITY"] })),
            "name",
        ),
        (
            "pillars/omitted-from-the-body",
            "POST",
            "/api/v1/agent-organizational-profiles".to_string(),
            Some(json!({ "name": "an-organizational-profile" })),
            "pillars",
        ),
    ] {
        let answer = client.send(method, &uri, body).await;
        let fields = answer.body.get("Fields").cloned().unwrap_or(Value::Null);
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {answer:?}"
        );
        assert_eq!(
            answer.body.get("Message").and_then(Value::as_str),
            Some(CLASS_SENTENCE),
            "case {case:?}: Message must be the class sentence, got {answer:?}"
        );
        assert_eq!(
            answer.body.get("Reason").and_then(Value::as_str),
            Some(REASON),
            "case {case:?}: an absent member is a field validation here, got {answer:?}"
        );
        assert_eq!(
            fields,
            one_field(member, REQUIRED),
            "case {case:?}: Fields must name the absent member, got {answer:?}"
        );
    }

    // A request that omits BOTH required members of the create is refused about one of
    // them — the layer that reads a request stops at the first property it cannot find —
    // and never about a member the caller did send.
    let answer = client
        .send("POST", "/api/v1/agent-organizational-profiles", Some(json!({})))
        .await;
    let names: Vec<String> = answer
        .body
        .get("Fields")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|field| {
            field
                .get("Name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    assert_eq!(
        answer.status, 400,
        "case \"both-omitted\": expected HTTP 400, got {answer:?}"
    );
    assert!(
        names.iter().all(|name| name == "name" || name == "pillars"),
        "case \"both-omitted\": only the omitted members may be named, got {names:?}"
    );
    assert!(
        !names.is_empty(),
        "case \"both-omitted\": the refusal must name the member to fix, got {answer:?}"
    );
}

/// `Fields` carries ONE entry per offending POSITION: a rule broken by two elements of one
/// list is two findings, because a `Fields` entry tells the caller which input to fix and
/// two elements are two inputs.
///
/// Rows differ along how the repetition arises — the same rule broken by several elements of
/// one list, two members of one element each broken once, and two different members of one
/// request each broken once.
#[tokio::test]
async fn fields_carries_one_entry_per_offending_position() {
    let client = Client::new();

    // Several elements of ONE list break the same rule: one entry per element, naming the
    // position it was sent at, in the order the walk found them.
    for (case, count) in [("two-bad-elements", 2usize), ("five-bad-elements", 5)] {
        let bad = Value::Array(vec![
            json!({ "key": "NOT_A_KEY", "state": "ENABLED" });
            count
        ]);
        let answer = client
            .send("PUT", "/api/v1/agent-preferences", Some(json!({ "preferences": bad })))
            .await;
        let expected = Value::Array(
            (1..=count)
                .map(|position| {
                    json!({
                        "Name": format!("preferences.{position}.member.key"),
                        "Message": NOT_PERMITTED,
                    })
                })
                .collect(),
        );
        assert_field_diagnostics(case, &answer, &expected);
    }

    // Two members of ONE element each break a rule: one entry each, naming the member inside
    // that element, so a caller is told which half of the update to fix.
    let answer = client
        .send(
            "PUT",
            "/api/v1/agent-preferences",
            Some(json!({
                "preferences": [{ "key": "NOT_A_KEY", "state": "NOT_A_STATE" }],
            })),
        )
        .await;
    assert_field_diagnostics(
        "both-members-of-one-element",
        &answer,
        &json!([
            { "Name": "preferences.1.member.key", "Message": NOT_PERMITTED },
            { "Name": "preferences.1.member.state", "Message": NOT_PERMITTED },
        ]),
    );

    // Two DIFFERENT members of one request each break a rule: one entry each, in the order
    // the walk found them.
    let answer = client
        .send(
            "POST",
            &format!("/api/v1/agent-organizational-reports/{REPORT_ID}/send-to-s3"),
            Some(json!({
                "format": "NOT_A_FORMAT",
                "bucketArn": "not-an-arn",
                "objectKey": "reports/report.csv",
            })),
        )
        .await;
    let named: Vec<&str> = answer
        .body
        .get("Fields")
        .and_then(Value::as_array)
        .map(|fields| {
            fields
                .iter()
                .filter_map(|field| field.get("Name").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default();
    let mut sorted = named.clone();
    sorted.sort_unstable();
    assert_eq!(
        sorted,
        vec!["bucketArn", "format"],
        "case \"two-members\": each offending member must be reported once, got {answer:?}"
    );
}

/// A request this plane can serve is NOT refused: the refusals above are about the values,
/// not about the requests. A request that satisfies every modelled constraint reaches the
/// handler, which answers whatever that operation answers — the 501 channel for one still
/// scaffolded, its own success or resource refusal for one that is implemented.
#[tokio::test]
async fn a_request_that_satisfies_every_constraint_reaches_the_handler() {
    let client = Client::new();

    for (case, method, uri, body) in [
        (
            "UpdateAgentOrganizationalProfile",
            "PUT",
            format!(
                "/api/v1/agent-organizational-profiles/{}",
                encode_path_segment(&profile_arn("an-organizational-profile"))
            ),
            Some(json!({ "displayName": "An organizational profile" })),
        ),
        (
            "GetAgentOrganizationalReport",
            "GET",
            format!("/api/v1/agent-organizational-reports/{REPORT_ID}"),
            None,
        ),
        (
            "DeleteAgentOrganizationalReport",
            "DELETE",
            format!("/api/v1/agent-organizational-reports/{REPORT_ID}"),
            None,
        ),
        (
            "GetAgentOrganizationalReportData",
            "GET",
            format!("/api/v1/agent-organizational-reports/{REPORT_ID}/data?format=CSV"),
            None,
        ),
        (
            "GetAgentPreferences",
            "GET",
            "/api/v1/agent-preferences".to_string(),
            None,
        ),
        (
            "ListAgentOrganizationalReports",
            "GET",
            "/api/v1/agent-organizational-reports?maxResults=10".to_string(),
            None,
        ),
    ] {
        let answer = client.send(method, &uri, body).await;
        assert_ne!(
            answer.error_code, "ValidationException",
            "case {case:?}: a well-formed request must reach the handler, got {answer:?}"
        );
    }
}

/// A value outside a member's numeric `@range` is refused naming that member with the
/// diagnostic for the bound it broke.
///
/// Rows differ along which bound was broken and how far past it the value is. Each published
/// bound is also exercised ON the bound, where the value must not be refused.
#[tokio::test]
async fn a_value_outside_a_members_range_is_refused_with_the_bound_diagnostic() {
    let client = Client::new();

    // `ListAgentRecommendationItems$maxResults` is `@range(min: 1, max: 1000)`
    // (`smithy_query(query="operation", operation="ListAgentRecommendationItems")`). The page
    // size is measured before the ARN in the path is resolved, so these rows need no
    // recommendation of their own.
    let items = format!(
        "/api/v1/agent-recommendations/{}/items",
        encode_path_segment(&recommendation_arn())
    );
    let rows: Vec<DiagnosticCase> = vec![
        (
            "maxResults/one-below-the-minimum",
            "GET",
            format!("{items}?maxResults=0"),
            None,
            "maxResults",
            BELOW_MINIMUM,
        ),
        (
            "maxResults/far-below-the-minimum",
            "GET",
            format!("{items}?maxResults=-250"),
            None,
            "maxResults",
            BELOW_MINIMUM,
        ),
        (
            "maxResults/one-past-the-maximum",
            "GET",
            format!("{items}?maxResults=1001"),
            None,
            "maxResults",
            ABOVE_MAXIMUM,
        ),
        (
            "maxResults/far-past-the-maximum",
            "GET",
            format!("{items}?maxResults=20000"),
            None,
            "maxResults",
            ABOVE_MAXIMUM,
        ),
    ];

    for (case, method, uri, body, member, diagnostic) in rows {
        let answer = client.send(method, &uri, body).await;
        assert_field_diagnostics(case, &answer, &one_field(member, diagnostic));
    }

    // ON each published bound the page size is not refused at all: what the read then answers
    // is its own suite's to pin — the ARN above names no recommendation, which is a 404.
    for (case, asked) in [("at-the-minimum", 1), ("at-the-maximum", 1_000)] {
        let answer = client
            .send("GET", &format!("{items}?maxResults={asked}"), None)
            .await;
        assert_ne!(
            answer.error_code, VALIDATION_EXCEPTION,
            "case {case:?}: a page size on the published bound must reach the handler, got \
             {answer:?}"
        );
    }
}

/// A value a COLLECTION carries that the collection's elements do not admit is refused naming
/// the COLLECTION MEMBER — the element has no member of its own for a caller to fix — with
/// the diagnostic for a value the member does not admit.
///
/// Rows differ along the form the unadmitted value takes (a token of no vocabulary, a
/// published member lowercased, a value of a sibling type), along WHICH element of the list
/// carries it, and along how many of them do: a finding names the member once however many
/// elements broke the rule. The published values are also sent, where they must not be
/// refused.
#[tokio::test]
async fn a_value_a_collection_carries_is_refused_naming_the_collection() {
    let client = Client::new();

    // `StartAgentRecommendationGeneration$scope` targets `Scope`, whose `pillars` is a
    // `@length(1, 5)` `@uniqueItems` list of `Pillar` — `COST_OPTIMIZATION`, `SECURITY`,
    // `RESILIENCE`, `PERFORMANCE`, `OPERATIONAL_EXCELLENCE` — and `types` is a `@required`
    // `@length(1, 2)` list of `RecommendationType` (`smithy_query(query="operation",
    // operation="StartAgentRecommendationGeneration")`, `smithy_query(query="shape",
    // shape="Scope,Pillar,RecommendationType")`). Every row carries a `types` the model
    // admits, so only the pillar rule is broken.
    let generations = format!(
        "/api/v1/agent-profiles/{}/generations",
        encode_path_segment(&profile_arn("scoped-generation"))
    );
    let scoped = |pillars: Value| -> Option<Value> {
        Some(json!({ "types": ["ARCHITECTURE"], "scope": { "pillars": pillars } }))
    };

    let rows: Vec<MemberCase> = vec![
        (
            "pillars/a-token-of-no-vocabulary",
            "POST",
            generations.clone(),
            scoped(json!(["SUSTAINABILITY"])),
            "scope.pillars",
        ),
        (
            "pillars/a-published-member-lowercased",
            "POST",
            generations.clone(),
            scoped(json!(["security"])),
            "scope.pillars",
        ),
        (
            "pillars/a-value-of-a-sibling-type",
            "POST",
            generations.clone(),
            scoped(json!(["ARCHITECTURE"])),
            "scope.pillars",
        ),
        (
            "pillars/the-second-element",
            "POST",
            generations.clone(),
            scoped(json!(["SECURITY", "SUSTAINABILITY"])),
            "scope.pillars",
        ),
        (
            "pillars/two-unadmitted-elements",
            "POST",
            generations.clone(),
            scoped(json!(["SUSTAINABILITY", "GOVERNANCE"])),
            "scope.pillars",
        ),
    ];

    for (case, method, uri, body, member) in rows {
        let answer = client.send(method, &uri, body).await;
        assert_field_diagnostics(case, &answer, &one_field(member, INVALID_VALUE));
    }

    // Every pillar the type publishes is admitted, so the refusals above are about the value:
    // what the request then answers is the generation surface's own, the profile above naming
    // no stored profile.
    for pillar in [
        "COST_OPTIMIZATION",
        "SECURITY",
        "RESILIENCE",
        "PERFORMANCE",
        "OPERATIONAL_EXCELLENCE",
    ] {
        let answer = client
            .send("POST", &generations, scoped(json!([pillar])))
            .await;
        assert_ne!(
            answer.error_code, VALIDATION_EXCEPTION,
            "case {pillar:?}: a published pillar must reach the handler, got {answer:?}"
        );
    }
}

/// The rest of this service keeps its own refusal envelope: a surface OUTSIDE this plane
/// states the rule that was broken, tagged with the failure class, and reports no per-member
/// diagnostic — so the form a refusal carries follows the surface that answers it.
#[tokio::test]
async fn a_surface_outside_this_plane_keeps_its_own_envelope() {
    let client = Client::new();

    // `profileArn` carries the SAME `@pattern` on the policy surface as on the
    // organizational one (`smithy_query(query="operation",
    // operation="GetAgentProfilePolicy")`), so the two rows differ only in the surface.
    for (case, method, uri) in [
        (
            "GetAgentProfilePolicy",
            "GET",
            "/api/v1/agent-profiles/not-an-arn/policy",
        ),
        (
            "DeleteAgentProfilePolicy",
            "DELETE",
            "/api/v1/agent-profiles/not-an-arn/policy",
        ),
    ] {
        let answer = client.send(method, uri, None).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {answer:?}"
        );
        assert_eq!(
            answer.error_code, VALIDATION_EXCEPTION,
            "case {case:?}: expected the error code {VALIDATION_EXCEPTION}, got {answer:?}"
        );
        let message = answer
            .body
            .get("Message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert!(
            message.starts_with("[Validation] "),
            "case {case:?}: this surface opens its message with the failure-class tag, got \
             {answer:?}"
        );
        assert_ne!(
            message, CLASS_SENTENCE,
            "case {case:?}: this surface does not state the plane's class sentence, got \
             {answer:?}"
        );
        assert_eq!(
            answer.body.get("Fields"),
            None,
            "case {case:?}: this surface reports no per-member diagnostic, got {answer:?}"
        );
    }
}
