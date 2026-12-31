// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for WHAT THIS SERVICE DECIDES BEFORE IT RESOLVES ANYTHING, and for
//! how each surface words a resource it could not resolve.
//!
//! The rules pinned here, each over a TABLE of inputs rather than one request:
//!
//! 1. A fault in a FIELD of the request is answered before the resources the request names
//!    are looked up. The agent write surfaces carry prose members whose `@pattern` forbids a
//!    `${name:` variable reference with a negative look-ahead — an expression the boundary
//!    validator's engine cannot compile, so the handler holds the value to it — and a
//!    request that breaks one is refused `400 ValidationException` naming that member even
//!    when the profile it names is not stored, with nothing recorded. The same request
//!    carrying a value the expression admits reaches the lookup. Which ENVELOPE the refusal
//!    carries follows the surface: the context surface states one diagnostic per offending
//!    member — naming a value inside a COLLECTION by the collection member the request
//!    carried, and one inside a structure below a collection by its whole path — while the
//!    goal and profile surfaces state the rule that was broken.
//! 2. Each surface words a resource it could not resolve ITS OWN way: the CONTEXT surface
//!    reports a missing agent profile with the fixed sentence `Profile not found` under the
//!    `ResourceType` `Profile`, and the GENERATION surface with the fixed sentence `Profile
//!    for the generation is missing` under `PROFILE`, naming the profile by the three
//!    fields of its ARN that identify it (`<region>:<account>:<name>`).
//! 3. A request whose PATH is longer than the front door serves is refused `414` with the
//!    fixed sentence `Request URI too long`, before the route it addresses is resolved —
//!    whatever that route would have answered. A path inside the ceiling is served as it
//!    always was, so the ceiling is a BOUND rather than a rule about long identifiers.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production. The HTTP client is `super::workload_harness`'s; the profile a context or a
//! generation hangs off is minted by `super::agent_goals`'s create.

use serde_json::{json, Value};

use super::agent_contexts::{
    assert_context_profile_missing, create_context, CONTEXT_PROFILE_NOT_FOUND_MESSAGE,
};
use super::agent_goals::{absent_profile_arn, profile_arn_of};
use super::workload_harness::{encode_path_segment, Answer, Client, SIGNED_REGION};

/// The only value the `ContextType` enum publishes
/// (`smithy_query(query="shape", shape="ContextType")`).
const CONTEXT_TYPE: &str = "APPLICATION";

/// The `Message` a refusal stated as one diagnostic per offending member carries: the CLASS
/// of the failure, with nothing from the request in it.
const FIELDS_FAILED: &str = "One or more fields failed validation";

/// The classification such a refusal carries
/// (`smithy_query(query="shape", shape="ValidationExceptionReason")`).
const FIELD_VALIDATION_FAILED: &str = "FIELD_VALIDATION_FAILED";

/// The diagnostic a member whose value is outside its `@pattern` carries.
const FORMAT: &str = "Value does not match the required format";

/// The diagnostic a member one of whose COLLECTION's values it does not admit carries: the
/// finding names the member the request carried, so it states neither the element's position
/// nor its class.
const INVALID_VALUE: &str = "Value is invalid";

/// A fragment the prose members' `@pattern` forbids wherever it appears: the `${name:`
/// variable reference the negative look-ahead excludes
/// (`^(?:(?!\$\{[a-zA-Z]+:)[\P{C}…])*$`, `smithy_query(query="shape",
/// shape="ContextContent")`).
const FORBIDDEN_REFERENCE: &str = "${aws:username}";

/// A character outside the Unicode `Other` category the same expressions also exclude: a
/// control character, which `\P{C}` does not admit.
const CONTROL_CHARACTER: char = '\u{7}';

/// How many contexts the store holds, across every profile: what a refused create must leave
/// untouched.
fn stored_contexts(client: &Client) -> usize {
    let state = client.store();
    let store = state.lock();
    store
        .agent_contexts
        .values()
        .map(std::collections::BTreeMap::len)
        .sum()
}

/// A `CreateAgentContext` body whose `title` and `content` are as given.
fn body_with(title: &str, content: Value) -> Value {
    json!({ "title": title, "contextType": CONTEXT_TYPE, "content": content })
}

