// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for this service's REFUSAL contract.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`,
//! restJson1 serialization, the modelled-constraint walk and the handlers — through
//! the ONE harness this test crate has (`telemetry_rules`), so what is asserted is
//! what a signed AWS SDK request observes.
//!
//! A refusal's status, its error code AND its `Message` are the contract: a client
//! that surfaces or matches the sentence sees the service's own words, and only the
//! parts the service itself interpolates vary with the request. The rules under test:
//!
//! 1. a read of a resource no record answers carries that operation's fixed sentence
//!    with NO part of the request in it, and `ResourceNotFoundException$ResourceType`
//!    — "the type of the resource which could not be found" — names the resource in
//!    the API's own words, while the identifier the request carried is reported in
//!    `ResourceId`, the member modelled for it;
//! 2. a MUTATING telemetry-rule operation refuses an identifier nothing answers by
//!    naming the resource it would have changed by ARN, whichever of the two forms
//!    `RuleIdentifier` admits the request took — a deliberately different sentence
//!    from the read path's;
//! 3. a create refused because the name is already in use carries a fixed sentence
//!    that names the INPUT MEMBER which carried the name, reports that member in
//!    `ResourceType` and the submitted value in `ResourceId`, and never splices the
//!    value into the message;
//! 4. the S3 Table integration is the account's ONE per regional endpoint: a create
//!    while the endpoint holds one is a `ConflictException` with its own fixed
//!    sentence and the `x-amzn-errortype` header, it stores nothing, another
//!    endpoint's slot is its own, and a delete frees the slot;
//! 5. a request that supplies BOTH forms of a multi-region scope is refused with one
//!    fixed sentence wherever this service refuses that pair, naming the two
//!    parameters in their lowerCamel wire form;
//! 6. the connector and the third-party telemetry enrichment follow rules 1 and 3 too:
//!    a name already in use in the region is a `ConflictException` naming the input
//!    member, an identifier naming no record is that operation's fixed 404 whichever
//!    form it took, a repeated `ClientToken` with different parameters is a
//!    `ValidationException`, an `ExpectedVersion` the store does not hold is a
//!    `ConflictException` naming both versions, and every refusal leaves the store
//!    exactly as it was;
//! 7. a request the MODEL's own rules refuse is answered with the constraint report AWS
//!    states for this endpoint: a clause about a member of the operation's own input shape
//!    names that member's POSITION ALONE — the value the request carried there appears
//!    nowhere in it — while a clause about a member NESTED inside the body that input
//!    carried quotes the value that member held, and a member the request carried no value
//!    at is named by position at whatever depth, without the `null` the framework writes
//!    there. The clauses are ordered by member path and counted by the envelope, and a
//!    member reached through the VARIANT of a union is named at the position the request
//!    wrote it under. A create that names no supported provider is the service's OWN
//!    `ValidationException`, whose sentence is carried by the capital-`M` `Message` the shape
//!    declares rather than by the lowercase `message` the constraint report travels under.
//!    A LIST or MAP member held to its own `@length` is the one clause that quotes its value
//!    at EVERY depth, the collection the request carried; that half of the rule is driven
//!    through the same wire path beside the layer that states it
//!    (`src/service/quoted_collections.rs`).
//!
//! The sentences and the `ResourceType` values asserted below are written out rather
//! than read from the service's constants, so a change to either is a failure here.
//! The member names they carry are the modelled ones:
//! `smithy_query(query="operation",operation="CreateTelemetryRule,CreateTelemetryPipeline")`.

use serde_json::{json, Value};
use service_com_amazonaws_observabilityadmin_observabilityadmin::state::{
    pipeline_arn, rule_arn, s3_table_integration_arn,
    ComAmazonawsObservabilityadminObservabilityadminState,
};

use crate::telemetry_rules::{call, emulator, error_code, request, Emulator, ACCOUNT};

/// The region most requests below sign for.
const HOME_REGION: &str = "us-west-2";

/// A second region, so a refusal keyed on the caller's own endpoint can be shown to
/// be per-endpoint rather than store-wide.
const OTHER_REGION: &str = "eu-west-1";

/// A role ARN every integration create below carries; it satisfies `ResourceArn`'s
/// own modelled `^arn:aws…` pattern.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/telemetry-s3-tables";

/// The smallest rule body the model admits: `TelemetryRule$TelemetryType` is the one
/// required member.
fn rule_body() -> Value {
    json!({ "TelemetryType": "Logs" })
}

/// The smallest pipeline configuration the model admits.
fn pipeline_configuration() -> Value {
    json!({ "Body": "source:\n  http: {}\nsink:\n  - cloudwatch_logs: {}\n" })
}

/// One string member of a response, absent members read as a stand-in that can never
/// equal an expected value.
fn member(body: &Value, name: &str) -> String {
    body.get(name)
        .and_then(Value::as_str)
        .unwrap_or("<absent>")
        .to_string()
}

/// Status, `x-amzn-errortype` header and parsed body of one call. The harness's own
/// [`call`] folds the header into the body; this keeps them apart, so the header can
/// be asserted on its own.
async fn call_with_headers(
    emulator: &Emulator,
    region: &str,
    uri: &str,
    body: &Value,
) -> (u16, Option<String>, Value) {
    let response = emulator.router.dispatch(request(region, uri, body)).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let raw = response.into_body();
    let parsed: Value = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw).unwrap_or(Value::Null)
    };
    (status, error_type, parsed)
}

/// How many integration records the shared store holds.
fn stored_integrations(emulator: &Emulator) -> usize {
    emulator
        .engine
        .state::<ComAmazonawsObservabilityadminObservabilityadminState>()
        .lock()
        .s3_table_integrations
        .len()
}

