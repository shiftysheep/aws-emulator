// SPDX-License-Identifier: CC0-1.0

//! How this endpoint words a request that breaks one of the model's own rules, driven as
//! `restJson1` requests through the same `MultiServiceRouter` the production emulator mounts —
//! so what is asserted is what a signed AWS SDK request observes.
//!
//! The rule under test ([`super`]): such a request is refused with HTTP 400 and the modelled
//! `ValidationException`, carrying the constraint report whose clause quotes the value the
//! request carried — a map as `{<key>=<value>, …}`, a list as `[<element>, …]`, a scalar as
//! its own text — at the endpoints that quote one, and names the member's POSITION alone at
//! the endpoints of the connector and third-party telemetry-enrichment features, whatever the
//! member, the depth it sits at and the requirement it broke.

use ::std::sync::Arc;

use ::serde_json::{json, Map, Value};
use ::smithy_server_runtime::MultiServiceRouter;

/// The region every request below signs for.
const REGION: &str = "us-west-2";

/// The most entries a tag map may carry, and the fewest: the `@length` of the `TagMapInput`
/// every `Tags` member of this model targets
/// (`smithy_query(query="shape",shape="TagMapInput")`).
const MAX_TAGS: usize = 50;

/// See [`MAX_TAGS`].
const MIN_TAGS: usize = 1;

/// The most account identifiers a request may list: the `@length` maximum of the
/// `AccountIdentifiers` list (`smithy_query(query="shape",shape="AccountIdentifiers")`).
const MAX_ACCOUNT_IDENTIFIERS: usize = 10;

/// A role ARN satisfying `ResourceArn`'s own modelled `@length` and `@pattern`, so a refusal
/// of one of these requests is a refusal of the member under test alone.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/telemetry-s3-tables";

/// A connector identifier of the form `ConnectorIdentifier` admits (`^[a-z0-9]+$` or an ARN),
/// so a request carrying it is refused for the member under test and nothing else.
const CONNECTOR_IDENTIFIER: &str = "a1b2c3d4e5";

/// The longest management group id `AzureSubscriptionsQuery.ManagementGroupId` admits
/// (`smithy_query(query="shape",shape="AzureSubscriptionsQuery")`, `@length` 1..90).
const MAX_MANAGEMENT_GROUP_ID: usize = 90;

/// The fewest storage accounts an Azure customer-managed flow-log scope may list: the
/// `@length` minimum of `AzureCustomerManagedFlowLogs.StorageAccounts`
/// (`smithy_query(query="shape",shape="AzureCustomerManagedFlowLogs")`).
const MIN_STORAGE_ACCOUNTS: usize = 1;

/// The fewest results a page may hold at every paging member of this model
/// (`smithy_query(query="operation",operation="ListS3TableIntegrations,ListConnectors")`).
const MIN_PAGE: usize = 1;

/// The value set of `ThirdPartyTelemetryEnrichmentStatus` as a clause of this endpoint names
/// it — the model's four values (`smithy_query(query="shape",\
/// shape="ThirdPartyTelemetryEnrichmentStatus")`) in the order this endpoint states a value
/// set in, which is not the order the model declares them
/// (`src/service/value_set_order.rs`).
const ENRICHMENT_STATUS_VALUE_SET: &str = "[Stopped, Initializing, Impaired, Running]";

/// One emulator with an empty store, mounted exactly as the router mounts it.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(engine));
    router
}

/// A request signed for `observabilityadmin` in [`REGION`], which is what the router routes on.
fn request(uri: &str, body: &Value) -> ::http::Request<::bytes::Bytes> {
    ::http::Request::builder()
        .method("POST")
        .uri(uri)
        .header("host", format!("observabilityadmin.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDOBSTEST/20260101/{REGION}/observabilityadmin/\
                 aws4_request, SignedHeaders=host, Signature=0000"
            ),
        )
        .body(::bytes::Bytes::from(
            ::serde_json::to_vec(body).expect("serialize the request body"),
        ))
        .expect("a well-formed test request")
}

