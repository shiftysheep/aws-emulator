// SPDX-License-Identifier: CC0-1.0

//! A stack that declares a plain `AWS::S3::Bucket` BESIDE AWS Backup's audit and
//! restore-testing resource types reaches `CREATE_COMPLETE` in whatever Region it is deployed
//! in, with request authentication ON.
//!
//! RULE under test: **CloudFormation provisions every resource a template declares by calling
//! the service that OWNS it at the endpoint of the STACK's own Region, signing for that same
//! Region — so each declared resource reaches `CREATE_COMPLETE` and is readable through its
//! owning service's own API in that Region, whatever Region the stack was created in.** A stack
//! is not partly deployed: one provider whose call its own service refuses fails that resource
//! and rolls the whole stack back, so an estate spanning two owning services is where the rule
//! is observable at all.
//!
//! Amazon S3 is the service that refuses such a mis-addressed call rather than serving it: a
//! SigV4 credential scope is part of the signing key, so a request whose scope names another
//! Region than the endpoint it reached could not have been signed for that endpoint, and S3
//! answers it for its authorization header. That judgement is made ONLY for a request whose
//! signature this process can reproduce, which is why this suite turns request authentication ON
//! — the setting a served emulator runs under, and the only one in which the rule is observable —
//! and signs every call with this process's own published credential, through the one signer this
//! crate puts on an in-process call
//! ([`crate::callback_signature::sign_with_the_emulators_credentials`]).
//!
//! Why it matters: a client deploying a Backup estate with an S3 destination outside the default
//! Region otherwise watches the whole stack roll back on its bucket — the report plan, the
//! restore testing plan and its selection never created, so none of the reads it would make
//! afterwards are answerable.
//!
//! The rows differ along what the rule generalises over: the REGION the stack is deployed in
//! (the one an unspecified bucket location constraint stands for, another of the same partition,
//! and one on another continent) and WHICH AWS Backup resources stand beside the bucket (an audit
//! report plan whose delivery channel names that very bucket; a vault, a restore testing plan and
//! a selection of it).
//!
//! Every expected value is computed from what the row declares, except the uniquifier AWS Backup
//! mints into a plan's ARN and the vault ARN that service minted, which are read off what the
//! stack and that service report and resolved against each other.
//!
//! Every wait here is on the CONDITION the next step needs, looked at again until it holds or the
//! target's shared deadline passes, so a loaded host cannot decide an outcome.

use std::collections::BTreeMap;
use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::callback_signature::sign_with_the_emulators_credentials;
use crate::harness::{
    member, router_with_engine, xml_blocks, xml_text, xml_unescape, SETTLE_DEADLINE,
    SETTLE_POLL_INTERVAL,
};

/// The status a resource and a stack carry once their create is done.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The account every resource this emulator holds belongs to.
const ACCOUNT: &str = ::engine::EMULATOR_ACCOUNT_ID;

/// The IAM role a restore testing selection names, as the literal ARN a declaration carries: AWS
/// Backup stores the ARN the declaration states, and the role itself is no part of this rule.
const RESTORE_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/AWSBackupDefaultServiceRole";

/// The report template the audit plan asks for, one of the values
/// `ReportSetting$ReportTemplate` publishes.
const REPORT_TEMPLATE: &str = "BACKUP_JOB_REPORT";

/// The protected resource type the restore testing selection picks.
const PROTECTED_RESOURCE_TYPE: &str = "EBS";

/// A router carrying this service beside the ones that own the types these templates declare —
/// Amazon S3 among the harness's own, and AWS Backup mounted here on the SAME engine — with
/// request authentication ON.
fn authenticating_router() -> MultiServiceRouter {
    let (mut router, engine) = router_with_engine();
    router.register_service(
        service_com_amazonaws_backup_cryocontrollerusermanager::EmulatedService::new(engine),
    );
    router.set_request_authentication(true);
    router
}