/// A read of a resource no record answers reports that operation's fixed sentence and
/// the resource's own API name, for every form of identifier the operation admits.
#[tokio::test]
async fn a_read_of_a_missing_resource_reports_the_services_own_sentence() {
    let emulator = emulator();

    // One rule, one pipeline and one integration live in ANOTHER region, so a read
    // signed for the home endpoint has a resource of the right name to miss.
    let (status, created) = call(
        &emulator,
        OTHER_REGION,
        "/CreateTelemetryRule",
        &json!({ "RuleName": "resident", "Rule": rule_body() }),
    )
    .await;
    assert_eq!(status, 200, "expected 200, got {status} {created:?}");
    let (status, created) = call(
        &emulator,
        OTHER_REGION,
        "/CreateTelemetryPipeline",
        &json!({ "Name": "resident-pipeline", "Configuration": pipeline_configuration() }),
    )
    .await;
    assert_eq!(status, 200, "expected 200, got {status} {created:?}");
    let (status, created) = call(
        &emulator,
        OTHER_REGION,
        "/CreateS3TableIntegration",
        &json!({ "Encryption": { "SseAlgorithm": "AES256" }, "RoleArn": ROLE_ARN }),
    )
    .await;
    assert_eq!(status, 200, "expected 200, got {status} {created:?}");
    let resident_integration = member(&created, "Arn");

    // The rows differ along what the rule generalises over: which resource is read,
    // which of the identifier forms the request carries (a bare name, the full ARN,
    // an ARN of another region or another account), how long the name is and which
    // of the characters the identifier's pattern admits it uses.
    let unknown_integration = s3_table_integration_arn(HOME_REGION, &"f".repeat(32));
    let rows: Vec<(&str, &str, String, &str, &str)> = vec![
        (
            "a rule name nothing was created under",
            "/GetTelemetryRule",
            "no-such-rule".to_string(),
            "Rule not found.",
            "Rule",
        ),
        (
            "a rule name of one character",
            "/GetTelemetryRule",
            "r".to_string(),
            "Rule not found.",
            "Rule",
        ),
        (
            "a rule name using every character class RuleName admits",
            "/GetTelemetryRule",
            "a.b#c/d-e_f0".to_string(),
            "Rule not found.",
            "Rule",
        ),
        (
            "a rule ARN of this region",
            "/GetTelemetryRule",
            rule_arn(HOME_REGION, "no-such-rule"),
            "Rule not found.",
            "Rule",
        ),
        (
            "a rule that lives in another region, by name",
            "/GetTelemetryRule",
            "resident".to_string(),
            "Rule not found.",
            "Rule",
        ),
        (
            "a rule that lives in another region, by ARN",
            "/GetTelemetryRule",
            rule_arn(OTHER_REGION, "resident"),
            "Rule not found.",
            "Rule",
        ),
        (
            "a pipeline name nothing was created under",
            "/GetTelemetryPipeline",
            "no-such-pipeline".to_string(),
            "Pipeline not found",
            "Pipeline",
        ),
        (
            "a pipeline ARN of this region",
            "/GetTelemetryPipeline",
            pipeline_arn(HOME_REGION, "no-such-pipeline"),
            "Pipeline not found",
            "Pipeline",
        ),
        (
            "a pipeline that lives in another region, by name",
            "/GetTelemetryPipeline",
            "resident-pipeline".to_string(),
            "Pipeline not found",
            "Pipeline",
        ),
        (
            "an integration ARN naming an id nothing was created under",
            "/GetS3TableIntegration",
            unknown_integration,
            "Integration not found",
            "Integration",
        ),
        (
            "an integration that lives in another region",
            "/GetS3TableIntegration",
            resident_integration,
            "Integration not found",
            "Integration",
        ),
        (
            "an integration ARN of another account",
            "/GetS3TableIntegration",
            format!(
                "arn:aws:observabilityadmin:{HOME_REGION}:000000000001:s3tableintegration/\
                 ffffffffffffffffffffffffffffffff"
            ),
            "Integration not found",
            "Integration",
        ),
    ];

    for (case, uri, identifier, expected_message, expected_type) in rows {
        let body = match uri {
            "/GetTelemetryRule" => json!({ "RuleIdentifier": identifier }),
            "/GetTelemetryPipeline" => json!({ "PipelineIdentifier": identifier }),
            _ => json!({ "Arn": identifier }),
        };
        let (status, response) = call(&emulator, HOME_REGION, uri, &body).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected 404, got {status} {response:?}"
        );
        assert_eq!(
            error_code(&response),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {response:?}"
        );
        let message = member(&response, "Message");
        assert_eq!(
            message, expected_message,
            "case {case:?}: expected Message {expected_message:?}, got {message:?}"
        );
        assert_eq!(
            member(&response, "ResourceType"),
            expected_type,
            "case {case:?}: expected ResourceType {expected_type:?}, got {:?}",
            member(&response, "ResourceType")
        );
        assert_eq!(
            member(&response, "ResourceId"),
            identifier,
            "case {case:?}: expected the requested identifier in ResourceId, got {:?}",
            member(&response, "ResourceId")
        );
        // Nothing of the request's own is spliced into a sentence the service keeps
        // fixed.
        assert!(
            !message.contains(&identifier) && !message.contains(HOME_REGION),
            "case {case:?}: expected a fixed sentence carrying neither {identifier:?} nor \
             {HOME_REGION:?}, got {message:?}"
        );
    }
}

/// A mutating telemetry-rule operation refuses an identifier nothing answers by
/// naming the resource it would have changed by ARN — and that is a different
/// sentence from the read path's.
#[tokio::test]
async fn a_mutating_rule_refusal_names_the_resource_by_arn() {
    let emulator = emulator();
    let (status, created) = call(
        &emulator,
        OTHER_REGION,
        "/CreateTelemetryRule",
        &json!({ "RuleName": "resident", "Rule": rule_body() }),
    )
    .await;
    assert_eq!(status, 200, "expected 200, got {status} {created:?}");

    // The rows differ along what the rule generalises over: which mutating operation
    // is called, which identifier form it carries (a bare name the service resolves
    // into an ARN, or an ARN it reports as given), the characters and length of the
    // name, and whether a rule of that name exists in another region.
    let identifiers: Vec<(&str, String)> = vec![
        ("a bare name nothing was created under", "no-such-rule".to_string()),
        ("a bare name of one character", "r".to_string()),
        (
            "a bare name using every character class RuleName admits",
            "a.b#c/d-e_f0".to_string(),
        ),
        (
            "a bare name of a rule that lives in another region",
            "resident".to_string(),
        ),
        ("this region's ARN for a missing rule", rule_arn(HOME_REGION, "no-such-rule")),
        ("another region's ARN", rule_arn(OTHER_REGION, "resident")),
    ];

    for (uri, label) in [
        ("/DeleteTelemetryRule", "delete"),
        ("/UpdateTelemetryRule", "update"),
    ] {
        for (row, identifier) in &identifiers {
            let case = format!("{label}: {row}");
            // The ARN the refusal reports is the one the identifier names: an ARN is
            // already one, a bare name is that name in the caller's own region.
            let expected_arn = if identifier.starts_with("arn:") {
                identifier.clone()
            } else {
                rule_arn(HOME_REGION, identifier)
            };
            let expected_message = format!("Resource {expected_arn} does not exist.");
            let body = if uri == "/UpdateTelemetryRule" {
                json!({ "RuleIdentifier": identifier, "Rule": rule_body() })
            } else {
                json!({ "RuleIdentifier": identifier })
            };
            let (status, response) = call(&emulator, HOME_REGION, uri, &body).await;
            assert_eq!(
                status, 404,
                "case {case:?}: expected 404, got {status} {response:?}"
            );
            assert_eq!(
                error_code(&response),
                "ResourceNotFoundException",
                "case {case:?}: expected ResourceNotFoundException, got {response:?}"
            );
            let message = member(&response, "Message");
            assert_eq!(
                message, expected_message,
                "case {case:?}: expected Message {expected_message:?}, got {message:?}"
            );
            assert!(
                message.contains(ACCOUNT) && message.contains("telemetry-rule/"),
                "case {case:?}: expected the resolved rule ARN in the sentence, got {message:?}"
            );
            assert_eq!(
                member(&response, "ResourceType"),
                "Rule",
                "case {case:?}: expected ResourceType \"Rule\", got {:?}",
                member(&response, "ResourceType")
            );

            // The read path of the SAME identifier keeps its own sentence: the two
            // refusals are distinguishable.
            let (status, read) = call(
                &emulator,
                HOME_REGION,
                "/GetTelemetryRule",
                &json!({ "RuleIdentifier": identifier }),
            )
            .await;
            assert_eq!(
                (status, member(&read, "Message").as_str()),
                (404, "Rule not found."),
                "case {case:?}: expected the read refusal to keep its own sentence, got {status} \
                 {read:?}"
            );
        }
    }
}

