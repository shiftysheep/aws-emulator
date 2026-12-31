// SPDX-License-Identifier: CC0-1.0

//! What a configured model algorithm association's PRIVACY CONFIGURATION admits, end to end
//! over HTTP.
//!
//! Three rules, each asserted over a table of requests that differ along what it generalises
//! over:
//!
//! 1. a `@range` bound is stated in the numeric type the model gives the member it bounds, so
//!    a `double` member's bound carries its fractional part (`100.0`) where an integral
//!    member's does not. The rows span every double this request takes in — one per policy —
//!    and both bounds of each.
//! 2. an enumerated type's admissible values are listed in lexicographic order, whatever
//!    order the model declares them in. The rows span a type declared out of order, one
//!    declared in order, and one carried inside a list element.
//! 3. a container-log policy admits a filter pattern with the whole-log type only and a
//!    redaction configuration with the error-summary type only, and a request pairing either
//!    the other way is refused with the sentence for that pairing — before anything is
//!    persisted, so no association is created. The rows span both pairings, both ways round,
//!    and both container-log lists the request can carry one in.
//!
//! Every assertion goes through the router, so each case exercises routing, the request
//! boundary, the handler and the persisted state — the same path a client takes. It is a
//! child module of the suite beside it rather than a suite of its own because this crate's
//! `tests/all.rs` declares each suite by hand and the merge gate refuses a fix that edits
//! that file.

use serde_json::{json, Value};

use super::{
    collaboration_with_membership, create_algorithm, create_association, emulator,
    list_associations, listed_arns, ACCOUNT, REGION,
};

/// The unit every size member of a privacy policy is expressed in
/// (`TrainedModelArtifactMaxSizeUnitType` and its siblings admit `GB`).
const UNIT: &str = "GB";

/// A privacy configuration carrying `policies`.
fn privacy(policies: Value) -> Value {
    json!({ "policies": policies })
}

/// The create body for `name`, with `privacyConfiguration` set to `configuration`.
fn association(name: &str, algorithm: &str, configuration: Value) -> Value {
    json!({
        "name": name,
        "configuredModelAlgorithmArn": algorithm,
        "privacyConfiguration": configuration,
    })
}

