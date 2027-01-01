// SPDX-License-Identifier: CC0-1.0

//! The OVERRIDE CONFIGURATION a DataAutomationProject reports back.
//!
//! THE RULE under test: a project read reports the configuration the project was created
//! (or last updated) with, member for member — every member of the modelled
//! `OverrideConfiguration` tree that a write accepted reappears, with the value the write
//! carried, on a later `GetDataAutomationProject`. A write never silently keeps part of a
//! block and drops the rest.
//!
//! The suites are TABLE-driven along what that rule generalises over: which modality block
//! of `OverrideConfiguration` carries the member (`document`, `image`, `video`, `audio`,
//! plus `modalityRouting`, the members
//! `smithy_query(query="shape",shape="OverrideConfiguration")` declares), and the value each
//! leaf takes out of its own modelled enum — `State`
//! (`smithy_query(shape="State")` -> `["ENABLED", "DISABLED"]`),
//! `SensitiveDataDetectionMode` -> `["DETECTION", "DETECTION_AND_REDACTION"]`,
//! `SensitiveDataDetectionScopeType` -> `["STANDARD", "CUSTOM"]`, `PIIRedactionMaskMode`
//! -> `["PII", "ENTITY_TYPE"]`, `PIIEntityType` (32 values, of which the rows below draw
//! several), and `DesiredModality` -> `["IMAGE", "DOCUMENT", "AUDIO", "VIDEO"]`.
//!
//! Each case drives the real `restJson1` wire path, so request parsing, the handler, state
//! and response serialization are all exercised as an AWS SDK client would.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_bedrockdataautomation_amazonbedrockkeystonebuildtimeservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{assert_json_contains, encode_label, string_at};

/// The region every case signs for.
const REGION: &str = "us-east-1";

fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTKEY/20240101/{REGION}/bedrock/aws4_request, \
         SignedHeaders=host, Signature=0123456789abcdef"
    )
}

fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "bedrock-data-automation.amazonaws.com")
        .header("content-type", "application/json")
        .header("authorization", authorization())
        .body(Bytes::from(
            serde_json::to_vec(body).expect("serializable body"),
        ))
        .expect("a valid test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let decoded = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, decoded)
}

/// `CreateDataAutomationProject`, per its modelled `@http`
/// `{method: PUT, uri: /data-automation-projects/, code: 201}`; returns the `projectArn`.
async fn create_project(router: &MultiServiceRouter, body: &Value, case: &str) -> String {
    let (status, payload) = call(router, "PUT", "/data-automation-projects/", body).await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected CreateDataAutomationProject 201, got {status} with {payload:?}"
    );
    string_at(&payload, "projectArn", case)
}

/// `UpdateDataAutomationProject`, per its modelled `@http`
/// `{method: PUT, uri: /data-automation-projects/{projectArn}/, code: 200}`.
async fn update_project(router: &MultiServiceRouter, arn: &str, body: &Value, case: &str) {
    let uri = format!("/data-automation-projects/{}/", encode_label(arn));
    let (status, payload) = call(router, "PUT", &uri, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected UpdateDataAutomationProject 200, got {status} with {payload:?}"
    );
}

/// The `project` a successful `GetDataAutomationProject` carries, per its modelled `@http`
/// `{method: POST, uri: /data-automation-projects/{projectArn}/}`.
async fn read_project(router: &MultiServiceRouter, arn: &str, case: &str) -> Value {
    let uri = format!("/data-automation-projects/{}/", encode_label(arn));
    let (status, payload) = call(router, "POST", &uri, &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetDataAutomationProject 200, got {status} with {payload:?}"
    );
    payload.get("project").cloned().unwrap_or_else(|| {
        panic!("case {case:?}: GetDataAutomationProject returned no project: {payload:?}")
    })
}

/// One `sensitiveDataConfiguration`, as `smithy_query(shape="SensitiveDataConfiguration")`
/// lays it out: the `@required` `detectionMode`, the `detectionScope` list and the PII
/// entities configuration with its own two members.
fn sensitive_data(
    detection_mode: &str,
    detection_scope: &[&str],
    pii_entity_types: &[&str],
    redaction_mask_mode: &str,
) -> Value {
    json!({
        "detectionMode": detection_mode,
        "detectionScope": detection_scope,
        "piiEntitiesConfiguration": {
            "piiEntityTypes": pii_entity_types,
            "redactionMaskMode": redaction_mask_mode,
        },
    })
}