/// One request to `signing_name`'s endpoint in `region`, REALLY signed with this process's own
/// published credential, dispatched through the router and answered with the HTTP status and the
/// body.
async fn signed_call(
    router: &MultiServiceRouter,
    signing_name: &str,
    region: &str,
    method: &str,
    path: &str,
    form: Option<String>,
) -> (u16, String) {
    let host = format!("{signing_name}.{region}.amazonaws.com");
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", &host);
    if form.is_some() {
        builder = builder.header("content-type", "application/x-www-form-urlencoded");
    }
    let mut request = builder
        .body(form.unwrap_or_default().into_bytes())
        .expect("a well-formed request");
    sign_with_the_emulators_credentials(region, &mut request, signing_name, region);
    let (parts, body) = request.into_parts();
    let request = http::Request::from_parts(parts, bytes::Bytes::from(body));
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(&response.into_body()).to_string();
    (status, body)
}

/// One CloudFormation action over its awsQuery wire, signed for `region`.
async fn cfn(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    members: &[(String, String)],
) -> (u16, String) {
    let mut form = form_urlencoded::Serializer::new(String::new());
    form.append_pair("Action", action);
    form.append_pair("Version", "2010-05-15");
    for (key, value) in members {
        form.append_pair(key, value);
    }
    signed_call(router, "cloudformation", region, "POST", "/", Some(form.finish())).await
}

/// One AWS Backup read over its restJson1 wire, signed for `region`, as the JSON document that
/// service answered.
async fn backup(router: &MultiServiceRouter, region: &str, path: &str) -> (u16, Value) {
    let (status, body) = signed_call(router, "backup", region, "GET", path, None).await;
    (status, serde_json::from_str(&body).unwrap_or(Value::Null))
}

/// One Amazon S3 read of a bucket's sub-resource, signed for and addressed at `region`'s own
/// endpoint — the endpoint that serves a bucket of that Region.
async fn s3(router: &MultiServiceRouter, region: &str, path: &str) -> (u16, String) {
    signed_call(router, "s3", region, "GET", path, None).await
}

/// The `(LogicalResourceId, ResourceStatus, ResourceStatusReason)` triples the stack reports for
/// the resources that FAILED, for the message of a row that did not reach `CREATE_COMPLETE`.
async fn resource_failures(
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
) -> Vec<(String, String, String)> {
    let (_, body) = cfn(
        router,
        region,
        "DescribeStackEvents",
        &[member("StackName", stack)],
    )
    .await;
    xml_blocks(&body, "member")
        .iter()
        .map(|event| {
            (
                xml_text(event, "LogicalResourceId").unwrap_or_default(),
                xml_text(event, "ResourceStatus").unwrap_or_default(),
                xml_text(event, "ResourceStatusReason")
                    .map(|reason| xml_unescape(&reason))
                    .unwrap_or_default(),
            )
        })
        .filter(|(_, status, _)| status.ends_with("_FAILED"))
        .collect()
}

