// SPDX-License-Identifier: CC0-1.0

//! The snapshot-export ESTATE deployed with the physical names CLOUDFORMATION itself chooses,
//! and the export that estate exists to run.
//!
//! RULE: **a stack that declares the resources a snapshot export needs — a destination bucket,
//! an IAM role the export principal may assume, a KMS key and a DB instance — reaches a TERMINAL
//! status and publishes its outputs whether the template NAMES those resources or leaves every
//! physical name to CloudFormation, and whichever document form the template is submitted in;
//! each resource the stack reports created is one the service that OWNS it holds and reports
//! READY, so the work that follows the deploy is reachable: a manual snapshot of the DB instance
//! the stack named leaves `creating` for `available`, and `StartExportTask` against it is DECIDED
//! on the call — a destination the object store holds no bucket under is refused with the
//! modelled `InvalidS3BucketFault` (HTTP 400) and records no task, while the same export to the
//! bucket the stack created is accepted.**
//!
//! What this suite adds beside [`crate::cloudformation_rds_s3_export_estate_chain`], which
//! deploys the same estate with every physical name stated through the template's parameters, is
//! the axis that suite cannot see and which a deploying client most often takes: a template that
//! names NOTHING, so the bucket, the role and the DB instance each carry the name CloudFormation
//! generated for it and the deploying client learns them only from the stack's `Outputs`. That is
//! what puts a generated DB instance identifier Amazon RDS has to accept, a generated bucket name
//! Amazon S3 has to hold and a generated role name the export has to assume inside the question
//! of whether the stack settles at all. The rows span that axis together with the DOCUMENT FORM
//! the template is submitted in — JSON, and YAML with the short-form tags (`!Ref`, `!GetAtt`,
//! `!Sub`) that give a YAML template its meaning — because a deploy helper submits either, and
//! with WHICH well-formed destination the refused export names, in two forms of different length.
//!
//! Only a cross-service suite can pin this: the chain is served by five services over ONE engine,
//! exactly as `core/router/src/lib.rs` mounts them — CloudFormation deploys the estate, Amazon S3
//! owns the destination bucket, IAM the export role, AWS KMS the key the exported data is
//! encrypted under, and Amazon RDS the DB instance, its snapshot and the export task.
//!
//! Every wait here is on the CONDITION the next step needs, looked at again until it holds or a
//! deadline far beyond this emulator's own spans passes, so a loaded host cannot decide any
//! outcome.

// The assembled emulator, the Amazon RDS wire, the "it was served" reader and the condition poll
// this crate already writes once for its RDS export suites, reused rather than copied.
use crate::cfn_custom_resource_rds_export_settles::{emulator, params, rds, read_rds_until, served};
// The CloudFormation wire, the settle poll, the reasons a deployment recorded for a resource that
// did not come up, and the Region and account every call here is made in.
use crate::cloudformation_completed_stack_output_values::{
    cloudformation, reported_failures, settled_status, ACCOUNT, CREATE_COMPLETE, REGION,
};
// The estate's own declaration, in the two document forms this suite spans.
use crate::cloudformation_rds_export_estate_generated_names::{json_template, yaml_template};
use crate::query_wire::{element, opt_element, outputs_of, unescape};

/// `ExportTask$Status` — the statuses an accepted export can be reported at while it is still on
/// its way, which is what the start call itself may answer.
const RUNNING_EXPORT_STATUSES: [&str; 2] = ["STARTING", "IN_PROGRESS"];

/// Which document form a row submits its template in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    Json,
    /// YAML with the short-form tags a CloudFormation template uses.
    Yaml,
}