/// The `overrideConfiguration` rows: one per way a well-formed override differs, spanning
/// every modality block and every leaf value drawn from its own modelled enum.
fn override_rows() -> Vec<(&'static str, Value)> {
    vec![
        (
            "audio: modality processing on, with PII redaction by entity type",
            json!({
                "audio": {
                    "modalityProcessing": { "state": "ENABLED" },
                    "languageConfiguration": {
                        "inputLanguages": ["EN"],
                        "generativeOutputLanguage": "EN",
                        "identifyMultipleLanguages": true,
                    },
                    "sensitiveDataConfiguration": sensitive_data(
                        "DETECTION_AND_REDACTION",
                        &["STANDARD"],
                        &["NAME", "US_SOCIAL_SECURITY_NUMBER"],
                        "ENTITY_TYPE",
                    ),
                },
            }),
        ),
        (
            "audio: modality processing off, detection only, masked as PII",
            json!({
                "audio": {
                    "modalityProcessing": { "state": "DISABLED" },
                    "sensitiveDataConfiguration": sensitive_data(
                        "DETECTION",
                        &["STANDARD", "CUSTOM"],
                        &["ALL"],
                        "PII",
                    ),
                },
            }),
        ),
        (
            "document: splitter beside modality processing and UK-scoped PII",
            json!({
                "document": {
                    "splitter": { "state": "ENABLED" },
                    "modalityProcessing": { "state": "ENABLED" },
                    "sensitiveDataConfiguration": sensitive_data(
                        "DETECTION_AND_REDACTION",
                        &["CUSTOM"],
                        &["UK_NATIONAL_INSURANCE_NUMBER"],
                        "ENTITY_TYPE",
                    ),
                },
            }),
        ),
        (
            "image and video: modality processing on both, PII on the image",
            json!({
                "image": {
                    "modalityProcessing": { "state": "DISABLED" },
                    "sensitiveDataConfiguration": sensitive_data(
                        "DETECTION",
                        &["STANDARD"],
                        &["EMAIL", "PHONE", "ADDRESS"],
                        "PII",
                    ),
                },
                "video": {
                    "modalityProcessing": { "state": "ENABLED" },
                },
            }),
        ),
        (
            "every modality block at once, plus modality routing",
            json!({
                "document": { "modalityProcessing": { "state": "DISABLED" } },
                "image": { "modalityProcessing": { "state": "ENABLED" } },
                "video": { "modalityProcessing": { "state": "DISABLED" } },
                "audio": {
                    "modalityProcessing": { "state": "ENABLED" },
                    "sensitiveDataConfiguration": sensitive_data(
                        "DETECTION_AND_REDACTION",
                        &["STANDARD"],
                        &["CREDIT_DEBIT_CARD_NUMBER"],
                        "ENTITY_TYPE",
                    ),
                },
                "modalityRouting": {
                    "jpeg": "IMAGE",
                    "png": "DOCUMENT",
                    "mp4": "VIDEO",
                    "mov": "AUDIO",
                },
            }),
        ),
    ]
}

/// The create body one row sends: the `@required` `standardOutputConfiguration` plus the
/// row's override configuration.
fn create_body(index: usize, override_configuration: &Value) -> Value {
    json!({
        "projectName": format!("override-round-trip-{index}"),
        "standardOutputConfiguration": {},
        "overrideConfiguration": override_configuration,
    })
}

/// RULE: every member of the override configuration a CREATE carried reappears on the
/// project read, with the value the create carried.
#[tokio::test]
async fn a_project_read_reports_the_override_configuration_its_create_carried() {
    let router = emulator();
    for (index, (case, specified)) in override_rows().into_iter().enumerate() {
        let arn = create_project(&router, &create_body(index, &specified), case).await;
        let project = read_project(&router, &arn, case).await;
        let reported = project.get("overrideConfiguration").unwrap_or_else(|| {
            panic!("case {case:?}: no overrideConfiguration read back: {project:?}")
        });
        assert_json_contains(reported, &specified, case, "overrideConfiguration");
    }
}