/// Wait for the stack to leave its in-progress status and answer the `DescribeStacks` body that
/// reported it settled.
///
/// The deadline and the interval are the target's shared ones ([`SETTLE_DEADLINE`],
/// [`SETTLE_POLL_INTERVAL`]), so this wait cannot drift from the waiter every other suite polls
/// with; only the CALL differs, since the shared one presents an authorization header this
/// router — which verifies signatures — would refuse.
async fn settled_stack(case: &str, router: &MultiServiceRouter, region: &str, stack: &str) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (code, body) = cfn(
            router,
            region,
            "DescribeStacks",
            &[member("StackName", stack)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeStacks must answer, got {code} {body}"
        );
        let reported = xml_text(&body, "StackStatus").unwrap_or_default();
        if !reported.is_empty() && !reported.ends_with("_IN_PROGRESS") {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {stack} to settle, it is still {reported:?}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// The stack's resources as the logical-id -> status map and the logical-id -> physical id map a
/// client reads them as: each `member` carries all three, so each pair is read from the member
/// that carries BOTH rather than by zipping two document-ordered lists.
async fn stack_resources(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
) -> (BTreeMap<String, String>, BTreeMap<String, String>) {
    let (code, body) = cfn(
        router,
        region,
        "DescribeStackResources",
        &[member("StackName", stack)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackResources must answer, got {code} {body}"
    );
    let mut statuses = BTreeMap::new();
    let mut physical_ids = BTreeMap::new();
    for resource in xml_blocks(&body, "member") {
        let Some(logical_id) = xml_text(&resource, "LogicalResourceId") else {
            continue;
        };
        if let Some(status) = xml_text(&resource, "ResourceStatus") {
            statuses.insert(logical_id.clone(), status);
        }
        if let Some(physical_id) = xml_text(&resource, "PhysicalResourceId") {
            physical_ids.insert(logical_id, physical_id);
        }
    }
    (statuses, physical_ids)
}

/// What a row reads back out of AWS Backup once its stack is up — the resources the template
/// declared beside the bucket.
enum Estate {
    /// An audit report plan, read by the NAME the declaration gave it; the bucket its delivery
    /// channel names is the stack's own.
    ReportPlan {
        logical_id: &'static str,
        name: &'static str,
    },
    /// A restore testing plan and one selection of it, each read by the name the declaration gave
    /// it, beside the vault whose recovery points the plan tests.
    RestoreTesting {
        plan_logical_id: &'static str,
        plan_name: &'static str,
        selection_logical_id: &'static str,
        selection_name: &'static str,
        vault: &'static str,
    },
}

/// One row: the Region the stack is deployed in, the template it deploys, and what the rule says
/// must then be true of the resources it declared.
struct Row {
    case: &'static str,
    region: &'static str,
    stack_name: &'static str,
    /// The bucket the template declares, under the logical id it declares it with.
    bucket: &'static str,
    bucket_logical_id: &'static str,
    /// The `LocationConstraint` Amazon S3 reports for a bucket of this Region — empty for
    /// `us-east-1`, whose buckets carry none at all ("buckets in Region us-east-1 have a
    /// LocationConstraint of null").
    location: &'static str,
    template: String,
    estate: Estate,
}

/// The template of a report-plan row: a plain bucket and an audit report plan delivered into it.
fn report_plan_template(bucket_logical_id: &str, bucket: &str, plan_name: &str) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "an audit report plan delivered into a bucket of the same stack",
        "Resources": {
            bucket_logical_id: {
                "Type": "AWS::S3::Bucket",
                "DeletionPolicy": "Delete",
                "Properties": {"BucketName": bucket},
            },
            "ReportPlan": {
                "Type": "AWS::Backup::ReportPlan",
                "Properties": {
                    "ReportPlanName": plan_name,
                    "ReportDeliveryChannel": {
                        "S3BucketName": {"Ref": bucket_logical_id},
                        "Formats": ["CSV"],
                    },
                    "ReportSetting": {"ReportTemplate": REPORT_TEMPLATE},
                },
            },
        },
    })
    .to_string()
}

