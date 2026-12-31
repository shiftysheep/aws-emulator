// SPDX-License-Identifier: CC0-1.0

//! The FORM a failure of the TAGGING path space names its error shape in, the SHAPE a refused
//! parameter of that space is named with, and the CLAUSES a constraint refusal of this service
//! states.
//!
//! RULE (the form): a `restJson1` client resolves a failure's error shape from the
//! `x-amzn-errortype` response header. The form that header carries is a property of the STACK
//! serving the URI, and this service's operations are served under two of them: the operations
//! of its own `2025-09-09` path space name the shape in the QUALIFIED form — the bare shape
//! name, a `:`, and the locator of the namespace that declares it — while the three operations
//! bound to the `/2017-03-31/tags/{Resource}` path space it SHARES with the Lambda control
//! plane name the BARE shape, the form that endpoint answers for the very same URI.
//!
//! RULE (the shape): a parameter of that tagging path space that is outside its modelled
//! constraints is refused with the shape those operations model for an invalid parameter,
//! `InvalidParameterValueException` (`@httpError` 400 — `smithy_query(query="operation",
//! operation="ListTags,TagResource,UntagResource")`), rather than with the generic validation
//! shape every other operation's boundary refusal names.
//!
//! RULE (the clauses): a constraint broken by one ELEMENT of a list is stated once at the LIST
//! member — quoting the collection the request carried, rendered as a list renders, and
//! nesting every requirement the element shape declares — and a collection that broke its own
//! `@length` is quoted the same way.
//!
//! Each test states the rule and exercises it over a SET of inputs; the values any one row
//! carries are examples, not the specification. The wire harness (`emulator`,
//! `call_for_error_type`, `as_uri_value`, …) is the one `microvm_lifecycle` owns.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::microvm_lifecycle::{
    as_uri_value, call, call_for_error_type, emulator, ACCOUNT, ERROR_TYPE_LOCATOR, REGION,
};

/// A MicroVM image ARN of this account whose resource id carries a `.` — outside the
/// `TaggableResource` pattern this model declares for the `microvm-image` resource type
/// (`smithy_query(query="shape", shape="TaggableResource")`:
/// `(capacity-provider|network-connector|microvm-image):[a-zA-Z0-9-_]+`), so a tagging call
/// addressed at it is refused for the value's form before anything is looked up.
fn unpatterned_image_arn() -> String {
    format!("arn:aws:lambda:{REGION}:{ACCOUNT}:microvm-image:probe-image.v2")
}

/// A MicroVM image ARN of this account the pattern ADMITS and nothing holds, so a tagging call
/// addressed at it reaches the lookup and is answered the modelled not-found.
fn absent_image_arn() -> String {
    format!("arn:aws:lambda:{REGION}:{ACCOUNT}:microvm-image:probe-image-absent")
}

/// One request against the tagging path space: the operation as the model names it, its
/// method, the query string its own members need, and the body it carries.
struct Tagging {
    operation: &'static str,
    method: &'static str,
    query: &'static str,
    body: Option<fn() -> Value>,
}

/// The three operations this model binds to `/2017-03-31/tags/{Resource}`
/// (`smithy_query(query="digest")`: `ListTags` `GET`, `TagResource` `POST`, `UntagResource`
/// `DELETE`).
fn tagging_operations() -> Vec<Tagging> {
    vec![
        Tagging {
            operation: "ListTags",
            method: "GET",
            query: "",
            body: None,
        },
        Tagging {
            operation: "TagResource",
            method: "POST",
            query: "",
            body: Some(|| json!({"Tags": {"team": "platform"}})),
        },
        Tagging {
            operation: "UntagResource",
            method: "DELETE",
            query: "?tagKeys=team",
            body: None,
        },
    ]
}

/// One tagging request addressed at `resource`.
async fn tagging(
    router: &MultiServiceRouter,
    operation: &Tagging,
    resource: &str,
) -> (u16, String, Value) {
    let uri = format!(
        "/2017-03-31/tags/{}{}",
        as_uri_value(resource),
        operation.query
    );
    let body = operation.body.map(|build| build());
    call_for_error_type(router, REGION, operation.method, &uri, body).await
}