/// Status and parsed body of one call, with the `x-amzn-errortype` header folded into the
/// body so one accessor reads the error shape whichever way the protocol carries it.
async fn call(router: &MultiServiceRouter, uri: &str, body: &Value) -> (u16, Value) {
    let response = router.dispatch(request(uri, body)).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let raw = response.into_body();
    let mut parsed: Value = if raw.is_empty() {
        Value::Null
    } else {
        ::serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    if let (Some(error_type), Value::Object(map)) = (error_type, &mut parsed) {
        map.entry("__type")
            .or_insert_with(|| Value::String(error_type));
    }
    (status, parsed)
}

/// The modelled error shape a failed call reported.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or("<no __type>")
        .to_string()
}

/// The sentence a constraint report carries: the LOWERCASE `message` member the framework
/// layer states its text under.
fn reported(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string()
}

/// `count` distinct tags, keyed so that the keys sort in the order they were built — the
/// entries a clause quotes are stated in KEY order.
fn tags(count: usize) -> Map<String, Value> {
    (1..=count)
        .map(|at| {
            (
                format!("label-{at:02}"),
                Value::String(format!("value-{at:02}")),
            )
        })
        .collect()
}

/// Those same tags as a clause quotes them: `{<key>=<value>, …}` in key order.
fn quoted_tags(count: usize) -> String {
    let entries: Vec<String> = (1..=count)
        .map(|at| format!("label-{at:02}=value-{at:02}"))
        .collect();
    format!("{{{}}}", entries.join(", "))
}

/// `count` distinct account identifiers, each the 12 digits `AccountIdentifier` admits.
fn account_identifiers(count: usize) -> Vec<String> {
    (1..=count).map(|at| format!("{at:012}")).collect()
}

/// Those same identifiers as a clause quotes them: `[<element>, …]` in the order the request
/// carried them.
fn quoted_account_identifiers(count: usize) -> String {
    format!("[{}]", account_identifiers(count).join(", "))
}

/// A `PutConnectorTelemetryManifest` body whose manifest breaks the storage-account list's own
/// `@length` minimum and nothing else: the source scope admits an empty list
/// (`AzureSources`, `@length` 0..100), and the flow-log scope is the one member under test.
fn manifest_with_no_storage_account() -> Value {
    json!({
        "ConnectorIdentifier": CONNECTOR_IDENTIFIER,
        "Manifest": {
            "Source": { "Azure": [] },
            "Infrastructure": {
                "Azure": {
                    "FlowLogs": { "CustomerManaged": { "StorageAccounts": [] } },
                },
            },
        },
    })
}

/// A `ListResourcesByConnector` body whose selector names a management group id one character
/// past the longest the model admits, satisfying that member's `@pattern` so the refusal is
/// about its length alone.
fn selector_with_an_over_long_management_group() -> Value {
    json!({
        "ConnectorIdentifier": CONNECTOR_IDENTIFIER,
        "Selector": {
            "Azure": {
                "Subscriptions": { "ManagementGroupId": "m".repeat(MAX_MANAGEMENT_GROUP_ID + 1) },
            },
        },
    })
}

/// One row: the request, and the whole sentence this endpoint answers it with.
struct Refused {
    case: String,
    uri: &'static str,
    body: Value,
    expected: String,
}

