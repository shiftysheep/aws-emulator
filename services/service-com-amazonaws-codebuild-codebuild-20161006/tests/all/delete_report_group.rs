// SPDX-License-Identifier: CC0-1.0

//! What `DeleteReportGroup` removes, driven over the wire the router serves: `POST /`
//! with `X-Amz-Target: CodeBuild_20161006.DeleteReportGroup` on awsJson1_1.
//!
//! The rule under test: an ARN addresses exactly the report group whose STORED ARN it
//! is, the call drops that record (and the resource-based policy attached to it) and
//! nothing else, and because the operation models no not-found error a well-formed
//! report-group ARN this account does not hold is a success that changes nothing — while
//! a value that is not a report-group ARN of this service is refused with the
//! operation's modelled `InvalidInputException` (HTTP 400). What the group HOLDS is the
//! other half of the same operation: `deleteReports` decides whether the reports a group
//! holds go with it, and a call that does not ask for them is refused while it holds any.
//!
//! Every deletion is read back through `BatchGetReportGroups`, so what is asserted is
//! the store rather than the deleting call's own answer.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_codebuild_codebuild_20161006::state::{
    self, ComAmazonawsCodebuildCodebuild20161006State as CodeBuildState, StoredResourcePolicy,
};
use smithy_server_runtime::MultiServiceRouter;

// The harness every suite in this test crate drives the service through: one router over
// an engine this test holds, and one awsJson1_1 call signed for [`REGION`].
use super::project_build_lifecycle::{
    call, create_project, emulator, emulator_on, error_type, settled_build, REGION,
};
// The same `CreateReportGroup` body builder the write-end suite uses, so a group under
// test here is seeded exactly as a client would seed it.
use super::report_group_lifecycle::create_report_group_body;

/// The ARN this emulator mints for a report group of `name` in [`REGION`] — through the
/// service's own minter, so the test cannot drift from the ARN form the handler stores.
fn report_group_arn(name: &str) -> String {
    state::report_group_arn(REGION, name)
}