struct Row {
    case: &'static str,
    stack: &'static str,
    form: Form,
    /// The export task identifier the refused export is started under, so each row refuses a task
    /// of its own.
    refused_task: &'static str,
    /// A well-formed bucket name the object store holds nothing under — the destination whose
    /// export must be refused. The two rows name it differently, in form and in length, so the
    /// refusal is about the destination not being there rather than about one name.
    absent_bucket: &'static str,
    /// The export task identifier the control export — the one to the bucket the stack itself
    /// created — is started under.
    control_task: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "an estate named by CloudFormation, declared in JSON",
        stack: "rds-named-estate-json",
        form: Form::Json,
        refused_task: "rds-named-estate-json-absent",
        absent_bucket: "rds-named-estate-no-such-bucket",
        control_task: "rds-named-estate-json-held",
    },
    Row {
        case: "an estate named by CloudFormation, declared in YAML",
        stack: "rds-named-estate-yaml",
        form: Form::Yaml,
        refused_task: "rds-named-estate-yaml-absent",
        absent_bucket: "exports.elsewhere-99",
        control_task: "rds-named-estate-yaml-held",
    },
];

/// The sentence Amazon RDS refuses an export whose destination it cannot find with, built from the
/// name the REQUEST carried: the two sentences are fixed and the bucket name is the only part that
/// varies.
fn invalid_bucket_sentence(bucket: &str) -> String {
    format!(
        "The S3 bucket {bucket} isn't valid. Either it isn't located in the current AWS Region \
         or it doesn't exist."
    )
}