/// Every row of the quoting half of the rule, built from the model's own bounds.
fn quoted_rows() -> Vec<Refused> {
    let over = MAX_TAGS + 1;
    vec![
        Refused {
            case: format!("a create carrying {over} tags, one past the published maximum"),
            uri: "/CreateS3TableIntegration",
            body: json!({
                "RoleArn": ROLE_ARN,
                "Encryption": { "SseAlgorithm": "AES256" },
                "Tags": tags(over),
            }),
            expected: format!(
                "1 validation error detected: Value '{}' at 'tags' failed to satisfy \
                 constraint: Member must have length less than or equal to {MAX_TAGS}",
                quoted_tags(over)
            ),
        },
        Refused {
            case: "a create carrying an empty tag map, under the published minimum".to_string(),
            uri: "/CreateS3TableIntegration",
            body: json!({
                "RoleArn": ROLE_ARN,
                "Encryption": { "SseAlgorithm": "AES256" },
                "Tags": tags(0),
            }),
            expected: format!(
                "1 validation error detected: Value '{{}}' at 'tags' failed to satisfy \
                 constraint: Member must have length greater than or equal to {MIN_TAGS}"
            ),
        },
        Refused {
            case: format!("another create carrying {over} tags"),
            uri: "/CreateTelemetryRule",
            body: json!({
                "RuleName": "quoted-collection-rule",
                "Rule": { "TelemetryType": "Logs" },
                "Tags": tags(over),
            }),
            expected: format!(
                "1 validation error detected: Value '{}' at 'tags' failed to satisfy \
                 constraint: Member must have length less than or equal to {MAX_TAGS}",
                quoted_tags(over)
            ),
        },
        Refused {
            case: format!(
                "a read listing {} account identifiers, one past the published maximum",
                MAX_ACCOUNT_IDENTIFIERS + 1
            ),
            uri: "/ListResourceTelemetryForOrganization",
            body: json!({
                "AccountIdentifiers": account_identifiers(MAX_ACCOUNT_IDENTIFIERS + 1),
            }),
            expected: format!(
                "1 validation error detected: Value '{}' at 'accountIdentifiers' failed to \
                 satisfy constraint: Member must have length less than or equal to \
                 {MAX_ACCOUNT_IDENTIFIERS}",
                quoted_account_identifiers(MAX_ACCOUNT_IDENTIFIERS + 1)
            ),
        },
        Refused {
            case: "a read listing no account identifier at all".to_string(),
            uri: "/ListResourceTelemetryForOrganization",
            body: json!({ "AccountIdentifiers": [] }),
            expected: "1 validation error detected: Value '[]' at 'accountIdentifiers' failed \
                       to satisfy constraint: Member must have length greater than or equal \
                       to 1"
                .to_string(),
        },
        Refused {
            // A SCALAR member of the operation's own input shape, quoted at the same endpoint
            // as the collections above: the value half is the endpoint's, not the shape's.
            case: format!("a read asking for {} results, under the published minimum", 0),
            uri: "/ListS3TableIntegrations",
            body: json!({ "MaxResults": 0 }),
            expected: format!(
                "1 validation error detected: Value '0' at 'maxResults' failed to satisfy \
                 constraint: Member must have value greater than or equal to {MIN_PAGE}"
            ),
        },
        Refused {
            // A scalar member refused for its LENGTH, at a third endpoint that quotes.
            case: "a create naming a pipeline shorter than the published minimum".to_string(),
            uri: "/CreateTelemetryPipeline",
            body: json!({
                "Name": "ab",
                "Configuration": { "Body": "source:\n  http: {}\nsink:\n  - cloudwatch_logs: {}\n" },
            }),
            expected: "1 validation error detected: Value 'ab' at 'name' failed to satisfy \
                       constraint: Member must have length greater than or equal to 3"
                .to_string(),
        },
        Refused {
            // Two clauses of one envelope: a collection and a scalar, both quoted, counted
            // and ordered by member path.
            case: format!("a read carrying {over} resource tags and a page size of {over}"),
            uri: "/ListResourceTelemetryForOrganization",
            body: json!({
                "ResourceTags": tags(over),
                "MaxResults": over,
            }),
            expected: format!(
                "2 validation errors detected: Value '{over}' at 'maxResults' failed to \
                 satisfy constraint: Member must have value less than or equal to {MAX_TAGS}; \
                 Value '{}' at 'resourceTags' failed to satisfy constraint: Member must have \
                 length less than or equal to {MAX_TAGS}",
                quoted_tags(over)
            ),
        },
    ]
}