/// Create one report group, asserting the call succeeded, and hand back its ARN.
async fn create_report_group(
    router: &MultiServiceRouter,
    name: &str,
    report_type: &str,
    export_config: Value,
    tags: Option<Value>,
) -> String {
    let (status, body) = call(
        router,
        "CreateReportGroup",
        create_report_group_body(name, report_type, export_config, tags),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateReportGroup {name:?}: expected 200, got {status} with {body}"
    );
    body["reportGroup"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateReportGroup {name:?}: no arn in {body}"))
        .to_string()
}

/// Delete the report group `arn` names, with `delete_reports` supplied only when the
/// case asks for it, and hand back the HTTP status and body.
async fn delete_report_group(
    router: &MultiServiceRouter,
    arn: &str,
    delete_reports: Option<bool>,
) -> (u16, Value) {
    let mut body = json!({ "arn": arn });
    if let (Value::Object(target), Some(delete_reports)) = (&mut body, delete_reports) {
        target.insert("deleteReports".to_string(), json!(delete_reports));
    }
    call(router, "DeleteReportGroup", body).await
}

/// The ARNs `BatchGetReportGroups` reports as HELD, for the ARNs asked about.
async fn held_arns(router: &MultiServiceRouter, arns: &[String]) -> Vec<String> {
    let (status, body) = call(
        router,
        "BatchGetReportGroups",
        json!({ "reportGroupArns": arns }),
    )
    .await;
    assert_eq!(
        status, 200,
        "BatchGetReportGroups {arns:?}: expected 200, got {status} with {body}"
    );
    body["reportGroups"]
        .as_array()
        .unwrap_or_else(|| panic!("BatchGetReportGroups {arns:?}: no reportGroups in {body}"))
        .iter()
        .map(|group| group["arn"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// An `S3` export config, which is what `exportConfigType` `S3` requires a bucket for.
fn s3_export(packaging: &str) -> Value {
    json!({
        "exportConfigType": "S3",
        "s3Destination": {"bucket": "reports-bucket", "packaging": packaging},
    })
}

/// One row of the deletion table.
#[derive(Debug)]
struct DeleteCase {
    /// The report group created and then deleted.
    name: &'static str,
    /// Its `type`. The catalog is `smithy_query(shape="ReportType")`: TEST |
    /// CODE_COVERAGE.
    report_type: &'static str,
    /// Whether the request carries `deleteReports`, and with which value. `None` leaves
    /// the member out, so the model's `false` default applies.
    delete_reports: Option<bool>,
    /// How many tags the group was created with.
    tags: usize,
}

/// RULE: `DeleteReportGroup` drops the one record its ARN names, whichever way
/// `deleteReports` is given, and leaves every other group where
/// it was; a repeated delete of the same ARN is a success that changes nothing, because
/// the operation models no not-found error.
///
/// Every group here holds no report, so `deleteReports` has nothing to decide: what the
/// member decides for a group that DOES hold reports is
/// [`delete_reports_decides_what_becomes_of_the_reports_a_group_holds`].
///
/// The table spans the classes the rule generalises over: both `ReportType` values, each
/// `ReportExportConfigType` (S3 | NO_EXPORT) with each `ReportPackagingType` (ZIP |
/// NONE), tag lists of 0, 1 and the 50 entries `TagList`'s `@length(min: 0, max: 50)`
/// allows, names at both `ReportGroupName` bounds (`@length(min: 2, max: 128)`), and
/// `deleteReports` absent, `false` and `true`.
#[tokio::test]
async fn delete_report_group_drops_the_group_its_arn_names_and_nothing_else() {
    let long_name: &'static str = Box::leak("n".repeat(128).into_boxed_str());
    let cases = [
        DeleteCase {
            name: "rg-test-s3-zip",
            report_type: "TEST",
            delete_reports: None,
            tags: 0,
        },
        DeleteCase {
            name: "rg-coverage-no-export",
            report_type: "CODE_COVERAGE",
            delete_reports: Some(false),
            tags: 1,
        },
        DeleteCase {
            name: "rg-test-s3-none",
            report_type: "TEST",
            delete_reports: Some(true),
            tags: 50,
        },
        DeleteCase {
            name: "rg",
            report_type: "CODE_COVERAGE",
            delete_reports: Some(true),
            tags: 0,
        },
        DeleteCase {
            name: long_name,
            report_type: "TEST",
            delete_reports: Some(false),
            tags: 1,
        },
    ];

    for case in &cases {
        let router = emulator();
        let export_config = match (case.report_type, case.tags) {
            ("CODE_COVERAGE", _) => json!({"exportConfigType": "NO_EXPORT"}),
            (_, 50) => s3_export("NONE"),
            _ => s3_export("ZIP"),
        };
        let tags = Value::Array(
            (0..case.tags)
                .map(|index| json!({"key": format!("k{index}"), "value": format!("v{index}")}))
                .collect(),
        );
        let target = create_report_group(
            &router,
            case.name,
            case.report_type,
            export_config,
            Some(tags),
        )
        .await;
        // A second group, untouched by the deletion, so the assertion below is about
        // the ONE record the ARN names rather than about the store being emptied.
        let sibling = create_report_group(
            &router,
            "rg-sibling",
            "TEST",
            json!({"exportConfigType": "NO_EXPORT"}),
            None,
        )
        .await;
        let both = [target.clone(), sibling.clone()];
        assert_eq!(
            held_arns(&router, &both).await,
            both.to_vec(),
            "case {case:?}: both groups must be held before the delete"
        );

        let (status, body) = delete_report_group(&router, &target, case.delete_reports).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from DeleteReportGroup, got {status} with {body}"
        );
        assert!(
            body.is_null() || body.as_object().is_some_and(serde_json::Map::is_empty),
            "case {case:?}: DeleteReportGroup models no output member, got {body}"
        );

        let held = held_arns(&router, &both).await;
        assert_eq!(
            held,
            vec![sibling.clone()],
            "case {case:?}: only the sibling may survive the delete, got {held:?}"
        );

        // Deleting it again is a success and changes nothing: the operation models no
        // not-found error.
        let (status, body) = delete_report_group(&router, &target, case.delete_reports).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a repeated delete must answer 200, got {status} with {body}"
        );
        let held = held_arns(&router, &both).await;
        assert_eq!(
            held,
            vec![sibling],
            "case {case:?}: a repeated delete must leave the store as it was, got {held:?}"
        );
    }
}

/// RULE: a well-formed report-group ARN of a scope this account does not hold addresses
/// no local record, so the call succeeds and the store is untouched — an ARN resolves
/// only when it is EXACTLY a stored record's ARN.
///
/// The table spans the fields an ARN differs in: its partition, region, account,
/// resource name (including its case) and a name held nowhere.
#[tokio::test]
async fn a_report_group_arn_this_account_does_not_hold_deletes_nothing() {
    let router = emulator();
    let held = create_report_group(
        &router,
        "rg-held",
        "TEST",
        json!({"exportConfigType": "NO_EXPORT"}),
        None,
    )
    .await;

    let elsewhere = [
        // Another partition.
        held.replacen("arn:aws:", "arn:aws-us-gov:", 1),
        // Another region.
        state::report_group_arn("eu-central-1", "rg-held"),
        // Another account.
        format!("arn:aws:codebuild:{REGION}:111122223333:report-group/rg-held"),
        // The name in another case — a store keyed by name is case-sensitive.
        report_group_arn("RG-HELD"),
        // A name no group of this account was ever created under.
        report_group_arn("rg-never-created"),
    ];

    for case in &elsewhere {
        let (status, body) = delete_report_group(&router, case, Some(true)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a report-group ARN naming no held record must answer 200, \
             got {status} with {body}"
        );
        let still_held = held_arns(&router, std::slice::from_ref(&held)).await;
        assert_eq!(
            still_held,
            vec![held.clone()],
            "case {case:?}: the held group must survive, got {still_held:?}"
        );
    }
}

/// RULE: `arn` is typed `NonEmptyString`, so a value that is not a report-group ARN of
/// this service reaches the handler and is refused with the operation's only modelled
/// error, HTTP 400 `InvalidInputException`, persisting nothing.
///
/// The table spans the ways a value fails to be one: not an ARN at all, too few ARN
/// fields, another service's ARN, another resource type of this service, and a
/// report-group segment carrying no name.
#[tokio::test]
async fn an_arn_that_is_not_a_report_group_arn_is_refused() {
    let router = emulator();
    let held = create_report_group(
        &router,
        "rg-held",
        "CODE_COVERAGE",
        json!({"exportConfigType": "NO_EXPORT"}),
        None,
    )
    .await;

    let account = engine::EMULATOR_ACCOUNT_ID;
    let cases = [
        // A bare report group name, which is not an ARN.
        "rg-held".to_string(),
        // The resource segment alone.
        "report-group/rg-held".to_string(),
        // Too few ARN fields.
        format!("arn:aws:codebuild:{REGION}:{account}"),
        // Another service's ARN.
        "arn:aws:s3:::reports-bucket/rg-held".to_string(),
        // Another resource type of this service.
        format!("arn:aws:codebuild:{REGION}:{account}:project/rg-held"),
        // A report-group ARN carrying no name.
        format!("arn:aws:codebuild:{REGION}:{account}:report-group/"),
        format!("arn:aws:codebuild:{REGION}:{account}:report-group"),
    ];

    for case in &cases {
        let (status, body) = delete_report_group(&router, case, Some(true)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {body}"
        );
        assert_eq!(
            error_type(&body),
            "InvalidInputException",
            "case {case:?}: CodeBuild states a bad input as InvalidInputException, got {body}"
        );
        let still_held = held_arns(&router, std::slice::from_ref(&held)).await;
        assert_eq!(
            still_held,
            vec![held.clone()],
            "case {case:?}: a refused delete must persist nothing, got {still_held:?}"
        );
    }
}

/// The report-result document every build below writes: one case, which passed.
const RESULT_DOCUMENT: &str =
    "<testsuite name=\"suite\"><testcase classname=\"pkg.Case\" name=\"passes\" time=\"1\"/>\
     </testsuite>";

/// The file that document is written into, and the one file the group's section declares.
const RESULT_FILE: &str = "junit.xml";

/// What CodeBuild refuses a delete with when the group still holds reports and the call did
/// not ask for them to go with it — pinned here as the literal sentence, so the wording is
/// asserted rather than recomputed from the handler's own constant.
const HOLDS_REPORTS_MESSAGE: &str =
    "Report group could only be deleted after its reports are deleted";

/// A buildspec whose build writes [`RESULT_DOCUMENT`] and declares it as `group_arn`'s raw
/// data, so one build of it mints one report in that group.
///
/// Written in the JSON form a client that composes a specification programmatically sends —
/// YAML 1.2 reads JSON — because the document carries quotes of its own.
fn buildspec_reporting_into(group_arn: &str) -> String {
    json!({
        "version": 0.2,
        "phases": {"build": {"commands": [
            format!("printf '%s' '{RESULT_DOCUMENT}' > {RESULT_FILE}"),
        ]}},
        "reports": {group_arn: {
            "files": [RESULT_FILE],
            "file-format": "JUNITXML",
        }},
    })
    .to_string()
}

/// Run `count` builds of a project whose buildspec declares `group_arn`, and hand back the
/// ARN of the report each build minted.
///
/// Every report below is minted by a BUILD rather than seeded into the store: what the rule
/// is about is a group that really holds reports.
async fn reports_built_into(
    router: &MultiServiceRouter,
    case: &str,
    project: &str,
    group_arn: &str,
    count: usize,
) -> Vec<String> {
    if count == 0 {
        return Vec::new();
    }
    create_project(
        router,
        project,
        json!({"source": {"type": "NO_SOURCE", "buildspec": buildspec_reporting_into(group_arn)}}),
    )
    .await;
    let mut minted = Vec::with_capacity(count);
    for index in 0..count {
        let build = settled_build(router, project, json!({})).await;
        let arns = build["reportArns"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            arns.len(),
            1,
            "case {case:?}: build {index} must mint one report for the group its buildspec \
             declares, got {build}"
        );
        minted.push(arns[0].as_str().unwrap_or_default().to_string());
    }
    minted
}

/// Which of `arns` `BatchGetReports` still HOLDS, and which it reports as not found.
async fn held_reports(
    router: &MultiServiceRouter,
    case: &str,
    arns: &[String],
) -> (Vec<String>, Vec<String>) {
    if arns.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let (status, body) = call(router, "BatchGetReports", json!({"reportArns": arns})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: BatchGetReports {arns:?} expected 200, got {status} with {body}"
    );
    let held = body["reports"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|report| report["arn"].as_str().unwrap_or_default().to_string())
        .collect();
    let missing = body["reportsNotFound"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|arn| arn.as_str().unwrap_or_default().to_string())
        .collect();
    (held, missing)
}

/// RULE: `deleteReports` decides what becomes of the reports a group HOLDS. A call that asks
/// for them deletes the reports with the group; a call that does not — the member left out,
/// which is the model's `false` default, or stated `false` — is refused with the operation's
/// modelled `InvalidInputException` (HTTP 400) and changes nothing at all, so the group and
/// every report it holds are still there afterwards. A group that holds NO report is deleted
/// whichever way the member is given, there being nothing for the rule to hold back.
///
/// The rows differ along what the rule generalises over: how `deleteReports` is given (absent,
/// `false`, `true`) and how many reports the group holds (none, one, several).
#[tokio::test]
async fn delete_reports_decides_what_becomes_of_the_reports_a_group_holds() {
    /// One row: the case, how `deleteReports` is given, how many reports the group holds, and
    /// whether the delete is refused.
    type Row = (&'static str, Option<bool>, usize, bool);

    let rows: Vec<Row> = vec![
        ("the member left out on an empty group", None, 0, false),
        ("stated false on an empty group", Some(false), 0, false),
        ("stated true on an empty group", Some(true), 0, false),
        ("the member left out while one report is held", None, 1, true),
        ("stated false while one report is held", Some(false), 1, true),
        ("stated false while two reports are held", Some(false), 2, true),
        ("stated true while one report is held", Some(true), 1, false),
        ("stated true while two reports are held", Some(true), 2, false),
    ];

    for (index, (case, delete_reports, reports, refused)) in rows.into_iter().enumerate() {
        // A store of its own per row: what a row proves must not depend on the row before it.
        let router = emulator();
        let group = create_report_group(
            &router,
            &format!("rg-holding-{index}"),
            "TEST",
            json!({"exportConfigType": "NO_EXPORT"}),
            None,
        )
        .await;
        let minted = reports_built_into(
            &router,
            case,
            &format!("rg-holding-proj-{index}"),
            &group,
            reports,
        )
        .await;
        let (held, _) = held_reports(&router, case, &minted).await;
        assert_eq!(
            held.len(),
            reports,
            "case {case:?}: the group must hold {reports} report(s) before the delete, got \
             {held:?}"
        );

        let (status, body) = delete_report_group(&router, &group, delete_reports).await;
        if refused {
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400 from DeleteReportGroup, got {status} with {body}"
            );
            assert_eq!(
                error_type(&body),
                "InvalidInputException",
                "case {case:?}: CodeBuild states this as InvalidInputException, got {body}"
            );
            assert_eq!(
                body["message"].as_str().unwrap_or_default(),
                HOLDS_REPORTS_MESSAGE,
                "case {case:?}: unexpected refusal wording, got {body}"
            );
            // A refused delete changes nothing: the group and its reports are both still there.
            assert_eq!(
                held_arns(&router, std::slice::from_ref(&group)).await,
                vec![group.clone()],
                "case {case:?}: the refused group must survive"
            );
            let (held, missing) = held_reports(&router, case, &minted).await;
            assert_eq!(
                (held, missing),
                (minted.clone(), Vec::new()),
                "case {case:?}: every report the group holds must survive a refused delete"
            );
            continue;
        }

        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from DeleteReportGroup, got {status} with {body}"
        );
        let still_held = held_arns(&router, std::slice::from_ref(&group)).await;
        assert!(
            still_held.is_empty(),
            "case {case:?}: the deleted group must be gone, got {still_held:?}"
        );
        // And its reports went with it: a report of a deleted group is a report this account
        // no longer holds, raw data and all.
        let (held, missing) = held_reports(&router, case, &minted).await;
        assert_eq!(
            (held, missing),
            (Vec::new(), minted.clone()),
            "case {case:?}: the group's reports must go with it"
        );
    }
}

/// RULE: the refusal CodeBuild answers a `DeleteReportGroup` that did not ask for the group's
/// reports to go with it is ONE FIXED SENTENCE — the condition is a property of the group the
/// request already named, so the sentence interpolates nothing of the request: not the group's
/// name, not its ARN and not how many reports it holds. A client that branches on the refusal
/// text to tell "this group still has reports" from any other `InvalidInputException`
/// therefore reads the same text whichever group it addressed.
///
/// The rows differ along what the rule generalises over: the group's name — and so the ARN the
/// request carries — and how many reports the group holds.
#[tokio::test]
async fn the_refusal_of_a_group_that_still_holds_reports_is_one_fixed_sentence() {
    /// One row: the case, the group's name, and how many reports a build puts in it.
    type Row = (&'static str, &'static str, usize);

    let rows: [Row; 4] = [
        ("a short name holding one report", "rg", 1),
        ("a plain name holding one report", "rg-fixed-sentence", 1),
        (
            "a name carrying both separators, holding two reports",
            "rg-fixed_sentence-2",
            2,
        ),
        ("a digit-led name holding two reports", "7rg-fixed", 2),
    ];

    let mut sentences = Vec::new();
    for (index, (case, name, reports)) in rows.into_iter().enumerate() {
        // A store of its own per row: what a row proves must not depend on the row before it.
        let router = emulator();
        let group = create_report_group(
            &router,
            name,
            "TEST",
            json!({"exportConfigType": "NO_EXPORT"}),
            None,
        )
        .await;
        let minted = reports_built_into(
            &router,
            case,
            &format!("rg-fixed-proj-{index}"),
            &group,
            reports,
        )
        .await;
        assert_eq!(
            minted.len(),
            reports,
            "case {case:?}: the group must hold {reports} report(s) before the delete, got \
             {minted:?}"
        );

        let (status, body) = delete_report_group(&router, &group, Some(false)).await;
        let message = body["message"].as_str().unwrap_or_default().to_string();
        let error = error_type(&body);
        assert_eq!(
            (status, error.as_str(), message.as_str()),
            (400, "InvalidInputException", HOLDS_REPORTS_MESSAGE),
            "case {case:?}: unexpected refusal, got {status} with {body}"
        );
        // Nothing of the request is in the sentence: neither the group it named nor the ARN it
        // carried.
        assert!(
            !message.contains(name) && !message.contains(&group),
            "case {case:?}: the refusal must name neither {name:?} nor {group:?}, got \
             {message:?}"
        );
        sentences.push(message);
    }

    // And it is the SAME sentence for every row, rather than one composed per group.
    let first = sentences.first().cloned().unwrap_or_default();
    assert!(
        sentences.iter().all(|sentence| sentence == &first),
        "every group's refusal must read identically, got {sentences:?}"
    );
}

/// RULE: the resource-based policy attached to a report group cannot outlive the group,
/// so deleting the group drops the policy stored against its ARN — and only that one.
#[tokio::test]
async fn deleting_a_report_group_drops_the_resource_policy_attached_to_it() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_on(Arc::clone(&engine));
    let deleted = create_report_group(
        &router,
        "rg-shared",
        "TEST",
        json!({"exportConfigType": "NO_EXPORT"}),
        None,
    )
    .await;
    let kept = create_report_group(
        &router,
        "rg-shared-sibling",
        "TEST",
        json!({"exportConfigType": "NO_EXPORT"}),
        None,
    )
    .await;

    // Seeded straight into the store: `PutResourcePolicy`, the operation that writes
    // one, is still scaffolded.
    let handle = engine.state::<CodeBuildState>();
    for arn in [&deleted, &kept] {
        handle.lock().resource_policies.insert(
            arn.clone(),
            StoredResourcePolicy {
                policy: json!({"Version": "2012-10-17", "Statement": []}).to_string(),
                last_modified_millis: 1_700_000_000_000,
            },
        );
    }

    let (status, body) = delete_report_group(&router, &deleted, None).await;
    assert_eq!(
        status, 200,
        "DeleteReportGroup {deleted:?}: expected 200, got {status} with {body}"
    );

    let attached: Vec<String> = handle.lock().resource_policies.keys().cloned().collect();
    assert_eq!(
        attached,
        vec![kept.clone()],
        "the deleted group's policy must go with it and the sibling's must stay, \
         got {attached:?}"
    );
}
