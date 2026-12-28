// SPDX-License-Identifier: CC0-1.0

//! A stack that reports `CREATE_COMPLETE` has really created the `AWS::CodeBuild::ReportGroup`
//! its template declares — in CodeBuild, with the configuration the declaration carries — and a
//! declaration that service REFUSES fails the resource with that service's own sentence.
//!
//! The rule under test: **the identity a stack publishes for a resource — its
//! `PhysicalResourceId`, and so what `Ref` resolves to — is the identifier the service that OWNS
//! the type addresses the resource by, so a consumer handing that value to the owning API
//! reaches the resource.** CodeBuild addresses a report group by its ARN
//! (`BatchGetReportGroups(reportGroupArns)`, `ReportGroup$arn`, `PutResourcePolicy(resourceArn)`),
//! so the id this stack publishes is that ARN and passing it straight to
//! `BatchGetReportGroups` — the only thing a template consumer can do with a `Ref` — reads the
//! group back rather than reporting it in `reportGroupsNotFound`.
//!
//! Beside it, the other half of the same agreement: a resource the owning service refused is
//! reported with THAT service's own message, wrapped as the exception its SDK raised
//! ([`a_refused_codebuild_resource_reports_its_services_own_refusal`]).
//!
//! CodeBuild is mounted by THIS suite's own router rather than by the shared harness, which no
//! other suite here needs it in — the shape every other owning service of one suite is mounted
//! in. Everything else (the awsQuery wire, the waiters, the event readers, the envelope split)
//! is the harness's, not another copy.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    assert_sdk_diagnostic, assert_sdk_diagnostic_with_attempts, call_in, envelope_parts,
    failed_resource_reason, is_a_request_id, member, physical_resource_id, settled_stack, xml_text,
    xml_texts,
};

/// The account id every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// The resource path an ARN of a CodeBuild report group carries ahead of the group's own name.
const REPORT_GROUP_ARN_PATH: &str = "report-group/";

/// The bounds CodeBuild holds a report group's name to (`ReportGroupName`,
/// `@length(min: 2, max: 128)` in that service's own model), which a GENERATED name is held to
/// as well.
const MIN_REPORT_GROUP_NAME: usize = 2;
const MAX_REPORT_GROUP_NAME: usize = 128;

/// The name CodeBuild's SDK reports that service under, which the diagnostic it appends to a
/// refused call's message states (that model's own `sdkId`).
const CODEBUILD_SDK_NAME: &str = "CodeBuild";

/// The status a resource the owning service refused is recorded under.
const FAILED_CREATE: &str = "CREATE_FAILED";

/// CloudFormation and CodeBuild on ONE engine, exactly as `core/router/src/lib.rs` mounts them:
/// a stack's create calls CodeBuild in process, so the owning service has to be there or the
/// create is refused and nothing is provisioned.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_codebuild_codebuild_20161006::EmulatedService::new(engine),
    );
    router
}