/// Every row of the position-alone half of the rule: the endpoints of the connector and
/// third-party telemetry-enrichment features, over the member kinds and requirement classes a
/// clause of theirs can be about.
fn position_alone_rows() -> Vec<Refused> {
    vec![
        Refused {
            case: "a page size above the maximum a connector listing declares".to_string(),
            uri: "/ListConnectors",
            body: json!({ "MaxResults": 101 }),
            expected: "1 validation error detected: Value at 'maxResults' failed to satisfy \
                       constraint: Member must have value less than or equal to 100"
                .to_string(),
        },
        Refused {
            case: "a nested LIST under the published minimum, carried by a manifest".to_string(),
            uri: "/PutConnectorTelemetryManifest",
            body: manifest_with_no_storage_account(),
            expected: format!(
                "1 validation error detected: Value at \
                 'manifest.infrastructure.azure.flowLogs.customerManaged.storageAccounts' \
                 failed to satisfy constraint: Member must have length greater than or equal \
                 to {MIN_STORAGE_ACCOUNTS}"
            ),
        },
        Refused {
            case: "a nested STRING past the published maximum, carried by a selector"
                .to_string(),
            uri: "/ListResourcesByConnector",
            body: selector_with_an_over_long_management_group(),
            expected: format!(
                "1 validation error detected: Value at \
                 'selector.azure.subscriptions.managementGroupId' failed to satisfy \
                 constraint: Member must have length less than or equal to \
                 {MAX_MANAGEMENT_GROUP_ID}"
            ),
        },
        Refused {
            case: "a status no value of the enumerated type names".to_string(),
            uri: "/ListThirdPartyTelemetryEnrichments",
            body: json!({ "Status": "Paused" }),
            expected: format!(
                "1 validation error detected: Value at 'status' failed to satisfy constraint: \
                 Member must satisfy enum value set: {ENRICHMENT_STATUS_VALUE_SET}"
            ),
        },
        Refused {
            case: "a page size under the minimum an enrichment listing declares".to_string(),
            uri: "/ListThirdPartyTelemetryEnrichments",
            body: json!({ "MaxResults": 0 }),
            expected: format!(
                "1 validation error detected: Value at 'maxResults' failed to satisfy \
                 constraint: Member must have value greater than or equal to {MIN_PAGE}"
            ),
        },
    ]
}

/// Answer every row and assert the whole sentence, the code and the status.
async fn refused(router: &MultiServiceRouter, rows: Vec<Refused>) {
    for Refused {
        case,
        uri,
        body,
        expected,
    } in rows
    {
        let (status, response) = call(router, uri, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a 400 from {uri}, got {status} {response:?}"
        );
        assert_eq!(
            error_code(&response),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {response:?}"
        );
        assert_eq!(
            reported(&response),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            reported(&response)
        );
    }
}

/// RULE: at an endpoint that quotes the value, every clause states the value the request
/// carried at the refused member, whatever the member's kind, its depth and the requirement
/// it broke.
#[tokio::test]
async fn an_endpoint_that_quotes_states_the_submitted_value() {
    let router = emulator();
    refused(&router, quoted_rows()).await;
}

/// RULE: at the endpoints of the connector and third-party telemetry-enrichment features,
/// every clause states the member's POSITION alone — a nested collection, a nested string, an
/// enumerated member and a page size alike — and an enumerated member's value set is named in
/// the order this endpoint states one in.
#[tokio::test]
async fn an_endpoint_that_states_the_position_quotes_no_value() {
    let router = emulator();
    refused(&router, position_alone_rows()).await;
}