/// Two worker threads: a declared DB instance brings its own data plane up in this process, so the
/// suite must not be the only thing the runtime can poll.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_estate_cloudformation_named_settles_and_its_export_is_decided_on_the_call() {
    for row in ROWS {
        let case = row.case;
        let router = emulator();
        let template = match row.form {
            Form::Json => json_template(),
            Form::Yaml => yaml_template(),
        };

        // ---- the estate: the stack settles at CREATE_COMPLETE ----
        let created = cloudformation(
            &router,
            "CreateStack",
            &[
                ("StackName", row.stack),
                ("TemplateBody", &template),
                // "CAPABILITY_IAM … if you have IAM resources", which the export role is; a
                // deploying client sends the named-IAM acknowledgement beside it.
                ("Capabilities.member.1", "CAPABILITY_IAM"),
                ("Capabilities.member.2", "CAPABILITY_NAMED_IAM"),
            ],
        )
        .await;
        let accepted = created.text();
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateStack must be accepted, got HTTP {} with {accepted}",
            created.status
        );
        assert!(
            opt_element(&accepted, "StackId").is_some_and(|id| id.starts_with(&format!(
                "arn:aws:cloudformation:{REGION}:{ACCOUNT}:stack/{}/",
                row.stack
            ))),
            "case {case:?}: CreateStack answers the stack's own id, got {accepted}"
        );
        let (settled, described) = settled_status(&router, row.stack).await;
        if settled != CREATE_COMPLETE {
            let failures = reported_failures(&router, row.stack).await;
            panic!(
                "case {case:?}: expected the stack to settle at {CREATE_COMPLETE}, got \
                 {settled:?}; the failures it recorded: {failures:?}; last answer {described}"
            );
        }

        // ---- carrying the identities the OWNING services minted for the names it chose ----
        let outputs = outputs_of(&described);
        let role_arn = outputs.get("ExportRoleArn").cloned().unwrap_or_default();
        let key_arn = outputs.get("ExportKmsKeyArn").cloned().unwrap_or_default();
        let bucket = outputs.get("GoodBucketName").cloned().unwrap_or_default();
        let instance = outputs.get("DbInstanceId").cloned().unwrap_or_default();
        assert!(
            role_arn.starts_with(&format!("arn:aws:iam::{ACCOUNT}:role/")),
            "case {case:?}: expected the role ARN IAM minted for the name the stack generated, \
             got {outputs:?} in {described}"
        );
        assert!(
            key_arn.starts_with(&format!("arn:aws:kms:{REGION}:{ACCOUNT}:key/")),
            "case {case:?}: expected the key ARN AWS KMS minted, got {outputs:?} in {described}"
        );
        assert!(
            !bucket.is_empty() && !instance.is_empty(),
            "case {case:?}: expected the stack to publish the bucket and DB instance names it \
             generated, got {outputs:?} in {described}"
        );

        // ---- the DB instance the stack reports created is READY in the service that owns it ----
        let reported = served(
            case,
            rds(
                &router,
                "DescribeDBInstances",
                &params!["DBInstanceIdentifier" => instance],
            )
            .await,
        );
        assert_eq!(
            element(&reported, "DBInstanceStatus"),
            "available",
            "case {case:?}: expected Amazon RDS to report the instance the stack named \
             {instance:?} available once the stack reports it created, got {reported}"
        );

        // ---- a manual snapshot of it leaves `creating` for `available` ----
        let snapshot = format!("{}-snapshot", row.stack);
        served(
            case,
            rds(
                &router,
                "CreateDBSnapshot",
                &params![
                    "DBInstanceIdentifier" => instance,
                    "DBSnapshotIdentifier" => snapshot,
                ],
            )
            .await,
        );
        let settled_snapshot = read_rds_until(
            &router,
            case,
            "DescribeDBSnapshots",
            &params!["DBSnapshotIdentifier" => snapshot],
            "Status",
            &["available"],
        )
        .await;
        let snapshot_arn = element(&settled_snapshot, "DBSnapshotArn");
        assert_eq!(
            snapshot_arn,
            format!("arn:aws:rds:{REGION}:{ACCOUNT}:snapshot:{snapshot}"),
            "case {case:?}: expected the snapshot's own ARN, got {settled_snapshot}"
        );

        // ---- the export to a destination the object store holds nothing under is REFUSED ----
        let refused = rds(
            &router,
            "StartExportTask",
            &params![
                "ExportTaskIdentifier" => row.refused_task,
                "SourceArn" => snapshot_arn,
                "S3BucketName" => row.absent_bucket,
                "IamRoleArn" => role_arn,
                "KmsKeyId" => key_arn,
            ],
        )
        .await;
        let body = refused.text();
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected the export to a destination nobody holds to be refused with \
             HTTP 400, got {} with {body}",
            refused.status
        );
        assert_eq!(
            opt_element(&body, "Code").unwrap_or_default(),
            "InvalidS3BucketFault",
            "case {case:?}: expected the fault that reports a destination this export cannot be \
             run to, got {body}"
        );
        assert_eq!(
            unescape(&opt_element(&body, "Message").unwrap_or_default()),
            invalid_bucket_sentence(row.absent_bucket),
            "case {case:?}: expected the sentence that fault carries for the bucket the request \
             named, got {body}"
        );
        // ...and it recorded NOTHING: a client reading the identifier it tried finds no task.
        let read = served(
            case,
            rds(
                &router,
                "DescribeExportTasks",
                &params!["ExportTaskIdentifier" => row.refused_task],
            )
            .await,
        );
        assert!(
            opt_element(&read, "ExportTaskIdentifier").is_none(),
            "case {case:?}: a refused export must record no task, got {read}"
        );

        // ---- while the same export to the bucket the stack created is ACCEPTED ----
        let control = served(
            case,
            rds(
                &router,
                "StartExportTask",
                &params![
                    "ExportTaskIdentifier" => row.control_task,
                    "SourceArn" => snapshot_arn,
                    "S3BucketName" => bucket,
                    "IamRoleArn" => role_arn,
                    "KmsKeyId" => key_arn,
                ],
            )
            .await,
        );
        let status = element(&control, "Status");
        assert!(
            RUNNING_EXPORT_STATUSES.contains(&status.as_str()),
            "case {case:?}: expected the export to the bucket the stack created to be accepted \
             and reported running, got {status:?} in {control}"
        );
        assert_eq!(
            element(&control, "S3Bucket"),
            bucket,
            "case {case:?}: the accepted task reports the destination the request named, got \
             {control}"
        );
    }
}