/// The template of a restore-testing row: a vault, a plain bucket, a restore testing plan and one
/// selection of it — the shape a Backup estate with an S3 destination is declared in.
fn restore_testing_template(
    bucket_logical_id: &str,
    bucket: &str,
    vault: &str,
    plan_name: &str,
    selection_name: &str,
) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "a vault, a bucket, a restore testing plan and its selection",
        "Resources": {
            "Vault": {
                "Type": "AWS::Backup::BackupVault",
                "Properties": {"BackupVaultName": vault},
            },
            bucket_logical_id: {
                "Type": "AWS::S3::Bucket",
                "DeletionPolicy": "Delete",
                "Properties": {"BucketName": bucket},
            },
            "TestPlan": {
                "Type": "AWS::Backup::RestoreTestingPlan",
                "Properties": {
                    "RestoreTestingPlanName": plan_name,
                    "ScheduleExpression": "cron(0 5 ? * * *)",
                    "RecoveryPointSelection": {
                        "Algorithm": "LATEST_WITHIN_WINDOW",
                        // "You can include specific ARNs"
                        // (`RestoreTestingRecoveryPointSelection$IncludeVaults`), so the vault is
                        // named by the ARN AWS Backup minted for it.
                        "IncludeVaults": [{"Fn::GetAtt": ["Vault", "BackupVaultArn"]}],
                        "RecoveryPointTypes": ["SNAPSHOT"],
                        "SelectionWindowDays": 30,
                    },
                },
            },
            "TestSelection": {
                "Type": "AWS::Backup::RestoreTestingSelection",
                "Properties": {
                    "RestoreTestingPlanName": {"Ref": "TestPlan"},
                    "RestoreTestingSelectionName": selection_name,
                    "ProtectedResourceType": PROTECTED_RESOURCE_TYPE,
                    "IamRoleArn": RESTORE_ROLE_ARN,
                    "ProtectedResourceArns": ["*"],
                },
            },
        },
    })
    .to_string()
}

fn rows() -> Vec<Row> {
    vec![
        // A bucket declared beside an audit report plan, deployed in a Region other than the one
        // an unspecified bucket location constraint stands for.
        Row {
            case: "a report plan and its delivery bucket in another Region",
            region: "us-west-2",
            stack_name: "xsvc-rplan-west",
            bucket: "xsvc-rplan-west-reports",
            bucket_logical_id: "Bucket",
            location: "us-west-2",
            template: report_plan_template("Bucket", "xsvc-rplan-west-reports", "xsvc_rplan_west"),
            estate: Estate::ReportPlan {
                logical_id: "ReportPlan",
                name: "xsvc_rplan_west",
            },
        },
        // The same estate in the Region whose buckets report no location constraint at all: the
        // rule is about the Region the stack was created in, whichever that is.
        Row {
            case: "the same estate in the Region whose buckets report no location constraint",
            region: "us-east-1",
            stack_name: "xsvc-rplan-east",
            bucket: "xsvc-rplan-east-reports",
            bucket_logical_id: "ReportBucket",
            location: "",
            template: report_plan_template(
                "ReportBucket",
                "xsvc-rplan-east-reports",
                "xsvc_rplan_east",
            ),
            estate: Estate::ReportPlan {
                logical_id: "ReportPlan",
                name: "xsvc_rplan_east",
            },
        },
        // A vault, a bucket, a restore testing plan and a selection of it, on another continent.
        Row {
            case: "a restore testing plan and selection beside a vault and a bucket",
            region: "eu-central-1",
            stack_name: "xsvc-rtp-central",
            bucket: "xsvc-rtp-central-artefacts",
            bucket_logical_id: "Bucket",
            location: "eu-central-1",
            template: restore_testing_template(
                "Bucket",
                "xsvc-rtp-central-artefacts",
                "xsvc-rtp-central-vault",
                "xsvc_rtp_central",
                "xsvc_rtp_selection",
            ),
            estate: Estate::RestoreTesting {
                plan_logical_id: "TestPlan",
                plan_name: "xsvc_rtp_central",
                selection_logical_id: "TestSelection",
                selection_name: "xsvc_rtp_selection",
                vault: "xsvc-rtp-central-vault",
            },
        },
    ]
}