#[tokio::test]
async fn a_collection_inside_its_published_length_reaches_the_handler() {
    // The accepted side of the same bound: every count the bound admits is INSIDE the
    // published length, so no layer may refuse one for its size — the create at the maximum
    // is served and reports the integration it minted.
    let router = emulator();
    let body = json!({
        "RoleArn": ROLE_ARN,
        "Encryption": { "SseAlgorithm": "AES256" },
        "Tags": tags(MAX_TAGS),
    });
    let (status, response) = call(&router, "/CreateS3TableIntegration", &body).await;
    assert_eq!(
        status, 200,
        "a create at the published maximum is served, got {status} {response:?}"
    );
    assert!(
        response
            .get("Arn")
            .and_then(Value::as_str)
            .is_some_and(|arn| arn.contains(":observabilityadmin:")),
        "the served create reports the integration it minted, got {response:?}"
    );
}

/// RULE: which endpoints state a member by its position alone is the set of operations the
/// two features declare, so every endpoint of a feature is worded alike and an endpoint of
/// another feature is not caught by it.
///
/// The rows span what the rule generalises over: each of the two features, several operations
/// of each (a create, a read, a listing and a write), operations of four other features, and
/// a name that EMBEDS a listed feature's resource without being one of its operations.
#[test]
fn only_the_two_features_state_a_member_by_its_position() {
    let rows: Vec<(&str, bool)> = vec![
        ("CreateConnector", false),
        ("ListConnectors", false),
        ("GetConnectorTelemetrySetup", false),
        ("PutConnectorTelemetryManifest", false),
        ("ListResourcesByConnector", false),
        ("ListThirdPartyTelemetryEnrichments", false),
        ("StartThirdPartyTelemetryEnrichment", false),
        ("CreateTelemetryRule", true),
        ("UpdateTelemetryRule", true),
        ("CreateS3TableIntegration", true),
        ("ListS3TableIntegrations", true),
        ("CreateTelemetryPipeline", true),
        ("ListResourceTelemetryForOrganization", true),
        ("GetTelemetryEnrichmentStatus", true),
        ("StartTelemetryEnrichment", true),
        ("ListConnectorlessResources", true),
        ("GetThirdPartyTelemetryEnrichmentPolicy", true),
    ];
    for (operation, expected) in rows {
        let quotes = super::quotes_the_value(operation);
        assert_eq!(
            quotes, expected,
            "case {operation:?}: expected quotes_the_value {expected}, got {quotes}"
        );
    }
}

/// Where this service's Smithy model sits in the crate that ships it: the one place the set
/// of operations it declares can be read from rather than listed again.
const MODEL_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-observabilityadmin-observabilityadmin.json"
);

/// RULE: every endpoint named in the two feature lists is an operation the MODEL declares, so
/// a name the model renames or drops fails here rather than silently wording that endpoint the
/// other way.
#[test]
fn every_listed_endpoint_is_an_operation_the_model_declares() {
    let source = ::std::fs::read_to_string(MODEL_PATH).expect("the model is readable");
    let model: Value = ::serde_json::from_str(&source).expect("the model parses");
    let shapes = model
        .get("shapes")
        .and_then(Value::as_object)
        .expect("the model declares shapes");
    let declared: Vec<String> = shapes
        .iter()
        .filter(|(_, shape)| shape.get("type").and_then(Value::as_str) == Some("operation"))
        .map(|(id, _)| {
            id.rsplit_once('#')
                .map_or_else(|| id.clone(), |(_, name)| name.to_string())
        })
        .collect();
    assert!(
        !declared.is_empty(),
        "expected the model to declare operations, found none"
    );
    for operation in super::CONNECTOR_ENDPOINTS
        .iter()
        .chain(super::THIRD_PARTY_ENRICHMENT_ENDPOINTS)
    {
        assert!(
            declared.iter().any(|name| name == operation),
            "case {operation:?}: expected an operation of that name in the model, which \
             declares {declared:?}"
        );
    }
}