/// A create refused because the name is in use names the input member that carried
/// the name, and keeps the submitted value out of the sentence.
#[tokio::test]
async fn a_duplicate_name_create_names_the_member_that_collided() {
    // The rows differ along what the rule generalises over: which resource is
    // created, and the length and character classes of the name that collides.
    let rows: Vec<(&str, &str, &str, &str, &str)> = vec![
        (
            "a two-character rule name",
            "/CreateTelemetryRule",
            "x9",
            "Telemetry Rule already exists.",
            "RuleName",
        ),
        (
            "a rule name using every character class RuleName admits",
            "/CreateTelemetryRule",
            "a.b#c/d-e_f0",
            "Telemetry Rule already exists.",
            "RuleName",
        ),
        (
            "a rule name of the modelled maximum length",
            "/CreateTelemetryRule",
            "rule-00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000",
            "Telemetry Rule already exists.",
            "RuleName",
        ),
        (
            "the shortest pipeline name the model admits",
            "/CreateTelemetryPipeline",
            "abc",
            "The specified PipelineName already exists",
            "PipelineName",
        ),
        (
            "a pipeline name with digits and hyphens",
            "/CreateTelemetryPipeline",
            "pipe-07-logs",
            "The specified PipelineName already exists",
            "PipelineName",
        ),
        (
            "a pipeline name of the modelled maximum length",
            "/CreateTelemetryPipeline",
            "pipeline-0000000000000000000",
            "The specified PipelineName already exists",
            "PipelineName",
        ),
    ];

    for (case, uri, name, expected_message, expected_type) in rows {
        let emulator = emulator();
        let body = if uri == "/CreateTelemetryRule" {
            json!({ "RuleName": name, "Rule": rule_body() })
        } else {
            json!({ "Name": name, "Configuration": pipeline_configuration() })
        };

        let (status, created) = call(&emulator, HOME_REGION, uri, &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the first create to answer 200, got {status} {created:?}"
        );

        let (status, response) = call(&emulator, HOME_REGION, uri, &body).await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected 409, got {status} {response:?}"
        );
        assert_eq!(
            error_code(&response),
            "ConflictException",
            "case {case:?}: expected ConflictException, got {response:?}"
        );
        let message = member(&response, "Message");
        assert_eq!(
            message, expected_message,
            "case {case:?}: expected Message {expected_message:?}, got {message:?}"
        );
        assert!(
            !message.contains(name),
            "case {case:?}: expected the submitted name to stay out of the sentence, got \
             {message:?}"
        );
        assert_eq!(
            member(&response, "ResourceType"),
            expected_type,
            "case {case:?}: expected ResourceType {expected_type:?}, got {:?}",
            member(&response, "ResourceType")
        );
        assert_eq!(
            member(&response, "ResourceId"),
            name,
            "case {case:?}: expected the submitted name in ResourceId, got {:?}",
            member(&response, "ResourceId")
        );
    }
}

/// The account is served ONE S3 Table integration per regional endpoint: a second
/// create there is the modelled conflict, whatever it carries, and it stores nothing.
#[tokio::test]
async fn the_account_is_served_one_s3_table_integration_per_endpoint() {
    // The rows differ along what the second create carries, since the refusal is
    // about the account's state and not about the request: the same configuration
    // again, the other `SSEAlgorithm` value, a KMS key, and tags.
    let seconds: Vec<(&str, Value)> = vec![
        (
            "the same configuration again",
            json!({ "Encryption": { "SseAlgorithm": "AES256" }, "RoleArn": ROLE_ARN }),
        ),
        (
            "the KMS algorithm instead",
            json!({ "Encryption": { "SseAlgorithm": "aws:kms" }, "RoleArn": ROLE_ARN }),
        ),
        (
            "a customer managed KMS key",
            json!({
                "Encryption": {
                    "SseAlgorithm": "aws:kms",
                    "KmsKeyArn":
                        "arn:aws:kms:us-west-2:000000000000:key/1a2b3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d",
                },
                "RoleArn": ROLE_ARN,
            }),
        ),
        (
            "tags beside the configuration",
            json!({
                "Encryption": { "SseAlgorithm": "AES256" },
                "RoleArn": ROLE_ARN,
                "Tags": { "team": "observability" },
            }),
        ),
    ];

    let first_request = json!({ "Encryption": { "SseAlgorithm": "AES256" }, "RoleArn": ROLE_ARN });

    for (case, second) in seconds {
        let emulator = emulator();
        let (status, created) = call(
            &emulator,
            HOME_REGION,
            "/CreateS3TableIntegration",
            &first_request,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the first create to answer 200, got {status} {created:?}"
        );
        let held = member(&created, "Arn");

        let (status, error_type, response) = call_with_headers(
            &emulator,
            HOME_REGION,
            "/CreateS3TableIntegration",
            &second,
        )
        .await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected 409, got {status} {response:?}"
        );
        assert_eq!(
            error_type
                .as_deref()
                .unwrap_or("<no x-amzn-errortype>")
                .rsplit('#')
                .next()
                .unwrap_or_default(),
            "ConflictException",
            "case {case:?}: expected the x-amzn-errortype header to name the error, got \
             {error_type:?}"
        );
        let message = member(&response, "Message");
        assert_eq!(
            message, "Only one S3 Table integration is allowed per account",
            "case {case:?}: expected the singleton sentence, got {message:?}"
        );
        assert_eq!(
            member(&response, "ResourceType"),
            "Integration",
            "case {case:?}: expected ResourceType \"Integration\", got {:?}",
            member(&response, "ResourceType")
        );

        // The refusal allocated nothing and left the one integration in service.
        assert_eq!(
            stored_integrations(&emulator),
            1,
            "case {case:?}: expected the refused create to store nothing, got {} records",
            stored_integrations(&emulator)
        );
        let (status, read) = call(
            &emulator,
            HOME_REGION,
            "/GetS3TableIntegration",
            &json!({ "Arn": held }),
        )
        .await;
        assert_eq!(
            (status, member(&read, "Arn").as_str()),
            (200, held.as_str()),
            "case {case:?}: expected the held integration to still read back, got {status} \
             {read:?}"
        );

        // Another regional endpoint has its own slot, and a delete frees this one.
        let (status, elsewhere) = call(
            &emulator,
            OTHER_REGION,
            "/CreateS3TableIntegration",
            &first_request,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected another endpoint's create to answer 200, got {status} \
             {elsewhere:?}"
        );

        let (status, deleted) = call(
            &emulator,
            HOME_REGION,
            "/DeleteS3TableIntegration",
            &json!({ "Arn": held }),
        )
        .await;
        assert_eq!(
            status, 204,
            "case {case:?}: expected the delete to answer 204, got {status} {deleted:?}"
        );
        let (status, again) = call(
            &emulator,
            HOME_REGION,
            "/CreateS3TableIntegration",
            &first_request,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the freed slot to serve a create, got {status} {again:?}"
        );
        assert_ne!(
            member(&again, "Arn"),
            held,
            "case {case:?}: expected a fresh integration ARN, got the retired {held:?}"
        );
    }
}

/// Both forms of a multi-region scope at once is one fixed sentence, wherever this
/// service refuses that pair.
#[tokio::test]
async fn both_forms_of_a_multi_region_scope_are_one_sentence() {
    let expected = "Parameters 'regions' and 'allRegions' are mutually exclusive. Provide one or \
                    the other, not both.";

    // The rows differ along what the rule generalises over: which operation carries
    // the pair (the rule's own scope and the telemetry-config feature's, in both its
    // account and its organization form) and how many regions the list names.
    let scopes: Vec<(&str, Value)> = vec![
        ("one region beside AllRegions", json!(["eu-west-1"])),
        (
            "several regions beside AllRegions",
            json!(["eu-west-1", "sa-east-1", "ap-south-1"]),
        ),
        ("the caller's own region beside AllRegions", json!([HOME_REGION])),
    ];

    for (row, regions) in scopes {
        for uri in [
            "/CreateTelemetryRule",
            "/UpdateTelemetryRule",
            "/StartTelemetryEvaluation",
            "/StartTelemetryEvaluationForOrganization",
        ] {
            let case = format!("{uri}: {row}");
            let emulator = emulator();
            // The rule operations need a rule to carry the scope; the update needs one
            // that exists, so the refusal is the scope's and not a missing resource's.
            let (status, created) = call(
                &emulator,
                HOME_REGION,
                "/CreateTelemetryRule",
                &json!({ "RuleName": "scoped", "Rule": rule_body() }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the setup create to answer 200, got {status} {created:?}"
            );

            let body = match uri {
                "/CreateTelemetryRule" => json!({
                    "RuleName": "both-forms",
                    "Rule": { "TelemetryType": "Logs", "Regions": regions, "AllRegions": true },
                }),
                "/UpdateTelemetryRule" => json!({
                    "RuleIdentifier": "scoped",
                    "Rule": { "TelemetryType": "Logs", "Regions": regions, "AllRegions": true },
                }),
                _ => json!({ "Regions": regions, "AllRegions": true }),
            };

            let (status, response) = call(&emulator, HOME_REGION, uri, &body).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400, got {status} {response:?}"
            );
            assert_eq!(
                error_code(&response),
                "ValidationException",
                "case {case:?}: expected ValidationException, got {response:?}"
            );
            let message = member(&response, "Message");
            assert_eq!(
                message, expected,
                "case {case:?}: expected Message {expected:?}, got {message:?}"
            );
        }
    }
}

