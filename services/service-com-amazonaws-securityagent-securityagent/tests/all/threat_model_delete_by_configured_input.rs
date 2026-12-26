// SPDX-License-Identifier: CC0-1.0

//! A threat model is stored, read back and deleted the SAME way whichever of the inputs the
//! analysis reads configured it, end to end over the wire through the real router
//! (`crate::support`).
//!
//! The rule this suite owns: `CreateThreatModel` stores a configuration that names at least
//! one input the analysis reads — `scopeDocs`, `assets.sourceCode` or
//! `assets.integratedRepositories` — and the record it wrote is one `BatchGetThreatModels`
//! resolves and `BatchDeleteThreatModels` removes, whichever of those paths carried the
//! configuration and whatever else it carries beside them. So which member a caller
//! configured a threat model through decides nothing about whether the service can store,
//! read or delete it.
//!
//! `tests/all/threat_model_analysable_inputs.rs` owns WHICH inputs satisfy the rule and the
//! sentence a configuration naming none is refused with; this suite takes the configurations
//! that rule accepts and drives each one all the way to a delete, because the create rule and
//! the delete path are reached by every caller together.
//!
//! The rows span the class: each accepted path alone, the three at once, and an accepted path
//! beside a list the analysis does not read.

use serde_json::{json, Value};
use service_com_amazonaws_securityagent_securityagent::state::THREAT_MODEL_NOT_FOUND;

use crate::support::{
    emulator, failures, member, ok, resolved_ids, scope_documents_as_reported, strings,
    threat_model_title,
};

/// The IAM role the agent space of this suite associates with itself
/// (`AWSResources$iamRoles`), and so the role a threat model created in it may run as.
const LISTED_ROLE: &str = "arn:aws:iam::000000000000:role/SecurityAgentThreatModel";

/// The `(threatModelId, reason)` pairs a `failed` list reports, in order.
fn failed_pairs(payload: &Value, case: &str) -> Vec<(String, String)> {
    failures(payload, "threatModelId", case)
}

/// The ids a `BatchGetThreatModels` payload resolved, read off the records it reported.
fn resolved(payload: &Value, case: &str) -> Vec<String> {
    resolved_ids(payload, "threatModels", "threatModelId", case)
}