/// RULE: the same holds for an UPDATE — the project takes exactly the override
/// configuration the update carried, and the read reports it member for member.
#[tokio::test]
async fn a_project_read_reports_the_override_configuration_its_update_carried() {
    let router = emulator();
    for (index, (case, specified)) in override_rows().into_iter().enumerate() {
        // Created with a DIFFERENT override than the update applies, so what the read
        // reports can only have come from the update.
        let arn = create_project(
            &router,
            &create_body(100 + index, &json!({ "document": { "splitter": { "state": "ENABLED" } } })),
            case,
        )
        .await;
        update_project(
            &router,
            &arn,
            &json!({
                "standardOutputConfiguration": {},
                "overrideConfiguration": specified,
            }),
            case,
        )
        .await;
        let project = read_project(&router, &arn, case).await;
        let reported = project.get("overrideConfiguration").unwrap_or_else(|| {
            panic!("case {case:?}: no overrideConfiguration read back: {project:?}")
        });
        assert_json_contains(reported, &specified, case, "overrideConfiguration");
    }
}

/// The modality blocks of `OverrideConfiguration` that carry a `modalityProcessing`
/// member, from `smithy_query(query="shape",shape="OverrideConfiguration")` and the four
/// per-modality override shapes it names.
const MODALITY_BLOCKS: [&str; 4] = ["document", "image", "video", "audio"];

/// RULE: a modality the project OVERRODE is reported with the modality-processing state it
/// will be processed under — the state the write named, or the service's default where the
/// write named none — and a modality the project did not override carries no such setting.
#[tokio::test]
async fn an_overridden_modality_reports_the_processing_state_it_runs_under() {
    let router = emulator();

    // (case, the `modalityProcessing` the write puts in the block, the state reported)
    // The states are every value of `State` (`smithy_query(shape="State")` ->
    // `["ENABLED", "DISABLED"]`) plus the two silent forms: an empty block, and a block the
    // write filled with another member only.
    let rows: [(&str, Value, &str); 4] = [
        ("processing turned on", json!({ "state": "ENABLED" }), "ENABLED"),
        ("processing turned off", json!({ "state": "DISABLED" }), "DISABLED"),
        ("an empty processing block", json!({}), "ENABLED"),
        ("no processing block at all", Value::Null, "ENABLED"),
    ];

    let mut index = 400;
    for block in MODALITY_BLOCKS {
        for (row, processing, expected) in &rows {
            let case = format!("{block}: {row}");
            let mut specified = json!({ block: {} });
            if !processing.is_null() {
                specified[block]["modalityProcessing"] = processing.clone();
            }
            index += 1;
            let arn = create_project(&router, &create_body(index, &specified), &case).await;
            let project = read_project(&router, &arn, &case).await;
            let reported = project
                .get("overrideConfiguration")
                .cloned()
                .unwrap_or(Value::Null);
            assert_eq!(
                reported.pointer(&format!("/{block}/modalityProcessing/state")),
                Some(&json!(expected)),
                "case {case:?}: expected modalityProcessing {expected:?}, got {reported:?}"
            );
        }
    }
}

/// RULE: a modality the project did NOT override reports no modality-processing setting —
/// there is no override of that modality to report.
#[tokio::test]
async fn a_modality_the_project_did_not_override_reports_no_processing_state() {
    let router = emulator();

    // (case, the override configuration the create carries)
    let rows: [(&str, Option<Value>); 3] = [
        ("no overrideConfiguration at all", None),
        ("an empty overrideConfiguration", Some(json!({}))),
        (
            "only the audio modality overridden",
            Some(json!({ "audio": { "modalityProcessing": { "state": "DISABLED" } } })),
        ),
    ];

    for (index, (case, specified)) in rows.into_iter().enumerate() {
        let mut body = json!({
            "projectName": format!("unoverridden-modality-{index}"),
            "standardOutputConfiguration": {},
        });
        if let Some(configuration) = &specified {
            body["overrideConfiguration"] = configuration.clone();
        }
        let arn = create_project(&router, &body, case).await;
        let project = read_project(&router, &arn, case).await;
        let reported = project
            .get("overrideConfiguration")
            .cloned()
            .unwrap_or(Value::Null);
        let overridden: Vec<&str> = specified
            .as_ref()
            .and_then(Value::as_object)
            .map(|blocks| {
                MODALITY_BLOCKS
                    .into_iter()
                    .filter(|block| blocks.contains_key(*block))
                    .collect()
            })
            .unwrap_or_default();
        for block in MODALITY_BLOCKS {
            let processing = reported.pointer(&format!("/{block}/modalityProcessing"));
            if overridden.contains(&block) {
                assert!(
                    processing.is_some(),
                    "case {case:?}: {block} was overridden, so its processing state must be \
                     reported: {reported:?}"
                );
            } else {
                assert_eq!(
                    processing, None,
                    "case {case:?}: {block} was not overridden, so it carries no processing \
                     state: {reported:?}"
                );
            }
        }
    }
}

