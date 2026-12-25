// SPDX-License-Identifier: CC0-1.0

//! Cover for the two preconditions a project or report group's CONFIGURATION is held to
//! before anything is persisted, driven over the wire the router serves: `POST /` with
//! `X-Amz-Target: CodeBuild_20161006.<Operation>` on awsJson1_1, through the harness the
//! project -> build suite owns (`crate::project_build_lifecycle`).
//!
//! 1. A member that names a KEY names it in one of the two forms AWS documents for one
//!    (`Project$encryptionKey`: "either the Amazon Resource Name (ARN) of the CMK or, if
//!    available, the CMK's alias (using the format `alias/<alias-name>`)"). Every one of
//!    these members targets `NonEmptyString`, so the constraint walk admits any non-empty
//!    text and the FORM is the service's to judge: a value in neither form names no key at
//!    all and is refused with `InvalidInputException`, wherever a key reference is accepted
//!    — `CreateProject$encryptionKey`, `UpdateProject$encryptionKey`, the
//!    `encryptionKeyOverride` of `StartBuild` and `StartBuildBatch`, and the
//!    `exportConfig.s3Destination.encryptionKey` of `CreateReportGroup` and
//!    `UpdateReportGroup`.
//! 2. A batch build configuration's `batchReportMode` "specifies how build status reports
//!    are sent to the source provider for the batch build", and the model documents it as
//!    used only where "your project is configured to report build statuses to the source
//!    provider" — so a configuration naming one for a source that reports no statuses
//!    (`ProjectSource$reportBuildStatus`) is refused with `InvalidInputException`, wherever
//!    a `ProjectBuildBatchConfig` is accepted.
//!
//! Every refusal is read back through the implemented readers (`BatchGetProjects`,
//! `BatchGetReportGroups`), so "nothing persisted" is asserted against the store rather
//! than inferred from the status.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::project_build_lifecycle::{
    batch_enabled, call, create_project, create_project_body, emulator, error_type, expected_arn,
    listed_batches, merged, stored_project,
};
use crate::report_group_lifecycle::create_report_group_body;

/// The sentence CodeBuild states for a value that names no key — its text as the service
/// words it, pinned here rather than read from the implementation, so a change of wording
/// fails this suite.
const INVALID_ENCRYPTION_KEY_SENTENCE: &str = "Invalid encryption key";

/// The sentence CodeBuild states for a batch report mode asked for by a project whose
/// source reports no build statuses, pinned the same way.
const BATCH_REPORT_MODE_SENTENCE: &str =
    "Cannot override batch report mode when 'Report build statuses to source provider when \
     your builds start and finish' is not selected";

/// A source that REPORTS the status of a build's start and finish to its provider —
/// `ProjectSource$reportBuildStatus` on a provider that has one.
fn reporting_source() -> Value {
    json!({
        "type": "GITHUB",
        "location": "https://github.com/example/repo",
        "buildspec": "version: 0.2",
        "reportBuildStatus": true,
    })
}

/// The same source with the status reporting left out, which is the project's default.
fn silent_source() -> Value {
    json!({
        "type": "GITHUB",
        "location": "https://github.com/example/repo",
        "buildspec": "version: 0.2",
    })
}

/// The values a key reference may take, and whether each names a key.
///
/// The rows span the forms a value takes around the boundary the rule draws: a key ARN, an
/// alias ARN, an ARN in another partition, the alias form (including the managed alias,
/// whose name carries the path separator an alias may hold), the alias prefix with no name
/// behind it, a bare alias name, and a bare key id.
fn key_rows() -> Vec<(&'static str, bool)> {
    vec![
        (
            "arn:aws:kms:us-west-2:000000000000:key/9b0cb8a6-0d11-4a4a-9f4f-1d34d2a1f3c7",
            true,
        ),
        ("arn:aws:kms:us-west-2:000000000000:alias/aws/s3", true),
        (
            "arn:aws-us-gov:kms:us-gov-west-1:000000000000:alias/reports",
            true,
        ),
        ("alias/aws/s3", true),
        ("alias/build-artifacts", true),
        ("alias/", false),
        ("alias", false),
        ("build-artifacts", false),
        ("9b0cb8a6-0d11-4a4a-9f4f-1d34d2a1f3c7", false),
    ]
}

/// Assert `(status, body)` is the refusal `sentence` states, and nothing else.
fn refused_with(case: &str, status: u16, body: &Value, sentence: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with {body}"
    );
    assert_eq!(
        error_type(body),
        "InvalidInputException",
        "case {case:?}: expected InvalidInputException, got {body}"
    );
    assert_eq!(
        body["message"].as_str(),
        Some(sentence),
        "case {case:?}: expected the sentence {sentence:?}, got {body}"
    );
}