/// RULE: a stack that declares an `AWS::S3::Bucket` beside AWS Backup's audit and restore-testing
/// types reaches `CREATE_COMPLETE` in whatever Region it is deployed in, with every declared
/// resource `CREATE_COMPLETE`, the bucket living in that Region and each Backup resource readable
/// there — because every call a provider makes is addressed at the endpoint of the Region it signs
/// for.
#[tokio::test]
async fn a_backup_estate_with_a_bucket_completes_in_the_stacks_region() {
    for row in rows() {
        let case = row.case;
        let router = authenticating_router();
        let region = row.region;

        let (code, created) = cfn(
            &router,
            region,
            "CreateStack",
            &[
                member("StackName", row.stack_name),
                member("TemplateBody", &row.template),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );

        let described = settled_stack(case, &router, region, row.stack_name).await;
        let reached = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            reached, CREATE_COMPLETE,
            "case {case:?}: expected the deploy to complete, got {reached:?} with the failures {:?}",
            resource_failures(&router, region, row.stack_name).await
        );

        // Every resource the template declared is up, the bucket among them: a stack that rolls
        // back carries a CREATE_FAILED row for the resource its provider could not create.
        let (statuses, physical_ids) =
            stack_resources(case, &router, region, row.stack_name).await;
        assert!(
            statuses.contains_key(row.bucket_logical_id),
            "case {case:?}: expected the bucket among the stack's resources, got {statuses:?}"
        );
        for (logical_id, status) in &statuses {
            assert_eq!(
                status, CREATE_COMPLETE,
                "case {case:?}: expected {logical_id} {CREATE_COMPLETE}, got {status:?} in \
                 {statuses:?}"
            );
        }
        assert_eq!(
            physical_ids.get(row.bucket_logical_id).map(String::as_str),
            Some(row.bucket),
            "case {case:?}: expected the declared bucket name for {:?}, got {physical_ids:?}",
            row.bucket_logical_id
        );

        // ...the bucket lives in the Region the stack was deployed in, and is served there to a
        // call signed for it.
        let (code, located) = s3(&router, region, &format!("/{}?location", row.bucket)).await;
        assert_eq!(
            code, 200,
            "case {case:?}: GetBucketLocation must answer at the Region's own endpoint, got \
             {code} {located}"
        );
        // The element is this answer's own ROOT, which the serializer writes with its XML
        // namespace, so it is read as a BLOCK rather than by tag text.
        let reported = xml_blocks(&located, "LocationConstraint")
            .first()
            .map(|block| block.trim().to_string())
            .unwrap_or_default();
        assert_eq!(
            reported, row.location,
            "case {case:?}: expected LocationConstraint {:?}, got {reported:?} in {located}",
            row.location
        );

        // ...and each AWS Backup resource the template declared is readable in that Region, under
        // the handle the stack published for it.
        match row.estate {
            Estate::ReportPlan { logical_id, name } => {
                let (code, answered) =
                    backup(&router, region, &format!("/audit/report-plans/{name}")).await;
                assert_eq!(
                    code, 200,
                    "case {case:?}: DescribeReportPlan must answer, got {code} {answered:?}"
                );
                let plan = answered.get("ReportPlan").cloned().unwrap_or(Value::Null);
                let reported_arn = plan
                    .get("ReportPlanArn")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                // The stack publishes the ARN that service minted for the plan, which is the
                // handle a client resolves it by.
                assert_eq!(
                    physical_ids.get(logical_id).map(String::as_str),
                    Some(reported_arn),
                    "case {case:?}: expected the stack to publish the plan's own ARN, got \
                     {physical_ids:?} against {reported_arn:?}"
                );
                // A report plan's ARN is minted in the Region the plan was created in, with the
                // uniquifier that service adds after the name.
                let prefix = format!("arn:aws:backup:{region}:{ACCOUNT}:report-plan:{name}-");
                assert!(
                    reported_arn.starts_with(&prefix),
                    "case {case:?}: expected an ARN under {prefix:?}, got {reported_arn:?}"
                );
                // The delivery channel names the bucket this same stack created.
                let delivery = plan
                    .pointer("/ReportDeliveryChannel/S3BucketName")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                assert_eq!(
                    delivery, row.bucket,
                    "case {case:?}: expected the plan to deliver into {:?}, got {delivery:?} in \
                     {plan:?}",
                    row.bucket
                );
            }
            Estate::RestoreTesting {
                plan_logical_id,
                plan_name,
                selection_logical_id,
                selection_name,
                vault,
            } => {
                // The vault the stack declared exists in AWS Backup's own control plane, which is
                // where the ARN the plan was created against comes from.
                let (code, described) =
                    backup(&router, region, &format!("/backup-vaults/{vault}")).await;
                assert_eq!(
                    code, 200,
                    "case {case:?}: DescribeBackupVault must answer, got {code} {described:?}"
                );
                let vault_arn = described
                    .get("BackupVaultArn")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                assert_eq!(
                    vault_arn,
                    format!("arn:aws:backup:{region}:{ACCOUNT}:backup-vault:{vault}"),
                    "case {case:?}: expected the vault's ARN in the stack's Region, got \
                     {vault_arn:?}"
                );

                let (code, answered) =
                    backup(&router, region, &format!("/restore-testing/plans/{plan_name}")).await;
                assert_eq!(
                    code, 200,
                    "case {case:?}: GetRestoreTestingPlan must answer, got {code} {answered:?}"
                );
                let plan = answered
                    .get("RestoreTestingPlan")
                    .cloned()
                    .unwrap_or(Value::Null);
                assert_eq!(
                    plan.get("RestoreTestingPlanName").and_then(Value::as_str),
                    Some(plan_name),
                    "case {case:?}: expected the declared plan name, got {plan:?}"
                );
                assert_eq!(
                    physical_ids.get(plan_logical_id).map(String::as_str),
                    Some(plan_name),
                    "case {case:?}: expected the stack to publish the plan's name, got \
                     {physical_ids:?}"
                );
                // The plan tests the recovery points of that very vault: the ARN its selection
                // carries is the one AWS Backup minted, not one the template spelled.
                let included = plan
                    .pointer("/RecoveryPointSelection/IncludeVaults/0")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                assert_eq!(
                    included, vault_arn,
                    "case {case:?}: expected the plan to include {vault_arn:?}, got {included:?} \
                     in {plan:?}"
                );
                // A restore testing plan's ARN carries the uniquifier that service adds after the
                // plan's own name.
                let plan_arn = plan
                    .get("RestoreTestingPlanArn")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let prefix =
                    format!("arn:aws:backup:{region}:{ACCOUNT}:restore-testing-plan:{plan_name}-");
                assert!(
                    plan_arn.starts_with(&prefix),
                    "case {case:?}: expected an ARN under {prefix:?}, got {plan_arn:?}"
                );

                let (code, answered) = backup(
                    &router,
                    region,
                    &format!("/restore-testing/plans/{plan_name}/selections/{selection_name}"),
                )
                .await;
                assert_eq!(
                    code, 200,
                    "case {case:?}: GetRestoreTestingSelection must answer, got {code} \
                     {answered:?}"
                );
                let selection = answered
                    .get("RestoreTestingSelection")
                    .cloned()
                    .unwrap_or(Value::Null);
                assert_eq!(
                    selection
                        .get("RestoreTestingSelectionName")
                        .and_then(Value::as_str),
                    Some(selection_name),
                    "case {case:?}: expected the declared selection name, got {selection:?}"
                );
                assert_eq!(
                    selection
                        .get("ProtectedResourceType")
                        .and_then(Value::as_str),
                    Some(PROTECTED_RESOURCE_TYPE),
                    "case {case:?}: expected the declared protected resource type, got \
                     {selection:?}"
                );
                assert_eq!(
                    selection.get("IamRoleArn").and_then(Value::as_str),
                    Some(RESTORE_ROLE_ARN),
                    "case {case:?}: expected the declared role ARN, got {selection:?}"
                );
                assert!(
                    physical_ids.contains_key(selection_logical_id),
                    "case {case:?}: expected the stack to publish the selection, got \
                     {physical_ids:?}"
                );
            }
        }
    }
}