/// RULE: a PII entities configuration the project specified is reported with the mask mode
/// its detected entities will be redacted with — the mode the write named, or the service's
/// default where it named none.
#[tokio::test]
async fn a_specified_pii_configuration_reports_the_mask_mode_it_redacts_with() {
    let router = emulator();

    // (case, the `redactionMaskMode` the write names, the mode reported). The modes are
    // every value of `PIIRedactionMaskMode`
    // (`smithy_query(shape="PIIRedactionMaskMode")` -> `["PII", "ENTITY_TYPE"]`) plus the
    // silent form.
    let rows: [(&str, Option<&str>, &str); 3] = [
        ("masked with the entity type", Some("ENTITY_TYPE"), "ENTITY_TYPE"),
        ("masked as PII", Some("PII"), "PII"),
        ("no mask mode named", None, "ENTITY_TYPE"),
    ];

    let mut index = 500;
    for (row, named, expected) in rows {
        for detection_mode in ["DETECTION", "DETECTION_AND_REDACTION"] {
            let case = format!("{row}, {detection_mode}");
            let mut pii = json!({ "piiEntityTypes": ["NAME", "US_PASSPORT_NUMBER"] });
            if let Some(mode) = named {
                pii["redactionMaskMode"] = json!(mode);
            }
            let specified = json!({
                "audio": {
                    "sensitiveDataConfiguration": {
                        "detectionMode": detection_mode,
                        "piiEntitiesConfiguration": pii,
                    },
                },
            });
            index += 1;
            let arn = create_project(&router, &create_body(index, &specified), &case).await;
            let project = read_project(&router, &arn, &case).await;
            let reported = project
                .get("overrideConfiguration")
                .cloned()
                .unwrap_or(Value::Null);
            assert_eq!(
                reported.pointer(
                    "/audio/sensitiveDataConfiguration/piiEntitiesConfiguration/\
                     redactionMaskMode"
                ),
                Some(&json!(expected)),
                "case {case:?}: expected redactionMaskMode {expected:?}, got {reported:?}"
            );
            // The entity types the write named are reported unchanged beside it.
            assert_eq!(
                reported.pointer(
                    "/audio/sensitiveDataConfiguration/piiEntitiesConfiguration/piiEntityTypes"
                ),
                Some(&json!(["NAME", "US_PASSPORT_NUMBER"])),
                "case {case:?}: the entity types the write named must be reported: {reported:?}"
            );
        }
    }
}

/// RULE: a project that specified no sensitive-data configuration reports none — the block
/// has no default to materialise, because its `detectionMode` is `@required`.
#[tokio::test]
async fn a_project_without_sensitive_data_configuration_reports_none() {
    let router = emulator();
    let case = "an audio override without sensitive data detection";
    let specified = json!({ "audio": { "modalityProcessing": { "state": "ENABLED" } } });
    let arn = create_project(&router, &create_body(600, &specified), case).await;
    let project = read_project(&router, &arn, case).await;
    let reported = project
        .get("overrideConfiguration")
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        reported.pointer("/audio/sensitiveDataConfiguration"),
        None,
        "case {case:?}: no sensitive data configuration was specified, so none is \
         reported: {reported:?}"
    );
}

/// RULE: reading the project reports, it does not rewrite — two reads of one project
/// answer with the same override configuration.
#[tokio::test]
async fn reading_the_override_configuration_changes_nothing() {
    let router = emulator();
    let (case, specified) = override_rows()
        .into_iter()
        .next()
        .expect("at least one override row");
    let arn = create_project(&router, &create_body(200, &specified), case).await;
    let first = read_project(&router, &arn, case).await;
    let second = read_project(&router, &arn, case).await;
    assert_eq!(
        first.get("overrideConfiguration"),
        second.get("overrideConfiguration"),
        "case {case:?}: two reads must report the same override configuration, got \
         {first:?} then {second:?}"
    );
}