/// RULE: a configuration naming at least one of the inputs the analysis reads is stored, the
/// stored record reports back every input it was configured with, a batch delete of its id
/// removes it from the one record every threat model operation shares, and a second delete of
/// that id reports it as one the space no longer holds — whichever accepted path configured
/// it.
#[tokio::test]
async fn a_model_configured_through_any_accepted_input_is_stored_read_and_deleted() {
    let router = emulator();
    let created = ok(
        &router,
        "CreateAgentSpace",
        &json!({
            "name": "threat-model-input-forms",
            "awsResources": {"iamRoles": [LISTED_ROLE]},
        }),
        "seed",
    )
    .await;
    let agent_space_id =
        member(&created, "agentSpaceId").expect("CreateAgentSpace returns an agentSpaceId");

    // Entry forms from the shapes the members target (`smithy_query(query="shape",
    // shape="Assets,SourceCodeRepository,IntegratedRepository,DocumentInfo,Endpoint",
    // model_path="services/service-com-amazonaws-securityagent-securityagent/smithy-model/\
    // com-amazonaws-securityagent-securityagent.json")`).
    let source_code = json!([{"s3Location": "s3://sec-agent/service.zip"}]);
    let integrated = json!([{"integrationId": "int-7", "providerResourceId": "repo-42"}]);
    let scope_docs = json!([{"s3Location": "s3://sec-agent/scope.md"}]);
    let endpoints = json!([{"uri": "https://alpha.example.com/api"}]);

    // Each row is a configuration the input rule accepts, named by the paths it carries; the
    // members the stored record must report back are read out of the configuration itself
    // below, so a row states the request and nothing twice.
    let rows: Vec<(&str, Value)> = vec![
        (
            "sourceCode alone",
            json!({"assets": {"sourceCode": source_code}}),
        ),
        (
            "integratedRepositories alone",
            json!({"assets": {"integratedRepositories": integrated}}),
        ),
        ("scopeDocs alone", json!({"scopeDocs": scope_docs})),
        (
            "every accepted input at once",
            json!({
                "assets": {"sourceCode": source_code, "integratedRepositories": integrated},
                "scopeDocs": scope_docs,
            }),
        ),
        (
            "an accepted input beside a list the analysis does not read",
            json!({"assets": {"sourceCode": source_code, "endpoints": endpoints}}),
        ),
    ];

    for (case, configuration) in rows {
        let mut request = configuration.clone();
        request["agentSpaceId"] = json!(agent_space_id);
        request["title"] = json!(threat_model_title(&format!("deletable {case}")));
        request["serviceRole"] = json!(LISTED_ROLE);

        let created = ok(&router, "CreateThreatModel", &request, case).await;
        let id = member(&created, "threatModelId")
            .unwrap_or_else(|| panic!("case {case:?}: the create returned no threatModelId"));

        // Stored, not merely echoed: the read of the minted id reports the record, carrying
        // every input the configuration named.
        let before = ok(
            &router,
            "BatchGetThreatModels",
            &json!({"agentSpaceId": agent_space_id, "threatModelIds": [id]}),
            case,
        )
        .await;
        assert_eq!(
            resolved(&before, case),
            vec![id.clone()],
            "case {case:?}: expected the stored model to read back, got {before}"
        );
        let stored = before["threatModels"][0].clone();
        for (path, expected) in [
            ("sourceCode", configuration.pointer("/assets/sourceCode")),
            (
                "integratedRepositories",
                configuration.pointer("/assets/integratedRepositories"),
            ),
            ("endpoints", configuration.pointer("/assets/endpoints")),
        ] {
            let Some(expected) = expected else { continue };
            assert_eq!(
                stored.pointer(&format!("/assets/{path}")),
                Some(expected),
                "case {case:?}: expected the stored assets.{path} to be {expected}, got {stored}"
            );
        }
        if let Some(supplied) = configuration.get("scopeDocs") {
            // Reported RESOLVED: each entry carries the location of the S3 object it names
            // and what the document is there for, beside what the request supplied.
            let expected = scope_documents_as_reported(supplied);
            assert_eq!(
                stored.get("scopeDocs"),
                Some(&expected),
                "case {case:?}: expected the stored scopeDocs to be {expected}, got {stored}"
            );
        }

        // The delete removes exactly that record, reported under `deleted` with nothing
        // failed.
        let deleted = ok(
            &router,
            "BatchDeleteThreatModels",
            &json!({"agentSpaceId": agent_space_id, "threatModelIds": [id]}),
            case,
        )
        .await;
        assert_eq!(
            strings(&deleted, "deleted", case),
            vec![id.clone()],
            "case {case:?}: expected the model to be reported deleted, got {deleted}"
        );
        assert_eq!(
            failed_pairs(&deleted, case),
            Vec::new(),
            "case {case:?}: expected nothing to fail the delete, got {deleted}"
        );

        // Gone from the store every threat model operation shares: the read no longer
        // resolves the id, and a second delete reports it as one the space does not hold.
        let after = ok(
            &router,
            "BatchGetThreatModels",
            &json!({"agentSpaceId": agent_space_id, "threatModelIds": [id]}),
            case,
        )
        .await;
        assert_eq!(
            resolved(&after, case),
            Vec::<String>::new(),
            "case {case:?}: expected the deleted model to resolve to nothing, got {after}"
        );
        assert_eq!(
            strings(&after, "notFound", case),
            vec![id.clone()],
            "case {case:?}: expected the deleted id to be reported not found, got {after}"
        );
        let again = ok(
            &router,
            "BatchDeleteThreatModels",
            &json!({"agentSpaceId": agent_space_id, "threatModelIds": [id]}),
            case,
        )
        .await;
        assert_eq!(
            strings(&again, "deleted", case),
            Vec::<String>::new(),
            "case {case:?}: expected a repeat delete to delete nothing, got {again}"
        );
        assert_eq!(
            failed_pairs(&again, case),
            vec![(id.clone(), THREAT_MODEL_NOT_FOUND.to_string())],
            "case {case:?}: expected the repeat delete to report the id as one the space no \
             longer holds, got {again}"
        );
    }
}