/// The `Fields` entries an answer carries, as `(Name, Message)` pairs.
fn fields_of(answer: &Answer) -> Vec<(String, String)> {
    answer
        .body
        .get("Fields")
        .and_then(Value::as_array)
        .map(|fields| {
            fields
                .iter()
                .map(|field| {
                    (
                        field
                            .get("Name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        field
                            .get("Message")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Rule 1. The rows differ along WHICH member carries the value, which of the two published
/// expressions that member declares (the single-line one on `title`, the one that also
/// admits the two line breaks on the members of `content`), WHERE in the value the forbidden
/// fragment sits, and WHICH class of character the expression excludes — and every row is
/// sent against a `profileArn` that names no stored profile, so a refusal that named the
/// profile instead of the field would be visible.
#[tokio::test]
async fn a_field_outside_its_pattern_is_refused_before_the_profile_is_resolved() {
    let client = Client::new();
    let absent = absent_profile_arn("no-profile-for-the-field-rows");

    // (case, the member the refusal must name, the diagnostic it must carry, the body)
    let refused: Vec<(&str, &str, &str, Value)> = vec![
        (
            "a variable reference in the title",
            "title",
            FORMAT,
            body_with(
                &format!("plan for {FORBIDDEN_REFERENCE}"),
                json!({ "regions": [SIGNED_REGION] }),
            ),
        ),
        (
            "a title that is only the reference",
            "title",
            FORMAT,
            body_with(FORBIDDEN_REFERENCE, json!({})),
        ),
        (
            "a line break in the title, which its own expression does not admit",
            "title",
            FORMAT,
            body_with("first line\nsecond line", json!({})),
        ),
        (
            "a control character in the title",
            "title",
            FORMAT,
            body_with(&format!("plan{CONTROL_CHARACTER}"), json!({})),
        ),
        (
            "a variable reference in the application overview",
            "content.applicationOverview",
            FORMAT,
            body_with(
                "a title",
                json!({ "applicationOverview": format!("runs as {FORBIDDEN_REFERENCE}") }),
            ),
        ),
        (
            "a variable reference opening the industry",
            "content.industry",
            FORMAT,
            body_with(
                "a title",
                json!({ "industry": format!("{FORBIDDEN_REFERENCE} retail") }),
            ),
        ),
        (
            "a control character in the architecture overview",
            "content.architectureOverview",
            FORMAT,
            body_with(
                "a title",
                json!({ "architectureOverview": format!("tier one{CONTROL_CHARACTER}tier two") }),
            ),
        ),
        (
            "a variable reference in the additional context",
            "content.additionalContext",
            FORMAT,
            body_with(
                "a title",
                json!({ "additionalContext": format!("see {FORBIDDEN_REFERENCE}") }),
            ),
        ),
        // A value inside a COLLECTION is reported against the collection member the request
        // carried, with the diagnostic for a value that member does not admit: a scalar
        // element has no member of its own to name.
        (
            "a control character in a free-text service name",
            "content.awsServices",
            INVALID_VALUE,
            body_with(
                "a title",
                json!({ "awsServices": [format!("Amazon{CONTROL_CHARACTER}S3")] }),
            ),
        ),
        (
            "a control character in the second resource type",
            "content.resourceTypes",
            INVALID_VALUE,
            body_with(
                "a title",
                json!({
                    "resourceTypes": [
                        "AWS::S3::Bucket".to_string(),
                        format!("AWS::EC2::{CONTROL_CHARACTER}Instance"),
                    ],
                }),
            ),
        ),
        // A member of a STRUCTURE inside a collection is a member a caller can name on its
        // own, so it keeps its whole path and its own class diagnostic.
        (
            "a variable reference in a resource tag key",
            "content.resourceTags.1.member.key",
            FORMAT,
            body_with(
                "a title",
                json!({ "resourceTags": [{ "key": FORBIDDEN_REFERENCE, "value": "web" }] }),
            ),
        ),
        (
            "a variable reference in the second resource tag's value",
            "content.resourceTags.2.member.value",
            FORMAT,
            body_with(
                "a title",
                json!({
                    "resourceTags": [
                        { "key": "tier", "value": "web" },
                        { "key": "owner", "value": FORBIDDEN_REFERENCE },
                    ],
                }),
            ),
        ),
    ];

    for (case, member, diagnostic, body) in &refused {
        let answer = create_context(&client, &absent, body.clone()).await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: a field the request gets wrong is answered before the profile is \
             resolved, got {answer:?}"
        );
        assert_eq!(
            answer.body.get("Message").and_then(Value::as_str),
            Some(FIELDS_FAILED),
            "case {case:?}: expected the class sentence {FIELDS_FAILED:?}, got {answer:?}"
        );
        assert_eq!(
            answer.body.get("Reason").and_then(Value::as_str),
            Some(FIELD_VALIDATION_FAILED),
            "case {case:?}: expected the modelled classification, got {answer:?}"
        );
        assert_eq!(
            fields_of(&answer),
            vec![((*member).to_string(), (*diagnostic).to_string())],
            "case {case:?}: expected one finding naming {member:?}, got {answer:?}"
        );
        assert_ne!(
            answer.body.get("Message").and_then(Value::as_str),
            Some(CONTEXT_PROFILE_NOT_FOUND_MESSAGE),
            "case {case:?}: the refusal must be about the field, not the profile, got {answer:?}"
        );
    }

    assert_eq!(
        stored_contexts(&client),
        0,
        "a refused create must record nothing"
    );

    // The SAME requests with a value each expression admits reach the lookup, which is where
    // the missing profile is reported. The rows span the other side of every dimension
    // above: the reference without its colon, a line break where the expression admits one,
    // and the empty value the `content` members admit.
    let admitted: Vec<(&str, Value)> = vec![
        (
            "a dollar brace without the colon the look-ahead needs",
            body_with("plan for ${aws}", json!({ "applicationOverview": "${aws}" })),
        ),
        (
            "line breaks in the content members, which their expression admits",
            body_with(
                "a title",
                json!({ "architectureOverview": "tier one\r\ntier two" }),
            ),
        ),
        (
            "the empty value, which the content members admit",
            body_with("a title", json!({ "industry": "" })),
        ),
        (
            "a reference-looking value with the brace closed first",
            body_with("a title", json!({ "additionalContext": "${}aws:name" })),
        ),
    ];

    for (case, body) in &admitted {
        let answer = create_context(&client, &absent, body.clone()).await;
        assert_context_profile_missing(case, &answer, &absent);
    }

    assert_eq!(
        stored_contexts(&client),
        0,
        "a create against a profile that is not stored must record nothing"
    );

    // And against a profile that IS stored the same bodies are served, so the check refuses
    // only what the expressions exclude.
    let profile_arn = profile_arn_of(&client, "field-order-profile", 1).await;
    for (case, body) in &admitted {
        let answer = create_context(&client, &profile_arn, body.clone()).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: a value the expression admits must be served, got {answer:?}"
        );
    }
    assert_eq!(
        stored_contexts(&client),
        admitted.len(),
        "every accepted create must be recorded"
    );
}

/// Rule 1 on the OTHER agent write surfaces. The same class of expression sits on the members
/// a goal and a profile carry, and the same rule holds there: the value is held to the
/// model's own expression before anything the request names is resolved. These surfaces state
/// the RULE that was broken rather than one diagnostic per member, so the rows assert that
/// form — the member the value arrived in and the expression it had to satisfy.
#[tokio::test]
async fn a_prose_member_of_a_goal_or_a_profile_is_held_to_its_expression_before_the_lookup() {
    let client = Client::new();
    let absent = absent_profile_arn("no-profile-for-the-goal-rows");
    let goal_id = "0123abcd-4567-89ef-0123-456789abcdef";

    // (case, method, URI, body, the member the refusal must name)
    let rows: Vec<(&str, &str, String, Value, &str)> = vec![
        (
            "a goal title carrying a variable reference",
            "POST",
            format!(
                "/api/v1/agent-profiles/{}/goals",
                encode_path_segment(&absent)
            ),
            json!({ "title": FORBIDDEN_REFERENCE, "pillars": ["SECURITY"] }),
            "title",
        ),
        (
            "a goal description carrying one",
            "POST",
            format!(
                "/api/v1/agent-profiles/{}/goals",
                encode_path_segment(&absent)
            ),
            json!({
                "title": "a goal",
                "description": format!("see {FORBIDDEN_REFERENCE}"),
                "pillars": ["SECURITY"],
            }),
            "description",
        ),
        (
            "an updated goal title carrying one",
            "PUT",
            format!(
                "/api/v1/agent-profiles/{}/goals/{goal_id}",
                encode_path_segment(&absent)
            ),
            json!({ "title": format!("plan {FORBIDDEN_REFERENCE}") }),
            "title",
        ),
        (
            "a profile display name carrying one",
            "POST",
            "/api/v1/agent-profiles".to_string(),
            json!({
                "name": "prose-profile",
                "displayName": FORBIDDEN_REFERENCE,
                "pillars": ["SECURITY"],
                "executionRoleArn": "arn:aws:iam::000000000000:role/AgentProfileExecution",
                "aggregationConfiguration": [],
            }),
            "displayName",
        ),
        (
            "a profile business overview carrying one",
            "POST",
            "/api/v1/agent-profiles".to_string(),
            json!({
                "name": "prose-profile",
                "businessOverview": format!("owned by {FORBIDDEN_REFERENCE}"),
                "pillars": ["SECURITY"],
                "executionRoleArn": "arn:aws:iam::000000000000:role/AgentProfileExecution",
                "aggregationConfiguration": [],
            }),
            "businessOverview",
        ),
        (
            "an updated profile description carrying one",
            "PUT",
            format!("/api/v1/agent-profiles/{}", encode_path_segment(&absent)),
            json!({ "description": format!("owned by {FORBIDDEN_REFERENCE}") }),
            "description",
        ),
    ];

    for (case, method, uri, body, member) in &rows {
        let answer = client.send(method, uri, Some(body.clone())).await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: a field the request gets wrong is answered before the resources it \
             names are resolved, got {answer:?}"
        );
        assert_eq!(
            answer
                .body
                .get("Fields")
                .and_then(Value::as_array)
                .and_then(|fields| fields.first())
                .and_then(|field| field.get("Name"))
                .and_then(Value::as_str),
            Some(*member),
            "case {case:?}: the refusal must name the member {member:?}, got {answer:?}"
        );
        assert!(
            answer
                .body
                .get("Message")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .contains("Member must satisfy regular expression pattern"),
            "case {case:?}: this surface states the rule that was broken, got {answer:?}"
        );
    }

    // Nothing was minted or recorded by any of those rows.
    assert_eq!(
        client.store().lock().agent_profiles.len(),
        0,
        "a refused profile create must mint nothing"
    );
}

/// Rule 2, the generation surface's half. The rows differ along the Region, the account and
/// the profile name the ARN carries, so what is pinned is the TEMPLATE the `ResourceId` is
/// built to and not one ARN.
#[tokio::test]
async fn the_generation_surface_names_the_profile_by_its_identifying_fields() {
    let client = Client::new();
    let start_body = json!({ "types": ["RESOURCE"], "scope": { "pillars": ["SECURITY"] } });

    // (case, region, account, profile name)
    let rows: [(&str, &str, &str, &str); 4] = [
        ("the signing Region", SIGNED_REGION, "000000000000", "absent"),
        ("another Region", "eu-west-1", "000000000000", "absent"),
        ("another account", SIGNED_REGION, "210987654321", "foreign"),
        (
            "a name of every admitted character class",
            "ap-southeast-2",
            "123456789012",
            "A_profile-9",
        ),
    ];

    for (case, region, account, name) in rows {
        let profile_arn = format!("arn:aws:wellarchitected:{region}:{account}:agent-profile/{name}");
        let answer = client
            .send(
                "POST",
                &format!(
                    "/api/v1/agent-profiles/{}/generations",
                    encode_path_segment(&profile_arn)
                ),
                Some(start_body.clone()),
            )
            .await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: a start naming a profile that is not stored is that resource's \
             404, got {answer:?}"
        );
        assert_eq!(
            (
                answer.body.get("Message").and_then(Value::as_str),
                answer.body.get("ResourceType").and_then(Value::as_str),
                answer.body.get("ResourceId").and_then(Value::as_str),
            ),
            (
                Some("Profile for the generation is missing"),
                Some("PROFILE"),
                Some(format!("{region}:{account}:{name}").as_str()),
            ),
            "case {case:?}: expected the generation surface's refusal naming the profile by \
             its Region, account and name, got {answer:?}"
        );
    }
}

/// A `ProfileArn` of exactly `length` characters, padded in its resource segment so the value
/// still satisfies the modelled
/// `^arn:aws[-a-z]*:wellarchitected:[a-z]{2}(-gov)?-[a-z]+-\d:\d{12}:profile/[a-z0-9]+$`.
fn profile_arn_of_length(length: usize) -> String {
    let prefix = format!("arn:aws:wellarchitected:{SIGNED_REGION}:000000000000:profile/");
    let padding = length
        .checked_sub(prefix.len())
        .unwrap_or_else(|| panic!("an ARN of {length} characters is shorter than its own prefix"));
    let arn = format!("{prefix}{}", "a".repeat(padding));
    assert_eq!(
        arn.len(),
        length,
        "the padded ARN must be exactly {length} bytes"
    );
    arn
}

/// Rule 3. The rows differ along how far the request PATH sits from the ceiling — inside it,
/// exactly at it, one byte past it and far past it — and along the ROUTE the path addresses,
/// because the length is decided before any route is resolved.
#[tokio::test]
async fn a_path_past_the_front_doors_ceiling_is_refused_before_the_route_is_resolved() {
    use service_com_amazonaws_wellarchitected_wellarchitectedapiservicelambda::service::front_door::MAX_REQUEST_PATH_BYTES;

    let client = Client::new();

    // `/profiles/{ProfileArn}/shares` with the ARN percent-encoded: five colons and one
    // slash each grow by two bytes, so the path is the ARN plus a fixed frame. The rows
    // choose the ARN length that puts the PATH where the row wants it.
    let share_path = |arn: &str| format!("/profiles/{}/shares", encode_path_segment(arn));
    let frame = share_path(&profile_arn_of_length(100)).len() - 100;

    // (case, the ARN's length, the status the front door answers)
    let rows: [(&str, usize, u16); 4] = [
        (
            "a path well inside the ceiling",
            200 - frame,
            404,
        ),
        (
            "a path exactly at the ceiling",
            MAX_REQUEST_PATH_BYTES - frame,
            404,
        ),
        (
            "a path one byte past the ceiling",
            MAX_REQUEST_PATH_BYTES - frame + 1,
            414,
        ),
        (
            "a path far past the ceiling",
            MAX_REQUEST_PATH_BYTES + 36,
            414,
        ),
    ];

    for (case, arn_length, expected) in rows {
        let arn = profile_arn_of_length(arn_length);
        let path = share_path(&arn);
        let answer = client
            .send(
                "POST",
                &path,
                Some(json!({
                    "SharedWith": "111122223333",
                    "ClientRequestToken": format!("share-{arn_length}"),
                })),
            )
            .await;
        assert_eq!(
            answer.status, expected,
            "case {case:?}: a path of {} bytes must be answered {expected}, got {answer:?}",
            path.len()
        );
        if expected == 414 {
            assert_eq!(
                answer.body.get("Message").and_then(Value::as_str),
                Some("Request URI too long"),
                "case {case:?}: expected the front door's fixed sentence, got {answer:?}"
            );
            assert_eq!(
                answer.body.get("ResourceId"),
                None,
                "case {case:?}: a transport-level refusal names no resource, got {answer:?}"
            );
        } else {
            assert_eq!(
                answer.error_code, "ResourceNotFoundException",
                "case {case:?}: a path inside the ceiling reaches the lookup, got {answer:?}"
            );
        }
    }

    // Another route, another method: the ceiling is the PATH's, not one route's. An
    // `AgentProfileArn` at the top of its own `@length` (2048) puts this path past it.
    let long_agent_arn = format!(
        "arn:aws:wellarchitected:{SIGNED_REGION}:000000000000:agent-profile/{}",
        "a".repeat(2048 - 62)
    );
    let answer = create_context(
        &client,
        &long_agent_arn,
        body_with("a title", json!({ "regions": [SIGNED_REGION] })),
    )
    .await;
    assert_eq!(
        answer.status, 414,
        "case \"the context route\": a path past the ceiling is refused before the route is \
         resolved, got {answer:?}"
    );
    assert_eq!(
        answer.body.get("Message").and_then(Value::as_str),
        Some("Request URI too long"),
        "case \"the context route\": expected the front door's fixed sentence, got {answer:?}"
    );

    // A method the model binds to NO route of this service, on a path past the ceiling, is
    // the same refusal: the length is read before the route is looked at.
    let answer = client
        .send(
            "PUT",
            &share_path(&profile_arn_of_length(MAX_REQUEST_PATH_BYTES)),
            None,
        )
        .await;
    assert_eq!(
        answer.status, 414,
        "case \"an unrouted method\": expected the front door's refusal, got {answer:?}"
    );
}