/// RULE: every failure of the shared tagging path space names the BARE error shape in
/// `x-amzn-errortype` — in its body's discriminator alike — while a failure of this service's
/// own path space names the qualified form; and a parameter of that space outside its modelled
/// constraints is named with the shape those operations model for an invalid parameter.
#[tokio::test]
async fn a_tagging_failure_names_the_bare_error_shape() {
    let router = emulator();

    // Rows differ in the error CLASS and the LAYER that rendered it: a constraint refusal
    // raised before any handler ran (the ARN outside the member's pattern) and the modelled
    // not-found a handler answered for an admitted ARN this account holds no image for.
    let rows = [
        (
            "an ARN outside the member's pattern",
            unpatterned_image_arn(),
            400,
            "InvalidParameterValueException",
        ),
        (
            "an admitted ARN this account holds no image for",
            absent_image_arn(),
            404,
            "ResourceNotFoundException",
        ),
    ];

    for operation in tagging_operations() {
        for (row, resource, status, shape) in &rows {
            let case = format!("{} with {row}", operation.operation);
            let (answered, error_type, body) = tagging(&router, &operation, resource).await;
            assert_eq!(
                answered, *status,
                "case {case:?}: expected HTTP {status}, got {answered} {body}"
            );
            assert_eq!(
                error_type, *shape,
                "case {case:?}: the shared tagging path space names the bare shape, got \
                 {error_type:?} ({body})"
            );
            assert_eq!(
                body["__type"].as_str(),
                Some(*shape),
                "case {case:?}: the body names the same shape, got {body}"
            );
        }
    }

    // The control that must NOT move: a failure of this service's OWN path space still names
    // the shape in the qualified form, so the rule above is about the path space and not a
    // locator this service stopped carrying.
    let (status, error_type, body) = call_for_error_type(
        &router,
        REGION,
        "GET",
        "/2025-09-09/microvms/microvm-00000000-0000-0000-0000-000000000000",
        None,
    )
    .await;
    assert_eq!(status, 404, "the absent MicroVM is a 404, got {status} {body}");
    let expected = format!("ResourceNotFoundException{ERROR_TYPE_LOCATOR}");
    assert_eq!(
        error_type, expected,
        "this service's own path space names the shape in the qualified form, expected \
         {expected:?}, got {error_type:?}"
    );
}

/// RULE: a constraint broken by one element of a LIST is stated once at that list member,
/// quoting the collection the request carried and nesting every requirement the element shape
/// declares — and a list that broke its OWN `@length` quotes that collection too.
///
/// The rows differ along what the rule generalises over: the position of the offending
/// element, how many elements offend, the constraint class the element broke (a `@pattern` and
/// both `@length` bounds), and the member whose own `@length` the collection broke.
#[tokio::test]
async fn a_list_members_clause_quotes_the_collection_the_request_carried() {
    let router = emulator();
    let resource = absent_image_arn();
    // The requirement set `TagKey` declares (`smithy_query(query="shape",
    // shape="TagKeyList,TagKey")`: `@length(1..128)`, `@pattern
    // ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$`), as a grouped clause nests it.
    let keys = "Member must satisfy constraint: [Member must have length less than or equal to \
                128, Member must have length greater than or equal to 1, Member must satisfy \
                regular expression pattern: ([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)]";
    let over_length = "k".repeat(129);

    // (case, the tagKeys the request carries, the collection the clause quotes)
    let rows: Vec<(&str, Vec<String>, String)> = vec![
        (
            "one key outside the character class",
            vec!["team#owner".to_string()],
            "[team#owner]".to_string(),
        ),
        (
            "a later key outside it",
            vec!["env".to_string(), "team#owner".to_string()],
            "[env, team#owner]".to_string(),
        ),
        (
            "two keys outside it",
            vec!["team#owner".to_string(), "cost#centre".to_string()],
            "[team#owner, cost#centre]".to_string(),
        ),
        (
            "a key past the element maximum",
            vec![over_length.clone()],
            format!("[{over_length}]"),
        ),
        (
            "a key under the element minimum",
            vec![String::new()],
            "[]".to_string(),
        ),
    ];

    for (case, keys_sent, collection) in rows {
        let query: Vec<String> = keys_sent
            .iter()
            .map(|key| format!("tagKeys={}", urlencoded(key)))
            .collect();
        let uri = format!(
            "/2017-03-31/tags/{}?{}",
            as_uri_value(&resource),
            query.join("&")
        );
        let (status, body) = call(&router, "DELETE", &uri, None).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a key outside its constraints is refused, got {status} {body}"
        );
        assert_eq!(
            body["__type"].as_str(),
            Some("InvalidParameterValueException"),
            "case {case:?}: a refused parameter of the tagging space names that space's own \
             shape, got {body}"
        );
        let expected = format!(
            "1 validation error detected: Value '{collection}' at 'tagKeys' failed to satisfy \
             constraint: {keys}"
        );
        assert_eq!(
            body["message"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected {expected:?}, got {:?}",
            body["message"]
        );
    }

    // A collection that broke its OWN `@length` quotes itself the same way:
    // `allowedPorts` is `@required` and targets a list `@length(min 1)`
    // (`smithy_query(query="operation", operation="CreateMicrovmAuthToken")`), so an empty
    // list is refused naming the collection it carried.
    let (status, body) = call(
        &router,
        "POST",
        "/2025-09-09/microvms/microvm-00000000-0000-0000-0000-000000000000/auth-token",
        Some(json!({"expirationInMinutes": 5, "allowedPorts": []})),
    )
    .await;
    assert_eq!(
        status, 400,
        "an empty allowedPorts is refused, got {status} {body}"
    );
    assert_eq!(
        body["message"].as_str(),
        Some(
            "1 validation error detected: Value '[]' at 'allowedPorts' failed to satisfy \
             constraint: Member must have length greater than or equal to 1"
        ),
        "the clause quotes the empty collection the request carried, got {:?}",
        body["message"]
    );
}