/// A `@range` bound outside its member's interval is reported in the numeric type the model
/// gives that member: every one of these is a `double`, so every bound carries its fractional
/// part.
///
/// The rows span the three doubles a create takes in — the trained models' artifact ceiling,
/// the exports' size ceiling and the inference jobs' output ceiling — at both of their bounds,
/// which the model declares as `@range(min: 0.01)` with maxima 100.0, 50.0 and 100.0
/// (`smithy_query(query="shape", shape="TrainedModelArtifactMaxSize,\
/// TrainedModelExportsMaxSize,TrainedModelInferenceMaxOutputSize")`).
#[tokio::test]
async fn a_double_bound_is_reported_with_its_fractional_part() {
    let router = emulator();
    let (_, membership) = collaboration_with_membership(&router, REGION, "privacy-bounds").await;
    let algorithm = create_algorithm(&router, REGION, "privacy-bounds-algo").await;
    let exports = json!({ "filesToExport": ["MODEL"] });

    // (case, the policies the request carries, the member the clause names, the requirement)
    let rows: Vec<(&str, Value, &str, &str)> = vec![
        (
            "the artifact size over its ceiling",
            json!({ "trainedModels": { "maxArtifactSize": { "unit": UNIT, "value": 100.01 } } }),
            "privacyConfiguration.policies.trainedModels.maxArtifactSize.value",
            "Member must have value less than or equal to 100.0",
        ),
        (
            "the artifact size under its floor",
            json!({ "trainedModels": { "maxArtifactSize": { "unit": UNIT, "value": 0.009 } } }),
            "privacyConfiguration.policies.trainedModels.maxArtifactSize.value",
            "Member must have value greater than or equal to 0.01",
        ),
        (
            "the export size over its ceiling",
            json!({
                "trainedModelExports": {
                    "maxSize": { "unit": UNIT, "value": 50.01 },
                    "filesToExport": exports["filesToExport"],
                },
            }),
            "privacyConfiguration.policies.trainedModelExports.maxSize.value",
            "Member must have value less than or equal to 50.0",
        ),
        (
            "the export size under its floor",
            json!({
                "trainedModelExports": {
                    "maxSize": { "unit": UNIT, "value": 0.0 },
                    "filesToExport": exports["filesToExport"],
                },
            }),
            "privacyConfiguration.policies.trainedModelExports.maxSize.value",
            "Member must have value greater than or equal to 0.01",
        ),
        (
            "the inference output size over its ceiling",
            json!({
                "trainedModelInferenceJobs": {
                    "maxOutputSize": { "unit": UNIT, "value": 100.01 },
                },
            }),
            "privacyConfiguration.policies.trainedModelInferenceJobs.maxOutputSize.value",
            "Member must have value less than or equal to 100.0",
        ),
        (
            "the inference output size under its floor",
            json!({
                "trainedModelInferenceJobs": {
                    "maxOutputSize": { "unit": UNIT, "value": 0.001 },
                },
            }),
            "privacyConfiguration.policies.trainedModelInferenceJobs.maxOutputSize.value",
            "Member must have value greater than or equal to 0.01",
        ),
    ];

    for (case, policies, member, requirement) in rows {
        let answered = create_association(
            &router,
            REGION,
            &membership,
            association("privacy-bound", &algorithm, privacy(policies)),
        )
        .await;
        assert_eq!(
            answered.status, 400,
            "case {case:?}: expected HTTP 400, got {} with {:?}",
            answered.status, answered.body
        );
        assert_eq!(
            answered.error_code(),
            "ValidationException",
            "case {case:?}: expected the modelled input refusal, got {:?}",
            answered.body
        );
        let expected = format!(
            "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
             {requirement}"
        );
        let stated = answered.at("message").as_str().unwrap_or_default().to_string();
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }

    // A size INSIDE every one of those intervals is created, so the rows above are refused
    // for the bound they broke and not for the member they named.
    let created = create_association(
        &router,
        REGION,
        &membership,
        association(
            "privacy-bounds-inside",
            &algorithm,
            privacy(json!({
                "trainedModels": { "maxArtifactSize": { "unit": UNIT, "value": 100.0 } },
                "trainedModelExports": {
                    "maxSize": { "unit": UNIT, "value": 0.01 },
                    "filesToExport": ["MODEL"],
                },
                "trainedModelInferenceJobs": {
                    "maxOutputSize": { "unit": UNIT, "value": 2.5 },
                },
            })),
        ),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "a size inside every interval must be created, got {} with {:?}",
        created.status, created.body
    );
}