// =============================================================================
// Rule 6 — the connector and enrichment refusals
// =============================================================================

/// A tenant, an application and a subscription id of the forms the Azure members fix,
/// so the creates below satisfy the modelled constraints and are refused for the reason
/// each case is about.
const TENANT_ID: &str = "11111111-2222-4333-8444-555555555555";
const CLIENT_ID: &str = "66666666-7777-4888-8999-aaaaaaaaaaaa";

/// A role ARN every connector create below carries.
const CONNECTOR_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/CloudWatchAzureConnector";

/// An AWS Config connector ARN of the form `AwsConfigConnectorArn` fixes.
const CONFIG_CONNECTOR_ARN: &str = "arn:aws:config:us-west-2:000000000000:connector/azure-tenant";

/// The smallest `CreateConnector` the model admits, under `name`.
fn connector_request(name: &str) -> Value {
    json!({
        "Name": name,
        "RoleArn": CONNECTOR_ROLE_ARN,
        "ConnectorConfiguration": {
            "Azure": { "TenantIdentifier": TENANT_ID, "ClientIdentifier": CLIENT_ID },
        },
    })
}

/// The smallest telemetry manifest the model admits, collecting `telemetry_type`.
fn manifest(telemetry_type: &str) -> Value {
    json!({
        "Source": {
            "Azure": [{
                "TelemetryTypes": [telemetry_type],
                "Scope": { "Subscriptions": { "All": {} } },
            }],
        },
    })
}

/// Create one connector in `region` and answer its id.
async fn connector_id(emulator: &Emulator, region: &str, name: &str) -> String {
    let (status, created) =
        call(emulator, region, "/CreateConnector", &connector_request(name)).await;
    assert_eq!(
        status, 201,
        "creating {name:?}: expected 201, got {status} {created:?}"
    );
    created
        .pointer("/Connector/Arn")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// How many connector records the shared store holds.
fn stored_connectors(emulator: &Emulator) -> usize {
    emulator
        .engine
        .state::<ComAmazonawsObservabilityadminObservabilityadminState>()
        .lock()
        .connectors
        .len()
}

/// A connector name is unique per region: a second create of the same name there is a
/// `ConflictException` with the fixed sentence that names the INPUT MEMBER which
/// carried it, it stores nothing, and the same name in another region is a different
/// connector.
#[tokio::test]
async fn a_second_connector_of_the_same_name_is_refused_and_stores_nothing() {
    let case = "the same name twice in one region";
    let emulator = emulator();
    connector_id(&emulator, HOME_REGION, "azure-prod").await;

    let (status, error_type, response) = call_with_headers(
        &emulator,
        HOME_REGION,
        "/CreateConnector",
        &connector_request("azure-prod"),
    )
    .await;
    assert_eq!(
        status, 409,
        "case {case:?}: expected 409, got {status} {response:?}"
    );
    assert_eq!(
        error_type.as_deref(),
        Some("ConflictException"),
        "case {case:?}: expected the x-amzn-errortype header, got {error_type:?}"
    );
    assert_eq!(
        member(&response, "Message"),
        "The specified Name already exists",
        "case {case:?}: expected the fixed sentence, got {response:?}"
    );
    assert_eq!(
        member(&response, "ResourceType"),
        "Name",
        "case {case:?}: expected the input member that carried the name, got {response:?}"
    );
    assert!(
        !member(&response, "Message").contains("azure-prod"),
        "case {case:?}: the submitted value is never spliced into the sentence, got \
         {response:?}"
    );
    assert_eq!(
        stored_connectors(&emulator),
        1,
        "case {case:?}: expected the refused create to store nothing, got {} records",
        stored_connectors(&emulator)
    );

    // Another regional endpoint's names are its own.
    connector_id(&emulator, OTHER_REGION, "azure-prod").await;
    assert_eq!(
        stored_connectors(&emulator),
        2,
        "case {:?}: expected the other region's create to be stored",
        "the same name in another region"
    );
}

/// A repeated `ClientToken` answers the connector the FIRST request created, and the
/// same token with different parameters — "including different tags" — is refused.
#[tokio::test]
async fn a_repeated_connector_client_token_is_idempotent_or_refused() {
    let emulator = emulator();
    let mut first = connector_request("azure-token");
    first["ClientToken"] = json!("token-one");
    let (status, created) = call(&emulator, HOME_REGION, "/CreateConnector", &first).await;
    assert_eq!(status, 201, "expected 201, got {status} {created:?}");

    // The same token with the same parameters is the same connector, not a second one.
    let (status, replay) = call(&emulator, HOME_REGION, "/CreateConnector", &first).await;
    assert_eq!(
        status, 201,
        "case {:?}: expected 201, got {status} {replay:?}",
        "the same token and the same parameters"
    );
    assert_eq!(
        replay, created,
        "case {:?}: expected the connector the first request created, got {replay:?}",
        "the same token and the same parameters"
    );
    assert_eq!(
        stored_connectors(&emulator),
        1,
        "case {:?}: expected one record, got {} records",
        "the same token and the same parameters",
        stored_connectors(&emulator)
    );

    // The rows differ in WHICH parameter the retry changed.
    let mut renamed = first.clone();
    renamed["Name"] = json!("azure-token-two");
    let mut rerolled = first.clone();
    rerolled["RoleArn"] = json!("arn:aws:iam::000000000000:role/Other");
    let mut tagged = first.clone();
    tagged["Tags"] = json!({ "team": "observability" });
    for (case, request) in [
        ("a different name", renamed),
        ("a different role", rerolled),
        ("different tags", tagged),
    ] {
        let (status, response) = call(&emulator, HOME_REGION, "/CreateConnector", &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} {response:?}"
        );
        assert_eq!(
            error_code(&response),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {response:?}"
        );
        assert_eq!(
            member(&response, "Message"),
            "The ClientToken was already used with different request parameters",
            "case {case:?}: expected the fixed sentence, got {response:?}"
        );
        assert_eq!(
            stored_connectors(&emulator),
            1,
            "case {case:?}: expected the refused create to store nothing, got {} records",
            stored_connectors(&emulator)
        );
    }
}