/// Call one CodeBuild operation over the awsJson1_1 wire its model declares, signed for
/// `region` — the credential scope is what routes it and what that service reads its Region
/// from.
async fn codebuild(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("codebuild.{region}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("CodeBuild_20161006.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/codebuild/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(&response.into_body()).unwrap_or(Value::Null);
    (status, payload)
}

/// The ARN a report group of `name` carries in `region`: the same total function of the Region,
/// the account and the name CodeBuild itself keys a report group by.
fn report_group_arn(region: &str, name: &str) -> String {
    format!("arn:aws:codebuild:{region}:{ACCOUNT}:{REPORT_GROUP_ARN_PATH}{name}")
}

/// A `DescribeStacks` answer's `Outputs`, as the key/value map a client reads it as.
fn outputs_of(xml: &str) -> BTreeMap<String, String> {
    xml_texts(xml, "OutputKey")
        .into_iter()
        .zip(xml_texts(xml, "OutputValue"))
        .collect()
}

/// The report group CodeBuild holds for `arn`, or `None` where it reports the ARN in
/// `reportGroupsNotFound` — the answer's own partition, read the way a client reads it.
async fn held_report_group(
    router: &MultiServiceRouter,
    region: &str,
    arn: &str,
) -> (Option<Value>, Vec<String>) {
    let (status, answer) = codebuild(
        router,
        region,
        "BatchGetReportGroups",
        &json!({ "reportGroupArns": [arn] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "BatchGetReportGroups {arn:?}: expected HTTP 200, got {status} with body {answer}"
    );
    let held = answer
        .get("reportGroups")
        .and_then(Value::as_array)
        .and_then(|groups| groups.first())
        .cloned();
    let not_found = answer
        .get("reportGroupsNotFound")
        .and_then(Value::as_array)
        .map(|arns| {
            arns.iter()
                .filter_map(|arn| arn.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    (held, not_found)
}

/// One row of the lifecycle table: a template, and what the rule says the report group it
/// declares must then be in CodeBuild.
struct Row {
    case: &'static str,
    /// The Region the row deploys in, which is the Region the group is created in and the one
    /// its ARN carries.
    region: &'static str,
    /// The template body, in the form the row writes it (JSON or YAML).
    template: &'static str,
    /// The name the template declares, or `None` for a template that names nothing — whose
    /// group carries the name CloudFormation generated.
    declared_name: Option<&'static str>,
    /// The `type` `BatchGetReportGroups` must report.
    expected_type: &'static str,
    /// The `exportConfig` it must report, built from what the row declares.
    expected_export_config: fn() -> Value,
    /// The tags the group's own declaration asks for.
    expected_tags: &'static [(&'static str, &'static str)],
}

const ROWS: &[Row] = &[
    Row {
        case: "a named TEST group in JSON with no export and tags",
        region: "us-west-2",
        template: r#"{
            "AWSTemplateFormatVersion": "2010-09-09",
            "Description": "a CodeBuild report group",
            "Resources": {
                "Reports": {
                    "Type": "AWS::CodeBuild::ReportGroup",
                    "Properties": {
                        "Name": "unit-test-reports",
                        "Type": "TEST",
                        "ExportConfig": { "ExportConfigType": "NO_EXPORT" },
                        "Tags": [
                            { "Key": "Owner", "Value": "orders" },
                            { "Key": "Tier", "Value": "prod" }
                        ]
                    }
                }
            },
            "Outputs": {
                "GroupRef": { "Value": { "Ref": "Reports" } },
                "GroupArn": { "Value": { "Fn::GetAtt": ["Reports", "Arn"] } }
            }
        }"#,
        declared_name: Some("unit-test-reports"),
        expected_type: "TEST",
        expected_export_config: || json!({"exportConfigType": "NO_EXPORT"}),
        expected_tags: &[("Owner", "orders"), ("Tier", "prod")],
    },
    Row {
        case: "a named CODE_COVERAGE group in YAML exporting to S3, every destination \
               member declared",
        region: "us-east-1",
        template: "Resources:\n  \
                   Reports:\n    \
                   Type: AWS::CodeBuild::ReportGroup\n    \
                   Properties:\n      \
                   Name: coverage-reports\n      \
                   Type: CODE_COVERAGE\n      \
                   ExportConfig:\n        \
                   ExportConfigType: S3\n        \
                   S3Destination:\n          \
                   Bucket: coverage-raw-data\n          \
                   BucketOwner: '000000000000'\n          \
                   Path: coverage/runs\n          \
                   Packaging: ZIP\n          \
                   EncryptionKey: arn:aws:kms:us-east-1:000000000000:alias/aws/s3\n          \
                   EncryptionDisabled: false\n\
                   Outputs:\n  \
                   GroupRef:\n    \
                   Value: !Ref Reports\n  \
                   GroupArn:\n    \
                   Value: !GetAtt Reports.Arn\n",
        declared_name: Some("coverage-reports"),
        expected_type: "CODE_COVERAGE",
        expected_export_config: || {
            json!({
                "exportConfigType": "S3",
                "s3Destination": {
                    "bucket": "coverage-raw-data",
                    "bucketOwner": "000000000000",
                    "path": "coverage/runs",
                    "packaging": "ZIP",
                    "encryptionKey": "arn:aws:kms:us-east-1:000000000000:alias/aws/s3",
                    "encryptionDisabled": false,
                },
            })
        },
        expected_tags: &[],
    },
    Row {
        case: "a group the template does not name, whose reports go with it on delete",
        region: "eu-west-1",
        template: r#"{
            "Resources": {
                "Reports": {
                    "Type": "AWS::CodeBuild::ReportGroup",
                    "Properties": {
                        "Type": "TEST",
                        "ExportConfig": { "ExportConfigType": "NO_EXPORT" },
                        "DeleteReports": true,
                        "Tags": { "Owner": "platform" }
                    }
                }
            },
            "Outputs": {
                "GroupRef": { "Value": { "Ref": "Reports" } },
                "GroupArn": { "Value": { "Fn::GetAtt": ["Reports", "Arn"] } }
            }
        }"#,
        declared_name: None,
        expected_type: "TEST",
        expected_export_config: || json!({"exportConfigType": "NO_EXPORT"}),
        expected_tags: &[("Owner", "platform")],
    },
];

/// Every row: the handle the stack publishes for its `AWS::CodeBuild::ReportGroup` is the ARN
/// CodeBuild keys the group by, the group really is there configured as the template declared
/// it, a resource policy can be attached to that handle and read back, and deleting the stack
/// releases the group there.
///
/// The rows differ along what the rule generalises over: whether the template NAMES the group
/// or leaves the name to CloudFormation, whether it is written in JSON or YAML, which `Type` it
/// declares, which export configuration it carries, whether it declares tags, and the Region
/// the stack is deployed in.
#[tokio::test]
async fn a_stack_provisions_the_codebuild_report_group_its_template_declares() {
    let router = router();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let region = row.region;
        let stack_name = format!("codebuild-report-group-stack-{index}");

        let (status, body) = call_in(
            &router,
            region,
            "CreateStack",
            &[
                member("StackName", &stack_name),
                member("TemplateBody", row.template),
                member("Tags.member.1.Key", "Stack"),
                member("Tags.member.1.Value", "codebuild-suite"),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
        );

        let described = settled_stack(case, &router, region, &stack_name).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the stack to reach CREATE_COMPLETE, got {described}"
        );

        // The physical id IS the ARN CodeBuild addresses the group by, over the name the
        // template asked for or the one CloudFormation generated for a template that named
        // nothing — which is held to the name CodeBuild accepts.
        let physical_id = physical_resource_id_in(&router, case, region, &stack_name).await;
        let name = physical_id
            .split_once(REPORT_GROUP_ARN_PATH)
            .map(|(_, name)| name.to_string())
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected a report group ARN, got {physical_id:?}")
            });
        if let Some(declared) = row.declared_name {
            assert_eq!(
                name, declared,
                "case {case:?}: expected the id to be the ARN over the declared name \
                 {declared:?}, got {physical_id:?}"
            );
        }
        let name_length = name.chars().count();
        assert!(
            (MIN_REPORT_GROUP_NAME..=MAX_REPORT_GROUP_NAME).contains(&name_length),
            "case {case:?}: expected a name inside CodeBuild's own ReportGroupName rule, got \
             {name:?}"
        );
        let arn = report_group_arn(region, &name);
        assert_eq!(
            physical_id, arn,
            "case {case:?}: expected the physical id to be {arn}, got {physical_id:?}"
        );

        let outputs = outputs_of(&described);
        assert_eq!(
            outputs.get("GroupRef"),
            Some(&arn),
            "case {case:?}: expected Ref to be the report group's ARN {arn}, got {:?}",
            outputs.get("GroupRef")
        );
        assert_eq!(
            outputs.get("GroupArn"),
            Some(&arn),
            "case {case:?}: expected Fn::GetAtt Arn to be {arn}, got {:?}",
            outputs.get("GroupArn")
        );

        // And CodeBuild itself resolves the id the stack published — the one value a template
        // consumer has — to the report group the template declared.
        let (held, not_found) = held_report_group(&router, region, &physical_id).await;
        assert!(
            not_found.is_empty(),
            "case {case:?}: expected the id the stack published to be found, got \
             reportGroupsNotFound {not_found:?}"
        );
        let held = held.unwrap_or_else(|| {
            panic!("case {case:?}: expected BatchGetReportGroups to report the group for {arn}")
        });
        assert_eq!(
            held.get("arn").and_then(Value::as_str),
            Some(arn.as_str()),
            "case {case:?}: expected the group's ARN to be {arn}, got {held}"
        );
        assert_eq!(
            held.get("name").and_then(Value::as_str),
            Some(name.as_str()),
            "case {case:?}: expected the group to carry the stack's name, got {held}"
        );
        assert_eq!(
            held.get("type").and_then(Value::as_str),
            Some(row.expected_type),
            "case {case:?}: expected the declared type, got {held}"
        );
        let expected_export_config = (row.expected_export_config)();
        assert_eq!(
            held.get("exportConfig"),
            Some(&expected_export_config),
            "case {case:?}: expected the declared export configuration \
             {expected_export_config}, got {held}"
        );
        assert_eq!(
            held.get("status").and_then(Value::as_str),
            Some("ACTIVE"),
            "case {case:?}: a created report group is usable at once, got {held}"
        );

        // The tags the declaration asked for are on the group, beside the stack's own and the
        // three CloudFormation records itself — CodeBuild's own `Tag` shape admits that key
        // namespace, so nothing is left off.
        let reported: BTreeMap<String, String> = held
            .get("tags")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: no 'tags' list in {held}"))
            .iter()
            .filter_map(|tag| {
                Some((
                    tag.get("key")?.as_str()?.to_string(),
                    tag.get("value")?.as_str()?.to_string(),
                ))
            })
            .collect();
        for (key, value) in row.expected_tags {
            assert_eq!(
                reported.get(*key).map(String::as_str),
                Some(*value),
                "case {case:?}: expected tag {key:?} to be {value:?}, got {reported:?}"
            );
        }
        assert_eq!(
            reported.get("Stack").map(String::as_str),
            Some("codebuild-suite"),
            "case {case:?}: expected the stack's own tag to be propagated, got {reported:?}"
        );
        assert_eq!(
            reported
                .get("aws:cloudformation:logical-id")
                .map(String::as_str),
            Some("Reports"),
            "case {case:?}: expected CloudFormation's own record of the logical id, got \
             {reported:?}"
        );

        // What the stack provisioned is addressable as a resource of CodeBuild's own: a
        // resource policy attaches to that ARN and reads back. The document is written in the
        // form CodeBuild RENDERS a policy in — compact, with the one action a scalar — so the
        // read compares the very text this submitted; the rendering itself is that service's
        // own suite (`resource_policy_rendering`).
        let policy = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": {"AWS": "arn:aws:iam::222222222222:root"},
                "Action": "codebuild:BatchGetReportGroups",
                "Resource": arn,
            }],
        })
        .to_string();
        let (status, stored) = codebuild(
            &router,
            region,
            "PutResourcePolicy",
            &json!({ "resourceArn": arn, "policy": policy }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from PutResourcePolicy on the stack's group, got \
             {status} with body {stored}"
        );
        let (status, read) = codebuild(
            &router,
            region,
            "GetResourcePolicy",
            &json!({ "resourceArn": arn }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from GetResourcePolicy, got {status} with body \
             {read}"
        );
        assert_eq!(
            read.get("policy").and_then(Value::as_str),
            Some(policy.as_str()),
            "case {case:?}: expected the stored policy document back, got {read}"
        );

        // Deleting the stack releases the report group CodeBuild holds for it.
        let (status, body) = call_in(
            &router,
            region,
            "DeleteStack",
            &[member("StackName", &stack_name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {body}"
        );
        let (held, not_found) = held_report_group(&router, region, &arn).await;
        assert!(
            held.is_none() && not_found == vec![arn.clone()],
            "case {case:?}: expected the group to be gone once the stack deleted it, got \
             {held:?} with reportGroupsNotFound {not_found:?}"
        );
    }
}

/// The physical id the stack reports for its one declared resource, read in `region`: the
/// harness's own reader is signed for its default Region, and these rows deploy in three.
async fn physical_resource_id_in(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    stack: &str,
) -> String {
    if region == crate::harness::REGION {
        return physical_resource_id(router, case, stack, "Reports").await;
    }
    let (status, body) = call_in(
        router,
        region,
        "DescribeStackResource",
        &[
            member("StackName", stack),
            member("LogicalResourceId", "Reports"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStackResource, got {status} with body \
         {body}"
    );
    xml_text(&body, "PhysicalResourceId")
        .unwrap_or_else(|| panic!("case {case:?}: no physical id for Reports in {body}"))
}

/// A declaration CodeBuild REFUSES does not report a resource nothing created: the stack fails
/// with that service's own refusal, and the report group the declaration named is not in
/// CodeBuild afterwards.
///
/// The rows differ along WHAT is refused: a name a client already holds, an S3 export that
/// names no bucket, and a report type the model does not declare.
#[tokio::test]
async fn a_report_group_the_owning_service_refuses_fails_the_stack() {
    let router = router();
    let region = "us-east-2";

    // The report group a client already holds, which the first row re-declares.
    let (status, created) = codebuild(
        &router,
        region,
        "CreateReportGroup",
        &json!({
            "name": "already-there",
            "type": "TEST",
            "exportConfig": {"exportConfigType": "NO_EXPORT"},
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the client's own CreateReportGroup to succeed, got {status} with body {created}"
    );

    // (case, the resource's declared properties, the name the declaration asks for, and whether
    // a group of that name must still be held once the stack has failed — true only where a
    // client created it)
    let rows: Vec<(&str, Value, &str, bool)> = vec![
        (
            "a report group name a client already holds",
            json!({
                "Name": "already-there",
                "Type": "TEST",
                "ExportConfig": {"ExportConfigType": "NO_EXPORT"},
            }),
            "already-there",
            true,
        ),
        (
            "an S3 export configuration that names no bucket",
            json!({
                "Name": "exports-nowhere",
                "Type": "TEST",
                "ExportConfig": {"ExportConfigType": "S3", "S3Destination": {"Path": "runs"}},
            }),
            "exports-nowhere",
            false,
        ),
        (
            "a report type the model does not declare",
            json!({
                "Name": "not-a-report-type",
                "Type": "SPREADSHEET",
                "ExportConfig": {"ExportConfigType": "NO_EXPORT"},
            }),
            "not-a-report-type",
            false,
        ),
    ];

    for (index, (case, properties, name, held_by_a_client)) in rows.into_iter().enumerate() {
        let stack_name = format!("codebuild-report-group-refusal-{index}");
        let template = json!({
            "Resources": { "Reports": {
                "Type": "AWS::CodeBuild::ReportGroup",
                "Properties": properties,
            }}
        })
        .to_string();

        let (status, body) = call_in(
            &router,
            region,
            "CreateStack",
            &[
                member("StackName", &stack_name),
                member("TemplateBody", &template),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
        );

        let described = settled_stack(case, &router, region, &stack_name).await;
        let stack_status = xml_text(&described, "StackStatus").unwrap_or_default();
        assert!(
            stack_status.contains("ROLLBACK") || stack_status.contains("FAILED"),
            "case {case:?}: expected the stack not to report success, got {stack_status:?} in \
             {described}"
        );

        // Nothing the refused declaration asked for is in CodeBuild — bar the group a client
        // created, which the stack never owned.
        let arn = report_group_arn(region, name);
        let (held, not_found) = held_report_group(&router, region, &arn).await;
        assert_eq!(
            held.is_some(),
            held_by_a_client,
            "case {case:?}: expected the group present={held_by_a_client} after the failed \
             stack, got {held:?} with reportGroupsNotFound {not_found:?}"
        );
    }

    // The client's own group is still exactly the one it created, under its own ARN.
    let client_arn = report_group_arn(region, "already-there");
    let (held, not_found) = held_report_group(&router, region, &client_arn).await;
    let held = held.unwrap_or_else(|| {
        panic!(
            "expected the client's own group to still be reported for {client_arn}, got \
             reportGroupsNotFound {not_found:?}"
        )
    });
    assert_eq!(
        held.get("name").and_then(Value::as_str),
        Some("already-there"),
        "expected the client's own group to keep its name, got {held}"
    );
    assert_eq!(
        held.get("type").and_then(Value::as_str),
        Some("TEST"),
        "expected the client's own group to keep the type it was created with, got {held}"
    );
}

/// RULE: a resource whose owning service refused the call is reported with THAT service's own
/// message, wrapped exactly as the exception its SDK raised — the message, then the service as
/// its SDK names it, the HTTP status it answered and the call's own request id — inside
/// CloudFormation's own resource-handler frame.
///
/// The rows differ along what the rule generalises over: which CodeBuild resource type the
/// declaration is of, which of its calls is refused and which rule of that service refuses it
/// (a nested structure left incomplete, a value outside an enumerated type at the top level of
/// the request, one nested two structures deep, and a nested structure of a PROJECT that names
/// no location for the cache it configures) — and, with the type, which PROVIDER
/// relayed the refusal, since the shape of the diagnostic is the provider's: the report group's
/// SDK counts the attempts it made at the call after the envelope and the project's words no
/// count at all. Neither the message nor the status is written out here: each row makes the
/// SAME call directly to CodeBuild and asserts the stack quoted what that service answered, so
/// a changed sentence is reported in one place rather than pinned twice.
#[tokio::test]
async fn a_refused_codebuild_resource_reports_its_services_own_refusal() {
    let router = router();
    let region = "eu-central-1";

    // (case, the logical id's resource type, its declared properties, the call that earns the
    // same refusal from CodeBuild directly, and whether that resource's provider words the
    // attempt count after the envelope)
    let rows: Vec<(&str, &str, Value, &str, Value, bool)> = vec![
        (
            "an S3 export configuration that names no bucket",
            "AWS::CodeBuild::ReportGroup",
            json!({
                "Name": "exports-nowhere",
                "Type": "TEST",
                "ExportConfig": {"ExportConfigType": "S3", "S3Destination": {"Path": "runs"}},
            }),
            "CreateReportGroup",
            json!({
                "name": "exports-nowhere",
                "type": "TEST",
                "exportConfig": {"exportConfigType": "S3", "s3Destination": {"path": "runs"}},
            }),
            true,
        ),
        (
            "a report type outside the set that service admits",
            "AWS::CodeBuild::ReportGroup",
            json!({
                "Name": "not-a-report-type",
                "Type": "SPREADSHEET",
                "ExportConfig": {"ExportConfigType": "NO_EXPORT"},
            }),
            "CreateReportGroup",
            json!({
                "name": "not-a-report-type",
                "type": "SPREADSHEET",
                "exportConfig": {"exportConfigType": "NO_EXPORT"},
            }),
            true,
        ),
        (
            "a build environment asking for compute outside the set that member admits",
            "AWS::CodeBuild::Project",
            json!({
                "Name": "no-such-compute",
                "ServiceRole": format!("arn:aws:iam::{ACCOUNT}:role/codebuild-suite"),
                "Artifacts": {"Type": "NO_ARTIFACTS"},
                "Source": {"Type": "NO_SOURCE", "BuildSpec": "version: 0.2"},
                "Environment": {
                    "Type": "LINUX_CONTAINER",
                    "Image": "aws/codebuild/standard:7.0",
                    "ComputeType": "BUILD_GENERAL1_NONEXISTENT",
                },
            }),
            "CreateProject",
            json!({
                "name": "no-such-compute",
                "serviceRole": format!("arn:aws:iam::{ACCOUNT}:role/codebuild-suite"),
                "artifacts": {"type": "NO_ARTIFACTS"},
                "source": {"type": "NO_SOURCE", "buildspec": "version: 0.2"},
                "environment": {
                    "type": "LINUX_CONTAINER",
                    "image": "aws/codebuild/standard:7.0",
                    "computeType": "BUILD_GENERAL1_NONEXISTENT",
                },
            }),
            false,
        ),
        (
            "a cache held in the object store that names no bucket",
            "AWS::CodeBuild::Project",
            json!({
                "Name": "cache-nowhere",
                "ServiceRole": format!("arn:aws:iam::{ACCOUNT}:role/codebuild-suite"),
                "Artifacts": {"Type": "NO_ARTIFACTS"},
                "Source": {"Type": "NO_SOURCE", "BuildSpec": "version: 0.2"},
                "Environment": {
                    "Type": "LINUX_CONTAINER",
                    "Image": "aws/codebuild/standard:7.0",
                    "ComputeType": "BUILD_GENERAL1_SMALL",
                },
                "Cache": {"Type": "S3"},
            }),
            "CreateProject",
            json!({
                "name": "cache-nowhere",
                "serviceRole": format!("arn:aws:iam::{ACCOUNT}:role/codebuild-suite"),
                "artifacts": {"type": "NO_ARTIFACTS"},
                "source": {"type": "NO_SOURCE", "buildspec": "version: 0.2"},
                "environment": {
                    "type": "LINUX_CONTAINER",
                    "image": "aws/codebuild/standard:7.0",
                    "computeType": "BUILD_GENERAL1_SMALL",
                },
                "cache": {"type": "S3"},
            }),
            false,
        ),
    ];

    for (index, (case, resource_type, properties, operation, request, counts_attempts)) in
        rows.into_iter().enumerate()
    {
        // What CodeBuild itself answers for that call: the status and the sentence the stack has
        // to quote. The call is refused, so it leaves nothing behind for the stack to collide
        // with.
        let (refused_status, answered) = codebuild(&router, region, operation, &request).await;
        assert!(
            !(200..300).contains(&refused_status),
            "case {case:?}: expected CodeBuild to refuse {operation}, got {refused_status} with \
             body {answered}"
        );
        let refusal = answered
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: expected a message in {answered}"))
            .to_string();

        let stack_name = format!("codebuild-refusal-reason-{index}");
        let template = json!({
            "Resources": { "Declared": {
                "Type": resource_type,
                "Properties": properties,
            }}
        })
        .to_string();
        let (status, body) = call_in(
            &router,
            region,
            "CreateStack",
            &[
                member("StackName", &stack_name),
                member("TemplateBody", &template),
                member("DisableRollback", "true"),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
        );

        let reason =
            failed_resource_reason(case, &router, region, &stack_name, "Declared", FAILED_CREATE)
                .await;
        let (quoted, token, class) = envelope_parts(case, &reason);
        assert!(
            quoted.starts_with(&refusal),
            "case {case:?}: expected the reason to quote CodeBuild's own sentence {refusal:?}, \
             got {quoted:?}"
        );
        if counts_attempts {
            assert_sdk_diagnostic_with_attempts(case, &quoted, CODEBUILD_SDK_NAME, refused_status);
        } else {
            assert_sdk_diagnostic(case, &quoted, CODEBUILD_SDK_NAME, refused_status);
        }
        assert!(
            is_a_request_id(&token),
            "case {case:?}: expected the token of the resource request, got {token:?}"
        );
        assert!(
            !class.is_empty() && class.chars().all(|held| held.is_ascii_alphabetic()),
            "case {case:?}: expected the class the failure was filed under, got {class:?}"
        );
    }
}