/// The report group `arn` names, as the read path reports it — `Null` where the account
/// holds none.
async fn read_report_group(router: &MultiServiceRouter, arn: &str) -> Value {
    let (status, body) = call(
        router,
        "BatchGetReportGroups",
        json!({"reportGroupArns": [arn]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "BatchGetReportGroups {arn:?}: expected 200, got {status} with {body}"
    );
    body["reportGroups"][0].clone()
}

/// RULE: `CreateProject` stores a key named in either documented form and refuses every
/// other value, persisting no project for the refused ones.
#[tokio::test]
async fn a_created_project_takes_a_key_named_as_an_arn_or_an_alias() {
    let router = emulator();

    for (index, (key, names_a_key)) in key_rows().into_iter().enumerate() {
        let name = format!("keyed-create-{index:02}");
        let (status, body) = call(
            &router,
            "CreateProject",
            create_project_body(&name, json!({"encryptionKey": key})),
        )
        .await;
        if names_a_key {
            assert_eq!(
                status, 200,
                "case {key:?}: a key named in a documented form is served, got {status} with \
                 {body}"
            );
        } else {
            refused_with(key, status, &body, INVALID_ENCRYPTION_KEY_SENTENCE);
        }

        // Read back through the implemented reader: a refused create left no project.
        let (_, read) = call(&router, "BatchGetProjects", json!({"names": [name.clone()]})).await;
        assert_eq!(
            read["projects"].as_array().map(Vec::len),
            Some(usize::from(names_a_key)),
            "case {key:?}: expected the project to {} exist, got {read}",
            if names_a_key { "" } else { "not " }
        );
    }
}

/// RULE: the same rule holds for every other member that names a key — the key an update
/// would leave the project with, the override a start runs with, and the key a report
/// group's export destination encrypts its raw data under — and a refused call changes
/// nothing.
#[tokio::test]
async fn every_member_that_names_a_key_is_held_to_the_same_two_forms() {
    for (index, (key, names_a_key)) in key_rows().into_iter().enumerate() {
        // A fresh emulator per row: a row's state must not depend on the one before.
        let router = emulator();
        let project = format!("keyed-{index:02}");
        create_project(&router, &project, batch_enabled()).await;
        let stored_key = stored_project(&router, &project).await["encryptionKey"].clone();

        let group = format!("keyed-group-{index:02}");
        let (group_status, group_body) = call(
            &router,
            "CreateReportGroup",
            create_report_group_body(
                &group,
                "TEST",
                json!({
                    "exportConfigType": "S3",
                    "s3Destination": {"bucket": "report-bucket", "encryptionKey": key},
                }),
                None,
            ),
        )
        .await;
        let group_arn = expected_arn(&format!("report-group/{group}"));
        if names_a_key {
            assert_eq!(
                group_status, 200,
                "case {key:?} / CreateReportGroup: expected 200, got {group_status} with \
                 {group_body}"
            );
        } else {
            refused_with(
                &format!("{key:?} / CreateReportGroup"),
                group_status,
                &group_body,
                INVALID_ENCRYPTION_KEY_SENTENCE,
            );
            let read = read_report_group(&router, &group_arn).await;
            assert_eq!(
                read,
                Value::Null,
                "case {key:?}: a refused create persists no report group, got {read}"
            );
            // A group the update rule can be asked about, created with a key that names one.
            let (status, body) = call(
                &router,
                "CreateReportGroup",
                create_report_group_body(
                    &group,
                    "TEST",
                    json!({
                        "exportConfigType": "S3",
                        "s3Destination": {"bucket": "report-bucket"},
                    }),
                    None,
                ),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {key:?}: seeding a report group expected 200, got {status} with {body}"
            );
        }
        let group_before = read_report_group(&router, &group_arn).await;

        // (the operation, the request, the case)
        let calls: Vec<(&str, Value)> = vec![
            (
                "UpdateProject",
                json!({"name": project.clone(), "encryptionKey": key}),
            ),
            (
                "StartBuild",
                json!({"projectName": project.clone(), "encryptionKeyOverride": key}),
            ),
            (
                "StartBuildBatch",
                json!({"projectName": project.clone(), "encryptionKeyOverride": key}),
            ),
            (
                "UpdateReportGroup",
                json!({
                    "arn": group_arn.clone(),
                    "exportConfig": {
                        "exportConfigType": "S3",
                        "s3Destination": {"bucket": "report-bucket", "encryptionKey": key},
                    },
                }),
            ),
        ];
        for (operation, request) in calls {
            let case = format!("{key:?} / {operation}");
            let (status, body) = call(&router, operation, request).await;
            if names_a_key {
                assert_eq!(
                    status, 200,
                    "case {case:?}: a key named in a documented form is served, got {status} \
                     with {body}"
                );
            } else {
                refused_with(&case, status, &body, INVALID_ENCRYPTION_KEY_SENTENCE);
            }
        }

        if !names_a_key {
            // Every refusal left both records exactly as they were.
            let project_after = stored_project(&router, &project).await;
            assert_eq!(
                project_after["encryptionKey"], stored_key,
                "case {key:?}: a refused update leaves the project's key as it was, got \
                 {project_after}"
            );
            let group_after = read_report_group(&router, &group_arn).await;
            assert_eq!(
                group_after["exportConfig"], group_before["exportConfig"],
                "case {key:?}: a refused update leaves the export configuration as it was, got \
                 {group_after}"
            );
        }
    }
}

/// RULE: a batch build configuration may state `batchReportMode` only where the project's
/// source reports its build statuses — on the call that stores the project, on the one that
/// updates it (whichever of the two members that request changed) and on the one that
/// starts a batch under it — and a refused call persists nothing.
#[tokio::test]
async fn a_batch_report_mode_needs_a_source_that_reports_build_statuses() {
    // (case, the source the project carries, whether a mode may be stated for it)
    let sources: [(&str, Value, bool); 3] = [
        ("a source that reports build statuses", reporting_source(), true),
        ("a source that reports none", silent_source(), false),
        (
            "a source that reports none explicitly",
            json!({
                "type": "BITBUCKET",
                "location": "https://bitbucket.org/example/repo",
                "buildspec": "version: 0.2",
                "reportBuildStatus": false,
            }),
            false,
        ),
    ];
    // Both values of the model's own enum (`smithy_query(shape="BatchReportModeType")`).
    let modes = service_com_amazonaws_codebuild_codebuild_20161006::ops::types::BATCH_REPORT_MODE_TYPE_VALUES;
    assert!(
        modes.len() >= 2,
        "the model must declare more than one batch report mode, got {modes:?}"
    );

    for (index, (case, source, allowed)) in sources.iter().enumerate() {
        for (position, mode) in modes.iter().enumerate() {
            let router = emulator();
            let name = format!("batch-mode-{index}-{position}");
            let configured = json!({
                "source": source.clone(),
                "buildBatchConfig": {
                    "timeoutInMins": 60,
                    "batchReportMode": mode,
                },
            });

            // 1. The call that STORES the project.
            let (status, body) = call(
                &router,
                "CreateProject",
                create_project_body(&name, configured.clone()),
            )
            .await;
            let case = format!("{case} / {mode}");
            if *allowed {
                assert_eq!(
                    status, 200,
                    "case {case:?} / CreateProject: expected 200, got {status} with {body}"
                );
                assert_eq!(
                    body["project"]["buildBatchConfig"]["batchReportMode"].as_str(),
                    Some(*mode),
                    "case {case:?}: the stored configuration must report the mode, got {body}"
                );
            } else {
                refused_with(&case, status, &body, BATCH_REPORT_MODE_SENTENCE);
                let (_, read) =
                    call(&router, "BatchGetProjects", json!({"names": [name.clone()]})).await;
                assert_eq!(
                    read["projects"].as_array().map(Vec::len),
                    Some(0),
                    "case {case:?}: a refused create persists no project, got {read}"
                );
            }

            // 2. The call that UPDATES one, reached from a project that carries the mode and
            //    from one that carries the source: either member may be the one the request
            //    changes, and the rule is asked of the configuration it would leave behind.
            let updated = format!("{name}-updated");
            create_project(
                &router,
                &updated,
                merged(json!({"source": source.clone()}), batch_enabled()),
            )
            .await;
            let (status, body) = call(
                &router,
                "UpdateProject",
                json!({
                    "name": updated.clone(),
                    "buildBatchConfig": {"timeoutInMins": 60, "batchReportMode": mode},
                }),
            )
            .await;
            if *allowed {
                assert_eq!(
                    status, 200,
                    "case {case:?} / UpdateProject: expected 200, got {status} with {body}"
                );
            } else {
                refused_with(&case, status, &body, BATCH_REPORT_MODE_SENTENCE);
                let stored = stored_project(&router, &updated).await;
                assert_eq!(
                    stored["buildBatchConfig"]["batchReportMode"],
                    Value::Null,
                    "case {case:?}: a refused update leaves the configuration as it was, got \
                     {stored}"
                );
            }

            // 3. The call that STARTS a batch under it: the mode travels in the request's own
            //    override, against the source the project is configured with.
            let (status, body) = call(
                &router,
                "StartBuildBatch",
                json!({
                    "projectName": updated.clone(),
                    "buildBatchConfigOverride": {
                        "timeoutInMins": 60,
                        "batchReportMode": mode,
                    },
                }),
            )
            .await;
            if *allowed {
                assert_eq!(
                    status, 200,
                    "case {case:?} / StartBuildBatch: expected 200, got {status} with {body}"
                );
            } else {
                refused_with(&case, status, &body, BATCH_REPORT_MODE_SENTENCE);
                let listed = listed_batches(&router, &updated).await;
                assert_eq!(
                    listed.len(),
                    0,
                    "case {case:?}: a refused start mints no batch build, got {listed:?}"
                );
            }
        }
    }
}