/// RULE: the modelled constraints of a UNION member are enforced on the value the request
/// carried, at that member's own path under the union, and stated in the counted envelope with
/// one clause per constraint the value broke.
///
/// `codeArtifact` targets the union `CodeArtifact` whose `uri` member targets `NonBlankString`
/// — `@length(1..2048)`, `@pattern ^[^\s]+$` (`smithy_query(query="shape",
/// shape="CodeArtifact,NonBlankString")`) — and the rows differ along what the rule
/// generalises over: each bound of the length, a value breaking the expression alone, and a
/// value breaking two constraints at once (counted as two).
#[tokio::test]
async fn a_union_members_modelled_constraints_are_enforced() {
    let router = emulator();
    let too_long = format!("s3://probe-bucket/{}", "k".repeat(2048));
    let at_most = "Member must have length less than or equal to 2048";
    let at_least = "Member must have length greater than or equal to 1";
    let expression = "Member must satisfy regular expression pattern: [^\\s]+";

    // (case, the uri the request carries, the clauses the envelope states)
    let rows: Vec<(&str, String, Vec<String>)> = vec![
        (
            "a uri past the maximum",
            too_long.clone(),
            vec![format!("Value '{too_long}' at 'codeArtifact.uri' failed to satisfy \
                          constraint: {at_most}")],
        ),
        (
            "an empty uri, which breaks the minimum and the expression",
            String::new(),
            vec![
                format!("Value '' at 'codeArtifact.uri' failed to satisfy constraint: {at_least}"),
                format!(
                    "Value '' at 'codeArtifact.uri' failed to satisfy constraint: {expression}"
                ),
            ],
        ),
        (
            "a uri carrying whitespace",
            "s3://probe-bucket/a key".to_string(),
            vec![format!(
                "Value 's3://probe-bucket/a key' at 'codeArtifact.uri' failed to satisfy \
                 constraint: {expression}"
            )],
        ),
    ];

    for (case, uri, clauses) in rows {
        let body = json!({
            "name": "union-member-constraints",
            "baseImageArn": format!("arn:aws:lambda:{REGION}:aws:microvm-image:al2023-1"),
            "buildRoleArn": format!("arn:aws:iam::{ACCOUNT}:role/build"),
            "codeArtifact": {"uri": uri},
        });
        let (status, answered) = call(&router, "POST", "/2025-09-09/microvm-images", Some(body)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a value outside the member's constraints is refused, got {status} \
             {answered}"
        );
        assert_eq!(
            answered["__type"].as_str(),
            Some("ValidationException"),
            "case {case:?}: expected ValidationException, got {answered}"
        );
        let count = clauses.len();
        let plural = match count {
            1 => "error",
            _ => "errors",
        };
        let expected = format!(
            "{count} validation {plural} detected: {}",
            clauses.join("; ")
        );
        assert_eq!(
            answered["message"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected {expected:?}, got {:?}",
            answered["message"]
        );
    }

    // The other end of the rule: a value the member's constraints ADMIT is refused nothing
    // about its form — whatever the create then answers, it is no constraint clause.
    let body = json!({
        "name": "union-member-admitted",
        "baseImageArn": format!("arn:aws:lambda:{REGION}:aws:microvm-image:al2023-1"),
        "buildRoleArn": format!("arn:aws:iam::{ACCOUNT}:role/build"),
        "codeArtifact": {"uri": "s3://probe-bucket/app.zip"},
    });
    let (status, answered) =
        call(&router, "POST", "/2025-09-09/microvm-images", Some(body)).await;
    assert_eq!(
        status, 201,
        "a uri the member admits is created, got {status} {answered}"
    );
}

/// `value` with the characters a query value cannot carry percent-encoded.
///
/// Only the two this suite's keys carry beyond the unreserved set — `#`, which would otherwise
/// start a fragment, and the space — so the server reads back the key the test sent.
fn urlencoded(value: &str) -> String {
    value
        .chars()
        .map(|character| match character {
            '#' => "%23".to_string(),
            ' ' => "%20".to_string(),
            other => other.to_string(),
        })
        .collect()
}