/// An enumerated type's admissible values are listed in lexicographic order.
///
/// The rows span a type the model declares OUT of that order (`NoiseLevelType`: HIGH, MEDIUM,
/// LOW, NONE), one it declares in it (`LogType`: ALL, ERROR_SUMMARY), and one carried inside a
/// list element and also declared out of order (`EntityType`:
/// ALL_PERSONALLY_IDENTIFIABLE_INFORMATION, NUMBERS, CUSTOM) — the values are the model's own
/// (`smithy_query(query="shape", shape="NoiseLevelType,LogType,EntityType")`).
#[tokio::test]
async fn an_enum_value_set_is_listed_in_sorted_order() {
    let router = emulator();
    let (_, membership) = collaboration_with_membership(&router, REGION, "privacy-enums").await;
    let algorithm = create_algorithm(&router, REGION, "privacy-enums-algo").await;

    // (case, the policies the request carries, the member the clause names, the set listed)
    let rows: Vec<(&str, Value, &str, &str)> = vec![
        (
            "a noise level the type does not admit",
            json!({ "trainedModels": { "containerMetrics": { "noiseLevel": "EXTREME" } } }),
            "privacyConfiguration.policies.trainedModels.containerMetrics.noiseLevel",
            "[HIGH, LOW, MEDIUM, NONE]",
        ),
        (
            "a log type the type does not admit",
            json!({
                "trainedModels": {
                    "containerLogs": [{ "allowedAccountIds": [ACCOUNT], "logType": "SUMMARY" }],
                },
            }),
            "privacyConfiguration.policies.trainedModels.containerLogs.1.member.logType",
            "[ALL, ERROR_SUMMARY]",
        ),
        (
            "an entity to redact the type does not admit",
            json!({
                "trainedModels": {
                    "containerLogs": [{
                        "allowedAccountIds": [ACCOUNT],
                        "logType": "ERROR_SUMMARY",
                        "logRedactionConfiguration": { "entitiesToRedact": ["ADDRESSES"] },
                    }],
                },
            }),
            "privacyConfiguration.policies.trainedModels.containerLogs.1.member.\
             logRedactionConfiguration.entitiesToRedact.1.member",
            "[ALL_PERSONALLY_IDENTIFIABLE_INFORMATION, CUSTOM, NUMBERS]",
        ),
    ];

    for (case, policies, member, listed) in rows {
        let answered = create_association(
            &router,
            REGION,
            &membership,
            association("privacy-enum", &algorithm, privacy(policies)),
        )
        .await;
        assert_eq!(
            (answered.status, answered.error_code()),
            (400, "ValidationException"),
            "case {case:?}: expected the modelled input refusal, got {} with {:?}",
            answered.status,
            answered.body
        );
        let expected = format!(
            "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
             Member must satisfy enum value set: {listed}"
        );
        let stated = answered.at("message").as_str().unwrap_or_default().to_string();
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}

/// A container-log policy admits a filter pattern with the whole-log type only, and a
/// redaction configuration with the error-summary type only; the other pairing is refused with
/// the sentence for it and nothing is created.
///
/// The rows span both pairings in both directions, the two container-log lists a request can
/// carry a policy in, a policy that names no log type at all (which carries the model's
/// default), and a second entry in a list whose first entry is admitted.
#[tokio::test]
async fn a_container_log_policy_admits_one_reading_per_log_type() {
    let router = emulator();
    let (_, membership) = collaboration_with_membership(&router, REGION, "privacy-logs").await;
    let algorithm = create_algorithm(&router, REGION, "privacy-logs-algo").await;
    let redaction = json!({ "entitiesToRedact": ["NUMBERS"] });
    // The two sentences, each wholly fixed text: no value of the request appears in either.
    let for_a_filter_pattern = "You provided a filter pattern for an ERROR_SUMMARY log type. \
                                Provide a filter pattern with a log type:ALL or provide a log \
                                type:ERROR_SUMMARY without a filter pattern and try again.";
    let for_a_redaction = "You provided a log redaction configuration with a log type: ALL. \
                           Provide a log redaction configuration with log type: ERROR_SUMMARY \
                           and try again.";

    // (case, the container-log entries, which list carries them, the sentence it is refused
    //  with — or `None` when the combination is admitted)
    let rows: Vec<(&str, Value, &str, Option<&str>)> = vec![
        (
            "a filter pattern with the error summary",
            json!([{
                "allowedAccountIds": [ACCOUNT],
                "logType": "ERROR_SUMMARY",
                "filterPattern": "Traceback",
            }]),
            "trainedModels",
            Some(for_a_filter_pattern),
        ),
        (
            "a filter pattern with the error summary, in the inference jobs' logs",
            json!([{
                "allowedAccountIds": [ACCOUNT],
                "logType": "ERROR_SUMMARY",
                "filterPattern": "Traceback",
            }]),
            "trainedModelInferenceJobs",
            Some(for_a_filter_pattern),
        ),
        (
            "a filter pattern with the whole log",
            json!([{
                "allowedAccountIds": [ACCOUNT],
                "logType": "ALL",
                "filterPattern": "Traceback",
            }]),
            "trainedModels",
            None,
        ),
        (
            "a filter pattern with no log type at all, which is the whole log",
            json!([{ "allowedAccountIds": [ACCOUNT], "filterPattern": "Traceback" }]),
            "trainedModels",
            None,
        ),
        (
            "a redaction configuration with the whole log",
            json!([{
                "allowedAccountIds": [ACCOUNT],
                "logType": "ALL",
                "logRedactionConfiguration": redaction,
            }]),
            "trainedModels",
            Some(for_a_redaction),
        ),
        (
            "a redaction configuration with no log type at all",
            json!([{
                "allowedAccountIds": [ACCOUNT],
                "logRedactionConfiguration": redaction,
            }]),
            "trainedModelInferenceJobs",
            Some(for_a_redaction),
        ),
        (
            "a redaction configuration with the error summary",
            json!([{
                "allowedAccountIds": [ACCOUNT],
                "logType": "ERROR_SUMMARY",
                "logRedactionConfiguration": redaction,
            }]),
            "trainedModels",
            None,
        ),
        (
            "an unadmitted entry after an admitted one",
            json!([
                { "allowedAccountIds": [ACCOUNT], "logType": "ALL" },
                {
                    "allowedAccountIds": [ACCOUNT],
                    "logType": "ERROR_SUMMARY",
                    "filterPattern": "Traceback",
                },
            ]),
            "trainedModels",
            Some(for_a_filter_pattern),
        ),
        (
            "two admitted entries",
            json!([
                {
                    "allowedAccountIds": [ACCOUNT],
                    "logType": "ALL",
                    "filterPattern": "Traceback",
                },
                {
                    "allowedAccountIds": [ACCOUNT],
                    "logType": "ERROR_SUMMARY",
                    "logRedactionConfiguration": redaction,
                },
            ]),
            "trainedModels",
            None,
        ),
    ];

    let mut admitted = 0usize;
    for (index, (case, entries, carrier, refusal)) in rows.into_iter().enumerate() {
        let policies = json!({ carrier: { "containerLogs": entries } });
        let answered = create_association(
            &router,
            REGION,
            &membership,
            association(
                &format!("privacy-logs-{index}"),
                &algorithm,
                privacy(policies),
            ),
        )
        .await;
        match refusal {
            Some(expected) => {
                assert_eq!(
                    (answered.status, answered.error_code()),
                    (400, "ValidationException"),
                    "case {case:?}: expected the modelled refusal, got {} with {:?}",
                    answered.status,
                    answered.body
                );
                let stated = answered.at("message").as_str().unwrap_or_default().to_string();
                assert_eq!(
                    stated, expected,
                    "case {case:?}: expected {expected:?}, got {stated:?}"
                );
            }
            None => {
                assert_eq!(
                    answered.status, 200,
                    "case {case:?}: an admitted combination must be created, got {} with {:?}",
                    answered.status, answered.body
                );
                admitted += 1;
            }
        }
        // Only the admitted combinations were persisted: a refused create wrote nothing.
        let listed = listed_arns(
            &list_associations(&router, REGION, &membership, "").await,
            "configuredModelAlgorithmAssociations",
        );
        assert_eq!(
            listed.len(),
            admitted,
            "case {case:?}: expected {admitted} association(s) to be held, got {listed:?}"
        );
    }
}

/// The one container-log entry this suite also drives through the rule's own sentence, so an
/// admitted pairing is read back exactly as it was sent.
#[tokio::test]
async fn an_admitted_container_log_policy_reads_back() {
    let router = emulator();
    let (_, membership) = collaboration_with_membership(&router, REGION, "privacy-read").await;
    let algorithm = create_algorithm(&router, REGION, "privacy-read-algo").await;
    let entry = json!({
        "allowedAccountIds": [ACCOUNT],
        "logType": "ERROR_SUMMARY",
        "logRedactionConfiguration": { "entitiesToRedact": ["NUMBERS"] },
    });
    let created = create_association(
        &router,
        REGION,
        &membership,
        association(
            "privacy-read-assoc",
            &algorithm,
            privacy(json!({ "trainedModels": { "containerLogs": [entry.clone()] } })),
        ),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "an admitted policy must be created, got {} with {:?}",
        created.status, created.body
    );
    let arn = created
        .at("configuredModelAlgorithmAssociationArn")
        .as_str()
        .expect("a created association answers its ARN")
        .to_string();
    let read = super::get_association(&router, REGION, &membership, &arn).await;
    assert_eq!(
        read.status, 200,
        "the association must be readable, got {} with {:?}",
        read.status, read.body
    );
    let stored = read.at("privacyConfiguration/policies/trainedModels/containerLogs");
    assert_eq!(
        stored,
        json!([entry]),
        "the stored container-log policy must read back as it was sent, got {stored:?}"
    );
}