/// `ExpectedVersion` is the optimistic lock the member documents: a put that names a
/// version the store does not hold is a `ConflictException` naming both versions and
/// writes nothing, and a repeated `ClientToken` answers the stored version rather than
/// bumping it.
#[tokio::test]
async fn a_manifest_put_that_loses_the_version_race_is_refused_and_writes_nothing() {
    let emulator = emulator();
    let id = connector_id(&emulator, HOME_REGION, "azure-versioned").await;
    let (status, written) = call(
        &emulator,
        HOME_REGION,
        "/PutConnectorTelemetryManifest",
        &json!({ "ConnectorIdentifier": id, "Manifest": manifest("Metrics") }),
    )
    .await;
    assert_eq!(status, 200, "expected 200, got {status} {written:?}");

    // The rows differ in how far the expected version is from the stored one.
    for (case, expected) in [
        ("the version before the first put", 0),
        ("a version the store is past", 1_i64 - 1),
        ("a version the store has not reached", 7),
    ] {
        let (status, response) = call(
            &emulator,
            HOME_REGION,
            "/PutConnectorTelemetryManifest",
            &json!({
                "ConnectorIdentifier": id,
                "Manifest": manifest("ResourceLogs"),
                "ExpectedVersion": expected,
            }),
        )
        .await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected 409, got {status} {response:?}"
        );
        assert_eq!(
            error_code(&response),
            "ConflictException",
            "case {case:?}: expected ConflictException, got {response:?}"
        );
        assert_eq!(
            member(&response, "Message"),
            format!("The telemetry manifest version is 1, not the expected {expected}"),
            "case {case:?}: expected the sentence naming both versions, got {response:?}"
        );
        // Nothing was written: the stored manifest is still the first one.
        let (_, read) = call(
            &emulator,
            HOME_REGION,
            "/GetConnectorTelemetryManifest",
            &json!({ "ConnectorIdentifier": id }),
        )
        .await;
        assert_eq!(
            read.get("Version").and_then(Value::as_i64),
            Some(1),
            "case {case:?}: expected the refused put to leave the version alone, got {read:?}"
        );
        assert_eq!(
            read.get("Manifest"),
            Some(&manifest("Metrics")),
            "case {case:?}: expected the stored manifest to be untouched, got {read:?}"
        );
    }

    // A repeated token with the SAME manifest answers the stored version; with a
    // different one it is refused.
    let replayed = json!({
        "ConnectorIdentifier": id,
        "Manifest": manifest("FlowLogs"),
        "ClientToken": "manifest-token",
    });
    let (status, written) = call(
        &emulator,
        HOME_REGION,
        "/PutConnectorTelemetryManifest",
        &replayed,
    )
    .await;
    assert_eq!(status, 200, "expected 200, got {status} {written:?}");
    assert_eq!(
        written.get("Version").and_then(Value::as_i64),
        Some(2),
        "expected the second manifest to be version 2, got {written:?}"
    );
    let (status, again) = call(
        &emulator,
        HOME_REGION,
        "/PutConnectorTelemetryManifest",
        &replayed,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {:?}: expected 200, got {status} {again:?}",
        "the same token and the same manifest"
    );
    assert_eq!(
        again.get("Version").and_then(Value::as_i64),
        Some(2),
        "case {:?}: expected the stored version rather than a bump, got {again:?}",
        "the same token and the same manifest"
    );
    let (status, response) = call(
        &emulator,
        HOME_REGION,
        "/PutConnectorTelemetryManifest",
        &json!({
            "ConnectorIdentifier": id,
            "Manifest": manifest("Metrics"),
            "ClientToken": "manifest-token",
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {:?}: expected 400, got {status} {response:?}",
        "the same token and a different manifest"
    );
    assert_eq!(
        member(&response, "Message"),
        "The ClientToken was already used with different request parameters",
        "case {:?}: expected the fixed sentence, got {response:?}",
        "the same token and a different manifest"
    );
}

/// EVERY operation that resolves a `ConnectorIdentifier`, with the other members the
/// model requires of it filled in, so each request below is refused for the identifier
/// alone rather than for a member it left out. The required-member sets are the
/// model's: `smithy_query(query="operation",operation="GetConnector,DeleteConnector,\
/// GetConnectorTelemetryManifest,GetConnectorTelemetrySetup,\
/// PutConnectorTelemetryManifest,ListResourcesByConnector")` — `Manifest` is
/// `PutConnectorTelemetryManifest`'s second required member, `Selector` is
/// `ListResourcesByConnector`'s, and the other four take the identifier alone.
///
/// `query` names one variant of `AzureConnectorQuery`, so a row can ask the listing for
/// a different kind of inventory than the row before it.
fn connector_identifier_requests(identifier: &str, query: &str) -> Vec<(&'static str, Value)> {
    vec![
        ("/GetConnector", json!({ "ConnectorIdentifier": identifier })),
        (
            "/DeleteConnector",
            json!({ "ConnectorIdentifier": identifier }),
        ),
        (
            "/GetConnectorTelemetryManifest",
            json!({ "ConnectorIdentifier": identifier }),
        ),
        (
            "/GetConnectorTelemetrySetup",
            json!({ "ConnectorIdentifier": identifier }),
        ),
        (
            "/PutConnectorTelemetryManifest",
            json!({ "ConnectorIdentifier": identifier, "Manifest": manifest("Metrics") }),
        ),
        (
            "/ListResourcesByConnector",
            json!({
                "ConnectorIdentifier": identifier,
                "Selector": { "Azure": { query: {} } },
            }),
        ),
    ]
}

/// Every connector operation refuses an identifier that names no stored connector in
/// the region the request was signed for with the same fixed sentence, the same
/// `ResourceType` and the identifier the request carried in `ResourceId`, whichever of
/// the two forms `ConnectorIdentifier` admits it took and whatever else the body asked
/// for — the reporting reads, the delete, the manifest write and the inventory listing
/// alike.
#[tokio::test]
async fn an_identifier_that_names_no_connector_is_a_404_everywhere() {
    let emulator = emulator();
    let id = connector_id(&emulator, HOME_REGION, "azure-present").await;
    let arn =
        format!("arn:aws:observabilityadmin:{HOME_REGION}:{ACCOUNT}:connector/azure/{id}");

    // The rows differ in which field of the handle names nothing: the id, the region,
    // the account, the partition, or the resource type. Each also carries a different
    // `Selector` variant, so the sentence is shown not to follow from one body either;
    // the variants are the model's
    // (`smithy_query(query="shape",shape="AzureConnectorQuery")`) and every member
    // inside each of them is optional.
    let identifiers: Vec<(&str, String, &str, &str)> = vec![
        (
            "an id nothing was created under",
            "f".repeat(32),
            HOME_REGION,
            "ManagementGroups",
        ),
        (
            "the connector's own id from another region",
            id.clone(),
            OTHER_REGION,
            "Subscriptions",
        ),
        (
            "the connector's own ARN from another region",
            arn.clone(),
            OTHER_REGION,
            "ResourceTypes",
        ),
        (
            "an ARN naming the id in another region",
            format!("arn:aws:observabilityadmin:{OTHER_REGION}:{ACCOUNT}:connector/azure/{id}"),
            HOME_REGION,
            "Regions",
        ),
        (
            "an ARN of another account",
            format!("arn:aws:observabilityadmin:{HOME_REGION}:000000000001:connector/azure/{id}"),
            HOME_REGION,
            "ResourceIds",
        ),
        (
            "an ARN of another partition",
            format!("arn:aws-us-gov:observabilityadmin:{HOME_REGION}:{ACCOUNT}:connector/azure/{id}"),
            HOME_REGION,
            "EventHubs",
        ),
    ];

    for (case, identifier, region, query) in identifiers {
        for (uri, body) in connector_identifier_requests(&identifier, query) {
            let (status, response) = call(&emulator, region, uri, &body).await;
            assert_eq!(
                status, 404,
                "case {case:?} at {uri}: expected 404, got {status} {response:?}"
            );
            assert_eq!(
                error_code(&response),
                "ResourceNotFoundException",
                "case {case:?} at {uri}: expected ResourceNotFoundException, got {response:?}"
            );
            assert_eq!(
                member(&response, "Message"),
                "The specified connector does not exist.",
                "case {case:?} at {uri}: expected the fixed sentence, got {response:?}"
            );
            assert_eq!(
                member(&response, "ResourceType"),
                "Connector",
                "case {case:?} at {uri}: expected the resource's own API name, got {response:?}"
            );
            assert_eq!(
                member(&response, "ResourceId"),
                identifier,
                "case {case:?} at {uri}: expected the identifier the request carried, got \
                 {response:?}"
            );
        }
    }

    // The format the provider does not support is a different refusal: a 400 on a
    // connector that IS there.
    let (status, response) = call(
        &emulator,
        HOME_REGION,
        "/GetConnectorTelemetrySetup",
        &json!({ "ConnectorIdentifier": id, "Format": "TERRAFORM" }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {:?}: expected 400, got {status} {response:?}",
        "a format the provider does not support"
    );
    assert_eq!(
        error_code(&response),
        "ValidationException",
        "case {:?}: expected ValidationException, got {response:?}",
        "a format the provider does not support"
    );
}

/// An enrichment name is unique per region and each connector is used by one
/// enrichment, so a start that collides on either is a `ConflictException`; a stop of an
/// enrichment that is already stopped is one too, and an identifier naming no
/// enrichment is the modelled 404.
#[tokio::test]
async fn an_enrichment_start_or_stop_the_state_forbids_is_refused() {
    let emulator = emulator();
    let start = json!({
        "Name": "azure-enrichment",
        "TelemetrySourceConfiguration": {
            "Azure": { "AwsConfigConnectorArn": CONFIG_CONNECTOR_ARN },
        },
    });
    let (status, started) = call(
        &emulator,
        HOME_REGION,
        "/StartThirdPartyTelemetryEnrichment",
        &start,
    )
    .await;
    assert_eq!(status, 202, "expected 202, got {status} {started:?}");

    // The same name again.
    let (status, response) = call(
        &emulator,
        HOME_REGION,
        "/StartThirdPartyTelemetryEnrichment",
        &start,
    )
    .await;
    assert_eq!(
        status, 409,
        "case {:?}: expected 409, got {status} {response:?}",
        "the same name twice in one region"
    );
    assert_eq!(
        member(&response, "Message"),
        "The specified Name already exists",
        "case {:?}: expected the fixed sentence, got {response:?}",
        "the same name twice in one region"
    );

    // A different name on the SAME connector: each connector enriches once.
    let mut second = start.clone();
    second["Name"] = json!("azure-enrichment-two");
    let (status, response) = call(
        &emulator,
        HOME_REGION,
        "/StartThirdPartyTelemetryEnrichment",
        &second,
    )
    .await;
    assert_eq!(
        status, 409,
        "case {:?}: expected 409, got {status} {response:?}",
        "a second enrichment of one connector"
    );
    assert_eq!(
        member(&response, "Message"),
        "The specified connector is already used by another telemetry enrichment",
        "case {:?}: expected the fixed sentence, got {response:?}",
        "a second enrichment of one connector"
    );
    assert_eq!(
        member(&response, "ResourceId"),
        CONFIG_CONNECTOR_ARN,
        "case {:?}: expected the connector the request named, got {response:?}",
        "a second enrichment of one connector"
    );

    // A stop, then a second stop of the same enrichment.
    let (status, stopped) = call(
        &emulator,
        HOME_REGION,
        "/StopThirdPartyTelemetryEnrichment",
        &json!({ "TelemetryEnrichmentIdentifier": "azure-enrichment" }),
    )
    .await;
    assert_eq!(status, 202, "expected 202, got {status} {stopped:?}");
    let (status, response) = call(
        &emulator,
        HOME_REGION,
        "/StopThirdPartyTelemetryEnrichment",
        &json!({ "TelemetryEnrichmentIdentifier": "azure-enrichment" }),
    )
    .await;
    assert_eq!(
        status, 409,
        "case {:?}: expected 409, got {status} {response:?}",
        "a second stop"
    );
    assert_eq!(
        member(&response, "Message"),
        "The telemetry enrichment is already stopped",
        "case {:?}: expected the fixed sentence, got {response:?}",
        "a second stop"
    );

    // An identifier naming no enrichment, in each form the member admits.
    let arn = started
        .get("Arn")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let identifiers: Vec<(&str, String, &str)> = vec![
        (
            "a name nothing was started under",
            "no-such-enrichment".to_string(),
            HOME_REGION,
        ),
        (
            "the enrichment's own name from another region",
            "azure-enrichment".to_string(),
            OTHER_REGION,
        ),
        (
            "the enrichment's own ARN from another region",
            arn,
            OTHER_REGION,
        ),
    ];
    for (case, identifier, region) in identifiers {
        for uri in [
            "/GetThirdPartyTelemetryEnrichment",
            "/StopThirdPartyTelemetryEnrichment",
        ] {
            let (status, response) = call(
                &emulator,
                region,
                uri,
                &json!({ "TelemetryEnrichmentIdentifier": identifier }),
            )
            .await;
            assert_eq!(
                status, 404,
                "case {case:?} at {uri}: expected 404, got {status} {response:?}"
            );
            assert_eq!(
                member(&response, "Message"),
                "Telemetry enrichment not found",
                "case {case:?} at {uri}: expected the fixed sentence, got {response:?}"
            );
            assert_eq!(
                member(&response, "ResourceType"),
                "TelemetryEnrichment",
                "case {case:?} at {uri}: expected the resource's own API name, got {response:?}"
            );
        }
    }

    // A filter outside either enum's own value set is the modelled 400.
    for (case, filter) in [
        ("a status nothing reports", json!({ "Status": "Halted" })),
        (
            "a source the service does not have",
            json!({ "TelemetrySource": "GCP" }),
        ),
    ] {
        let (status, response) = call(
            &emulator,
            HOME_REGION,
            "/ListThirdPartyTelemetryEnrichments",
            &filter,
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} {response:?}"
        );
        assert_eq!(
            error_code(&response),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {response:?}"
        );
    }
}

/// Two identifiers of the form `AzureConnectorConfiguration`'s members admit (`@length`
/// 36..36 and the GUID `@pattern`), so a configuration carrying both breaks no rule.
const TENANT_IDENTIFIER: &str = "11111111-2222-3333-4444-555555555555";
const CLIENT_IDENTIFIER: &str = "66666666-7777-8888-9999-aaaaaaaaaaaa";

/// A connector identifier of the form `ConnectorIdentifier` admits (`^[a-z0-9]+$` or an
/// ARN), so a read carrying it is refused for the member under test and nothing else.
const CONNECTOR_IDENTIFIER: &str = "a1b2c3d4e5";

/// A `CreateConnector` body whose other members all satisfy the model, so a refusal of one
/// of them is a refusal of `configuration` alone.
fn connector_create(configuration: Value) -> Value {
    json!({
        "Name": "azure-connector",
        "RoleArn": ROLE_ARN,
        "ConnectorConfiguration": configuration,
    })
}

/// The configuration a create carries when it names the one provider the union declares,
/// with both identifiers the provider's shape requires.
fn azure_configuration() -> Value {
    json!({ "Azure": { "TenantIdentifier": TENANT_IDENTIFIER, "ClientIdentifier": CLIENT_IDENTIFIER } })
}

/// A `ListResourcesByConnector` body whose two required members are satisfied, so a refusal
/// of it is a refusal of the paging member alone. `Selector` names one variant of each union
/// it reaches, and every member inside the innermost one is optional.
fn resources_by_connector(max_results: Value) -> Value {
    json!({
        "ConnectorIdentifier": CONNECTOR_IDENTIFIER,
        "Selector": { "Azure": { "Subscriptions": {} } },
        "MaxResults": max_results,
    })
}

/// The sentence a constraint report carries: the LOWERCASE `message` member the framework
/// layer states its text under, which is what tells a client that layer answered rather than
/// one of this service's own modelled shapes (whose text is in `Message`).
fn reported(body: &Value) -> String {
    member(body, "message")
}

/// Every clause of this endpoint's constraint report about a member of the OPERATION'S OWN
/// input shape names that member's POSITION and never the value the request carried there,
/// whatever the rule that was broken. (The one clause that quotes its value at every depth is
/// the one about a collection member held to its own `@length`, driven beside the layer that
/// states it, `src/service/quoted_collections.rs`.)
///
/// The rows span the classes a clause can be about — a value above a declared maximum, below
/// a declared minimum, outside an enumerated type's value set, and longer than a declared
/// length — over two paging members with different bounds and two operations, so what is
/// pinned is the rendering rather than one member or one operation. The bounds and the value
/// set are the model's:
/// `smithy_query(query="operation",operation="ListConnectors,ListResourcesByConnector,\
/// GetConnectorTelemetrySetup,CreateConnector")`.
#[tokio::test]
async fn every_constraint_clause_for_an_input_member_states_the_position_alone() {
    let emulator = emulator();
    let over_long_name = "a".repeat(257);
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a page size above the maximum ListConnectors declares",
            "/ListConnectors",
            json!({ "MaxResults": 101 }),
            "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: \
             Member must have value less than or equal to 100"
                .to_string(),
        ),
        (
            "a page size below the minimum ListConnectors declares",
            "/ListConnectors",
            json!({ "MaxResults": 0 }),
            "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: \
             Member must have value greater than or equal to 1"
                .to_string(),
        ),
        (
            "a page size below the minimum ListResourcesByConnector declares",
            "/ListResourcesByConnector",
            resources_by_connector(json!(0)),
            "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: \
             Member must have value greater than or equal to 1"
                .to_string(),
        ),
        (
            "a page size above the maximum ListResourcesByConnector declares",
            "/ListResourcesByConnector",
            resources_by_connector(json!(1001)),
            "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: \
             Member must have value less than or equal to 1000"
                .to_string(),
        ),
        (
            "a setup format no value of the enum names",
            "/GetConnectorTelemetrySetup",
            json!({ "ConnectorIdentifier": CONNECTOR_IDENTIFIER, "Format": "TERRAFORM" }),
            "1 validation error detected: Value at 'format' failed to satisfy constraint: \
             Member must satisfy enum value set: [BICEP]"
                .to_string(),
        ),
        (
            "the enum's own value in the wrong case",
            "/GetConnectorTelemetrySetup",
            json!({ "ConnectorIdentifier": CONNECTOR_IDENTIFIER, "Format": "bicep" }),
            "1 validation error detected: Value at 'format' failed to satisfy constraint: \
             Member must satisfy enum value set: [BICEP]"
                .to_string(),
        ),
        (
            "a connector name longer than the model admits",
            "/CreateConnector",
            json!({
                "Name": over_long_name,
                "RoleArn": ROLE_ARN,
                "ConnectorConfiguration": azure_configuration(),
            }),
            "1 validation error detected: Value at 'name' failed to satisfy constraint: \
             Member must have length less than or equal to 256"
                .to_string(),
        ),
    ];
    for (case, uri, body, expected) in rows {
        let (status, response) = call(&emulator, HOME_REGION, uri, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} {response:?}"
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

/// The value sets the enumerated members of a telemetry rule declare, written out so a change
/// to the model is a failure here. In the model's own order:
/// `smithy_query(query="shape",shape="ResourceType,TelemetryType,TelemetrySourceType,\
/// DestinationType")`.
const RESOURCE_TYPE_VALUES: &[&str] = &[
    "AWS::EC2::Instance",
    "AWS::EC2::VPC",
    "AWS::Lambda::Function",
    "AWS::CloudTrail",
    "AWS::EKS::Cluster",
    "AWS::WAFv2::WebACL",
    "AWS::ElasticLoadBalancingV2::LoadBalancer",
    "AWS::Route53Resolver::ResolverEndpoint",
    "AWS::BedrockAgentCore::Runtime",
    "AWS::BedrockAgentCore::Browser",
    "AWS::BedrockAgentCore::CodeInterpreter",
    "AWS::BedrockAgentCore::Gateway",
    "AWS::BedrockAgentCore::Memory",
    "AWS::BedrockAgentCore::WorkloadIdentity",
    "AWS::BedrockAgentCore::PaymentManager",
    "AWS::SecurityHub::Hub",
    "AWS::CloudFront::Distribution",
    "AWS::SecurityHub::HubV2",
    "AWS::CloudWatch::OTelEnrichment",
    "AWS::MSK::Cluster",
    "AWS::S3::Bucket",
    "AWS::Bedrock::KnowledgeBase",
    "AWS::XRay::TransactionSearchConfig",
    "AWS::CloudWatchOmni",
    "AWS::NetworkFirewall::Firewall",
    "AWS::Config::ConfigurationRecorder",
];

/// The value set of `TelemetryType`, the one member a rule body must carry.
const TELEMETRY_TYPE_VALUES: &[&str] = &["Logs", "Metrics", "Traces", "Insights"];

/// The value set of `DestinationType`, carried under the rule's destination configuration.
const DESTINATION_TYPE_VALUES: &[&str] = &["cloud-watch-logs"];

/// The clause this endpoint states for a value outside `values`, written at `path` with the
/// value the request carried quoted into it.
fn enum_clause(path: &str, submitted: &str, values: &[&str]) -> String {
    format!(
        "1 validation error detected: Value '{submitted}' at '{path}' failed to satisfy \
         constraint: Member must satisfy enum value set: [{}]",
        values.join(", ")
    )
}

/// A clause about a member NESTED inside the body the request carried quotes the value that
/// member held: `Value '<value>' at '<member path>'`, so a body carrying several members of
/// one enumerated type says WHICH of them was refused.
///
/// The rows span what the rule generalises over: which member of the rule document was
/// refused and which enumerated type it targets, how deep the member sits (a member of the
/// rule, and one below the destination configuration it carries), the class of the
/// requirement broken (an enum value set and a declared maximum), the submitted value, and
/// the operation that took the request — a create and an update, which store the same body.
/// The value sets and the bound are the model's:
/// `smithy_query(query="shape",shape="TelemetryRule,TelemetryDestinationConfiguration")`.
#[tokio::test]
async fn a_clause_about_a_nested_member_quotes_the_value_it_carried() {
    let emulator = emulator();
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a resource type no value of the enum names",
            "/CreateTelemetryRule",
            json!({
                "RuleName": "nested-resource-type",
                "Rule": { "TelemetryType": "Logs", "ResourceType": "AWS::TotallyBogus::NotAResource" },
            }),
            enum_clause(
                "rule.resourceType",
                "AWS::TotallyBogus::NotAResource",
                RESOURCE_TYPE_VALUES,
            ),
        ),
        (
            "the enum's own value in the wrong case",
            "/CreateTelemetryRule",
            json!({
                "RuleName": "nested-resource-type-case",
                "Rule": { "TelemetryType": "Logs", "ResourceType": "aws::ec2::vpc" },
            }),
            enum_clause("rule.resourceType", "aws::ec2::vpc", RESOURCE_TYPE_VALUES),
        ),
        (
            "a telemetry type no value of the enum names",
            "/CreateTelemetryRule",
            json!({
                "RuleName": "nested-telemetry-type",
                "Rule": { "TelemetryType": "Dashboards" },
            }),
            enum_clause("rule.telemetryType", "Dashboards", TELEMETRY_TYPE_VALUES),
        ),
        (
            "a destination type no value of the enum names",
            "/CreateTelemetryRule",
            json!({
                "RuleName": "nested-destination-type",
                "Rule": {
                    "TelemetryType": "Logs",
                    "DestinationConfiguration": { "DestinationType": "s3" },
                },
            }),
            enum_clause(
                "rule.destinationConfiguration.destinationType",
                "s3",
                DESTINATION_TYPE_VALUES,
            ),
        ),
        (
            "a retention above the maximum the destination configuration declares",
            "/CreateTelemetryRule",
            json!({
                "RuleName": "nested-retention",
                "Rule": {
                    "TelemetryType": "Logs",
                    "DestinationConfiguration": { "RetentionInDays": 3654 },
                },
            }),
            "1 validation error detected: Value '3654' at \
             'rule.destinationConfiguration.retentionInDays' failed to satisfy constraint: \
             Member must have value less than or equal to 3653"
                .to_string(),
        ),
        (
            "an update carrying a resource type no value of the enum names",
            "/UpdateTelemetryRule",
            json!({
                "RuleIdentifier": "nested-resource-type",
                "Rule": { "TelemetryType": "Logs", "ResourceType": "AWS::TotallyBogus::NotAResource" },
            }),
            enum_clause(
                "rule.resourceType",
                "AWS::TotallyBogus::NotAResource",
                RESOURCE_TYPE_VALUES,
            ),
        ),
    ];
    for (case, uri, body, expected) in rows {
        let (status, response) = call(&emulator, HOME_REGION, uri, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} {response:?}"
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

/// A member the request left out is stated at the position the request would have written it
/// under — every container it sits inside named, the VARIANT of a union among them — and
/// EVERY one of them is stated, however many the request omitted.
///
/// The rows span what the rule generalises over: how many members were omitted, how deep they
/// sit (a member of the operation's own input shape, and one reached through a union
/// variant), and which operation took the request. The required members are the model's:
/// `smithy_query(query="operation",operation="CreateConnector,CreateTelemetryRule")` and
/// `smithy_query(query="shape",shape="ConnectorConfiguration,AzureConnectorConfiguration")`.
#[tokio::test]
async fn every_omitted_member_is_stated_where_the_request_would_carry_it() {
    let emulator = emulator();
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "both identifiers the provider requires, omitted",
            "/CreateConnector",
            connector_create(json!({ "Azure": {} })),
            "2 validation errors detected: Value at \
             'connectorConfiguration.azure.clientIdentifier' failed to satisfy constraint: \
             Member must not be null; Value at \
             'connectorConfiguration.azure.tenantIdentifier' failed to satisfy constraint: \
             Member must not be null"
                .to_string(),
        ),
        (
            "the client identifier alone, omitted",
            "/CreateConnector",
            connector_create(json!({ "Azure": { "TenantIdentifier": TENANT_IDENTIFIER } })),
            "1 validation error detected: Value at \
             'connectorConfiguration.azure.clientIdentifier' failed to satisfy constraint: \
             Member must not be null"
                .to_string(),
        ),
        (
            "the tenant identifier alone, omitted",
            "/CreateConnector",
            connector_create(json!({ "Azure": { "ClientIdentifier": CLIENT_IDENTIFIER } })),
            "1 validation error detected: Value at \
             'connectorConfiguration.azure.tenantIdentifier' failed to satisfy constraint: \
             Member must not be null"
                .to_string(),
        ),
        (
            "two members of the create's own input shape, omitted",
            "/CreateConnector",
            json!({ "ConnectorConfiguration": azure_configuration() }),
            "2 validation errors detected: Value at 'name' failed to satisfy constraint: \
             Member must not be null; Value at 'roleArn' failed to satisfy constraint: \
             Member must not be null"
                .to_string(),
        ),
        (
            "both members a telemetry-rule create requires, omitted",
            "/CreateTelemetryRule",
            json!({}),
            "2 validation errors detected: Value at 'rule' failed to satisfy constraint: \
             Member must not be null; Value at 'ruleName' failed to satisfy constraint: \
             Member must not be null"
                .to_string(),
        ),
    ];
    for (case, uri, body, expected) in rows {
        let (status, response) = call(&emulator, HOME_REGION, uri, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} {response:?}"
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

/// A create that names no supported provider is refused with the service's OWN
/// `ValidationException`: the fixed sentence under the capital-`M` `Message` the shape
/// declares, with nothing of the request in it and no clause of the constraint report.
///
/// The rows span the ways a request can name no provider the union declares: the member set
/// to no variant at all, and set to one the service does not support.
#[tokio::test]
async fn a_create_naming_no_supported_provider_states_the_services_own_sentence() {
    let emulator = emulator();
    let rows: Vec<(&str, Value)> = vec![
        ("no variant at all", json!({})),
        (
            "a provider the service does not support",
            json!({ "Gcp": { "ProjectIdentifier": "telemetry" } }),
        ),
    ];
    for (case, configuration) in rows {
        let (status, response) = call(
            &emulator,
            HOME_REGION,
            "/CreateConnector",
            &connector_create(configuration),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} {response:?}"
        );
        assert_eq!(
            error_code(&response),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {response:?}"
        );
        assert_eq!(
            member(&response, "Message"),
            "Exactly one supported provider configuration must be set.",
            "case {case:?}: expected the fixed sentence, got {response:?}"
        );
        assert_eq!(
            reported(&response),
            "<absent>",
            "case {case:?}: expected no framework constraint report beside it, got {response:?}"
        );
    }
}

/// The report is stated for what the model refuses and for nothing else: a request whose
/// values all sit inside their declared bounds reaches the operation that serves it, which
/// answers it in its own words.
///
/// The rows are each paging member at both of its own published bounds, which is where an
/// off-by-one in the check would show, plus the member left out altogether. A read whose
/// connector no record answers is served all the same: its 404 is the HANDLER's answer, which
/// is what shows the request got past the door.
#[tokio::test]
async fn a_request_inside_every_declared_bound_is_served() {
    let emulator = emulator();
    let rows: Vec<(&str, &str, Value, u16)> = vec![
        (
            "the smallest page ListConnectors admits",
            "/ListConnectors",
            json!({ "MaxResults": 1 }),
            200,
        ),
        (
            "the largest page ListConnectors admits",
            "/ListConnectors",
            json!({ "MaxResults": 100 }),
            200,
        ),
        ("no page size at all", "/ListConnectors", json!({}), 200),
        (
            "the smallest page ListResourcesByConnector admits",
            "/ListResourcesByConnector",
            resources_by_connector(json!(1)),
            404,
        ),
        (
            "the largest page ListResourcesByConnector admits",
            "/ListResourcesByConnector",
            resources_by_connector(json!(1000)),
            404,
        ),
    ];
    for (case, uri, body, expected) in rows {
        let (status, response) = call(&emulator, HOME_REGION, uri, &body).await;
        assert_eq!(
            status, expected,
            "case {case:?}: expected the request to be served with {expected}, got {status} \
             {response:?}"
        );
        assert_ne!(
            error_code(&response),
            "ValidationException",
            "case {case:?}: expected no constraint refusal, got {response:?}"
        );
    }
}

/// A create the model admits is still served through the door: the connector it stores is
/// read back through `GetConnector`, so the refusals above cannot be a layer that refuses
/// everything.
#[tokio::test]
async fn a_create_the_model_admits_reaches_the_handler() {
    let emulator = emulator();
    let (status, created) = call(
        &emulator,
        HOME_REGION,
        "/CreateConnector",
        &connector_create(azure_configuration()),
    )
    .await;
    assert_eq!(status, 201, "expected 201, got {status} {created:?}");
    let arn = created
        .get("Connector")
        .and_then(|connector| connector.get("Arn"))
        .and_then(Value::as_str)
        .unwrap_or("<absent>")
        .to_string();
    let (status, read) = call(
        &emulator,
        HOME_REGION,
        "/GetConnector",
        &json!({ "ConnectorIdentifier": arn }),
    )
    .await;
    assert_eq!(status, 200, "expected 200, got {status} {read:?}");
    assert_eq!(
        read.get("Connector")
            .and_then(|connector| connector.get("Arn"))
            .and_then(Value::as_str)
            .unwrap_or("<absent>"),
        arn,
        "case {:?}: expected the stored connector, got {read:?}",
        "a create the model admits"
    );
}
