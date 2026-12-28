// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack deployed on a router that VERIFIES request signatures — the
//! configuration the emulator serves traffic in — and OUTSIDE the Region this emulator treats
//! as its default.
//!
//! RULE: a stack deploys the resources its template declares in the Region the stack itself is
//! in, whichever Region that is. Every call a resource provider makes to the service that OWNS
//! a declared resource is addressed at the endpoint of the Region it is SIGNED for, so the
//! owning service reads one Region from the host it was reached at and from the request's
//! credential scope and answers about the resource rather than about the request's
//! authorization header. The stack therefore reaches `CREATE_COMPLETE` and publishes its
//! Outputs, and the resources it declared are really held by their owning services in that
//! Region.
//!
//! Why it matters: the Region in a SigV4 credential scope is part of the signing key, so it
//! states which Region's endpoint a request was built for. On a router that verifies
//! signatures, a provider's in-process call carries this process's published credential — the
//! one that scope is read from — so a call signed for the stack's Region while addressed at
//! another Region's endpoint is refused on its authorization header instead of being answered
//! about the resource. The resource then fails and the stack rolls back, so a client deploying
//! anywhere but the default Region is told its request was malformed instead of having its
//! template deployed. A router that does not verify signatures cannot see this at all: nothing
//! reads the scope there, so the mismatch is invisible — which is why this suite exists beside
//! the Region table `service-com-amazonaws-cloudformation-cloudformation` carries in its own
//! crate.
//!
//! This needs five services on ONE emulator — CloudFormation, Amazon S3, IAM, AWS KMS and
//! Amazon RDS — since the estate under test is one resource of each, and it needs the assembled
//! router's own signature verification. Assembling the whole router costs stack (see
//! `boot_serve.rs`), so it is built — and the requests driven — on an explicitly sized thread,
//! and every wait is on the CONDITION the next step needs rather than on a span.

use std::sync::Arc;

use aws_emulator_router::{build_router, InMemoryEngine};
use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use super::query_wire::{block_of, element, elements, opt_element, path_encode};
use super::rds_s3_export_grant_on_an_authenticating_router::{
    dispatch, message_of, poll_until, query, rds, Signer, BOOT_STACK_SIZE, REGION,
};

/// The stack every row of this suite deploys.
const STACK: &str = "regional-signed-export-estate";

/// The names the estate's resources are created under.
const BUCKET: &str = "regional-signed-export-destination";
const ROLE: &str = "regional-signed-export-role";
const INSTANCE: &str = "regional-signed-export-instance";

/// The manual snapshot of that instance every export below reads.
const SNAPSHOT: &str = "regional-signed-export-snapshot";

/// A destination the object store holds NO bucket under, and the export aimed at it.
const MISSING_BUCKET: &str = "regional-signed-export-absent-destination";
const MISSING_BUCKET_TASK: &str = "regional-signed-export-absent-task";

/// The export aimed at the bucket the stack itself created.
const GOOD_BUCKET_TASK: &str = "regional-signed-export-good-task";

/// `DBSnapshot$Status` — the status a snapshot that has been taken reports.
const SNAPSHOT_AVAILABLE: &str = "available";

/// `ExportTask$Status` — the status an export just accepted carries, those it carries while it
/// is still on its way, and the terminal one an export that did not finish its work carries.
/// The values AWS documents for this member are `CANCELED`, `CANCELING`, `COMPLETE`, `FAILED`,
/// `IN_PROGRESS` and `STARTING` (`smithy_query(query="shape",shape="ExportTask")`, member
/// `Status`).
const EXPORT_STARTING: &str = "STARTING";
const RUNNING_EXPORT_STATUSES: [&str; 3] = ["STARTING", "IN_PROGRESS", "CANCELING"];
const EXPORT_FAILED: &str = "FAILED";

/// What Amazon RDS answers an export whose destination it holds no bucket under: the
/// `httpError` of the `InvalidS3BucketFault` `StartExportTask` models and the `awsQueryError`
/// code that fault carries (`smithy_query(query="operation",operation="StartExportTask")`).
const INVALID_BUCKET_STATUS: u16 = 400;
const INVALID_BUCKET_CODE: &str = "InvalidS3BucketFault";

/// The sentence that refusal carries: fixed text around the ONE value it varies in, the
/// destination the request named.
fn invalid_bucket_message(bucket: &str) -> String {
    format!(
        "The S3 bucket {bucket} isn't valid. Either it isn't located in the current AWS Region \
         or it doesn't exist."
    )
}

/// The master user the declared instance is created with, and its password — test credentials,
/// and the only place in this suite they appear.
const MASTER_USER: &str = "signedadmin";
const MASTER_PASSWORD: &str = "signed-Secret-99";

/// The `Capabilities` a create whose template names an IAM role under a name of its own has to
/// acknowledge ("if you have IAM resources with custom names, you must specify
/// CAPABILITY_NAMED_IAM"), beside the acknowledgement a template that creates IAM resources at
/// all asks for.
const IAM_CAPABILITY: &str = "CAPABILITY_IAM";
const NAMED_IAM_CAPABILITY: &str = "CAPABILITY_NAMED_IAM";

/// `Stack$StackStatus` — the status a create that finished its work carries.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The API version a CloudFormation client sends.
const CLOUDFORMATION_VERSION: &str = "2010-05-15";

/// The template this suite deploys: the four resources an Amazon RDS snapshot export needs,
/// each owned by a different service, so the deployment has to reach four services at the
/// Region's own endpoints before the stack can settle.
fn template() -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "GoodBucket": {
                "Type": "AWS::S3::Bucket",
                "DeletionPolicy": "Delete",
                "Properties": {"BucketName": BUCKET},
            },
            "ExportRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": ROLE,
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": {"Service": "export.rds.amazonaws.com"},
                            "Action": "sts:AssumeRole",
                        }],
                    },
                    "Policies": [{
                        "PolicyName": "export-to-s3",
                        "PolicyDocument": {
                            "Version": "2012-10-17",
                            "Statement": [{
                                "Effect": "Allow",
                                "Action": [
                                    "s3:PutObject*",
                                    "s3:GetObject*",
                                    "s3:ListBucket",
                                    "s3:DeleteObject*",
                                    "s3:GetBucketLocation",
                                ],
                                "Resource": [
                                    {"Fn::GetAtt": ["GoodBucket", "Arn"]},
                                    {"Fn::Sub": "${GoodBucket.Arn}/*"},
                                ],
                            }],
                        },
                    }],
                },
            },
            "ExportKmsKey": {
                "Type": "AWS::KMS::Key",
                "DeletionPolicy": "Delete",
                "Properties": {
                    "Description": "the export's own key",
                    "KeyPolicy": {
                        "Version": "2012-10-17",
                        "Statement": [
                            {
                                "Sid": "Default",
                                "Effect": "Allow",
                                "Principal": {
                                    "AWS": {"Fn::Sub": "arn:aws:iam::${AWS::AccountId}:root"},
                                },
                                "Action": "kms:*",
                                "Resource": "*",
                            },
                            {
                                "Sid": "Export",
                                "Effect": "Allow",
                                "Principal": {"AWS": {"Fn::GetAtt": ["ExportRole", "Arn"]}},
                                "Action": ["kms:CreateGrant", "kms:DescribeKey"],
                                "Resource": "*",
                            },
                        ],
                    },
                },
            },
            "DbInstance": {
                "Type": "AWS::RDS::DBInstance",
                "DeletionPolicy": "Delete",
                "Properties": {
                    "DBInstanceIdentifier": INSTANCE,
                    "Engine": "postgres",
                    "DBInstanceClass": "db.t3.micro",
                    "AllocatedStorage": "20",
                    "MasterUsername": MASTER_USER,
                    "MasterUserPassword": MASTER_PASSWORD,
                    "BackupRetentionPeriod": 0,
                },
            },
        },
        "Outputs": {
            "ExportRoleArn": {"Value": {"Fn::GetAtt": ["ExportRole", "Arn"]}},
            "ExportKmsKeyArn": {"Value": {"Fn::GetAtt": ["ExportKmsKey", "Arn"]}},
            "GoodBucketName": {"Value": {"Ref": "GoodBucket"}},
            "DbInstanceId": {"Value": {"Ref": "DbInstance"}},
        },
    })
    .to_string()
}

/// One awsQuery call to CloudFormation.
async fn cloudformation(
    router: &MultiServiceRouter,
    signer: &Signer,
    action: &str,
    params: &[(&str, String)],
) -> super::rds_s3_export_grant_on_an_authenticating_router::Answer {
    query(
        router,
        signer,
        "cloudformation",
        CLOUDFORMATION_VERSION,
        action,
        params,
    )
    .await
}

/// The whole scenario, against ONE assembled, authenticating router.
#[test]
fn a_stack_deployed_outside_the_default_region_settles_on_a_signing_router() {
    std::thread::Builder::new()
        .name("cfn-regional-estate-signed".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                // The MULTI-THREADED flavour the emulator serves on
                // (`core/router/src/main.rs`), with the same stack every worker the deployment
                // walk may run on: a client's read of the stack and the provisioning walk it
                // drives can then be on different threads, exactly as they are in service.
                .worker_threads(4)
                .thread_stack_size(BOOT_STACK_SIZE)
                // `enable_all`, which is what the emulator's own boot path builds: a DB
                // instance create opens the instance's engine listener through the core, and
                // binding a socket needs the runtime's I/O driver.
                .enable_all()
                .build()
                .expect("a multi-threaded runtime");
            runtime.block_on(drive());
        })
        .expect("the sized thread starts")
        .join()
        .expect("the suite runs to completion");
}

/// Stand the stack up on an authenticating router and assert what it deployed.
async fn drive() {
    let case = "an export estate deployed outside the default Region, signatures verified";
    let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
    let mut router = build_router(engine);
    // Request authentication ON, as the emulator serves traffic: every call below carries the
    // signature this process's keys produce, and so does every call CloudFormation makes to the
    // services that own this template's resources.
    router.set_request_authentication(true);
    let published = ::emulator_server::SigV4Authenticator::minted_credentials()
        .expect("turning authentication on publishes this process's keys");
    let signer = Signer {
        key_id: published.access_key_id.clone(),
        secret: published.secret_access_key.clone(),
    };

    let created = cloudformation(
        &router,
        &signer,
        "CreateStack",
        &[
            ("StackName", STACK.to_string()),
            ("TemplateBody", template()),
            ("Capabilities.member.1", IAM_CAPABILITY.to_string()),
            ("Capabilities.member.2", NAMED_IAM_CAPABILITY.to_string()),
        ],
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateStack in {REGION} must be accepted, got HTTP {} with {}",
        created.status, created.body
    );

    // A client's waiter polls for a status that is not an operation in flight.
    let settled = poll_until(case, || async {
        let described = cloudformation(
            &router,
            &signer,
            "DescribeStacks",
            &[("StackName", STACK.to_string())],
        )
        .await
        .served(&format!("case {case:?}: describe the stack"));
        let status = element(&described, "StackStatus");
        (!status.ends_with("_IN_PROGRESS")).then_some(described)
    })
    .await;

    let status = element(&settled, "StackStatus");
    if status != CREATE_COMPLETE {
        let events = cloudformation(
            &router,
            &signer,
            "DescribeStackEvents",
            &[("StackName", STACK.to_string())],
        )
        .await
        .served(&format!("case {case:?}: read the stack's events"));
        let reasons = elements(&events, "ResourceStatusReason");
        panic!(
            "case {case:?}: expected {CREATE_COMPLETE} in {REGION}, got {status:?} with reasons \
             {reasons:?}"
        );
    }

    // The values a deploying client reads what it created from.
    let outputs: Vec<(String, String)> = elements(&settled, "OutputKey")
        .into_iter()
        .zip(elements(&settled, "OutputValue"))
        .collect();
    let published = |key: &str| -> String {
        outputs
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    for key in [
        "ExportRoleArn",
        "ExportKmsKeyArn",
        "GoodBucketName",
        "DbInstanceId",
    ] {
        assert!(
            !published(key).is_empty(),
            "case {case:?}: expected the output {key} to be published, got {outputs:?}"
        );
    }

    // Each resource is really held by the service that OWNS it, at this Region's endpoint: the
    // bucket by the object store...
    let located = dispatch(
        &router,
        &signer,
        "s3",
        "GET",
        &format!("/{}?location", path_encode(BUCKET)),
        &[],
        String::new(),
    )
    .await
    .served(&format!("case {case:?}: read the bucket's location"));
    // The element carries the document's namespace on its own tag, so it is read as the BLOCK
    // it is rather than by its bare name.
    assert_eq!(
        block_of(&located, "LocationConstraint"),
        Some(REGION),
        "case {case:?}: the bucket must be held in {REGION}, got {located}"
    );
    // ...and the DB instance by Amazon RDS.
    let described = rds(
        &router,
        &signer,
        "DescribeDBInstances",
        &[("DBInstanceIdentifier", INSTANCE.to_string())],
    )
    .await
    .served(&format!("case {case:?}: describe the deployed DB instance"));
    assert_eq!(
        opt_element(&described, "DBInstanceIdentifier").as_deref(),
        Some(INSTANCE),
        "case {case:?}: Amazon RDS must hold the deployed instance in {REGION}, got {described}"
    );

    // And the work that FOLLOWS the deploy is reachable at all: a manual snapshot of the
    // deployed instance settles, and an export of it is DECIDED on the call.
    drive_the_export(
        &router,
        &signer,
        case,
        &published("ExportRoleArn"),
        &published("ExportKmsKeyArn"),
    )
    .await;
}

/// The chain a deploying client runs once the stack has settled: a manual snapshot of the
/// instance the stack created, then `StartExportTask` against a destination the object store
/// holds no bucket under and against the bucket the stack created, each with the role and the
/// key the stack published.
///
/// The refusal's code and sentence are Amazon RDS's own; what this suite adds is that this
/// chain is REACHED at all for an estate deployed outside the default Region on a router that
/// verifies signatures.
async fn drive_the_export(
    router: &MultiServiceRouter,
    signer: &Signer,
    case: &str,
    role_arn: &str,
    key_arn: &str,
) {
    rds(
        router,
        signer,
        "CreateDBSnapshot",
        &[
            ("DBSnapshotIdentifier", SNAPSHOT.to_string()),
            ("DBInstanceIdentifier", INSTANCE.to_string()),
        ],
    )
    .await
    .served(&format!("case {case:?}: snapshot the deployed instance"));
    // A snapshot is `creating` when the call answers and an export reads one that is
    // available: the wait is on that CONDITION.
    let snapshot = poll_until(case, || async {
        let described = rds(
            router,
            signer,
            "DescribeDBSnapshots",
            &[("DBSnapshotIdentifier", SNAPSHOT.to_string())],
        )
        .await
        .served(&format!("case {case:?}: describe the snapshot"));
        (element(&described, "Status") == SNAPSHOT_AVAILABLE).then_some(described)
    })
    .await;
    let snapshot_arn = element(&snapshot, "DBSnapshotArn");

    // The destination nothing holds a bucket under: refused on the call, recording no task.
    let refused = rds(
        router,
        signer,
        "StartExportTask",
        &[
            ("ExportTaskIdentifier", MISSING_BUCKET_TASK.to_string()),
            ("SourceArn", snapshot_arn.clone()),
            ("S3BucketName", MISSING_BUCKET.to_string()),
            ("IamRoleArn", role_arn.to_string()),
            ("KmsKeyId", key_arn.to_string()),
        ],
    )
    .await;
    assert_eq!(
        refused.status, INVALID_BUCKET_STATUS,
        "case {case:?}: an export to a bucket nothing holds must be refused, got HTTP {} with {}",
        refused.status, refused.body
    );
    let code = element(&refused.body, "Code");
    assert_eq!(
        code, INVALID_BUCKET_CODE,
        "case {case:?}: expected {INVALID_BUCKET_CODE}, got {code:?} in {}",
        refused.body
    );
    let expected = invalid_bucket_message(MISSING_BUCKET);
    let message = message_of(&refused.body);
    assert_eq!(
        message, expected,
        "case {case:?}: expected the message {expected:?}, got {message:?}"
    );
    let described = rds(
        router,
        signer,
        "DescribeExportTasks",
        &[("ExportTaskIdentifier", MISSING_BUCKET_TASK.to_string())],
    )
    .await
    .served(&format!("case {case:?}: describe the refused export"));
    assert_eq!(
        opt_element(&described, "ExportTaskIdentifier"),
        None,
        "case {case:?}: a refused export records no task, got {described}"
    );

    // ...and the same export against the bucket the stack created is accepted, and the task it
    // records does not end FAILED.
    let accepted = rds(
        router,
        signer,
        "StartExportTask",
        &[
            ("ExportTaskIdentifier", GOOD_BUCKET_TASK.to_string()),
            ("SourceArn", snapshot_arn),
            ("S3BucketName", BUCKET.to_string()),
            ("IamRoleArn", role_arn.to_string()),
            ("KmsKeyId", key_arn.to_string()),
        ],
    )
    .await
    .served(&format!(
        "case {case:?}: start the export into the stack's own bucket"
    ));
    let status = element(&accepted, "Status");
    assert_eq!(
        status, EXPORT_STARTING,
        "case {case:?}: an export just accepted is {EXPORT_STARTING}, got {accepted}"
    );
    let settled = poll_until(case, || async {
        let described = rds(
            router,
            signer,
            "DescribeExportTasks",
            &[("ExportTaskIdentifier", GOOD_BUCKET_TASK.to_string())],
        )
        .await
        .served(&format!("case {case:?}: describe the accepted export"));
        let status = element(&described, "Status");
        (!RUNNING_EXPORT_STATUSES.contains(&status.as_str())).then_some(described)
    })
    .await;
    let status = element(&settled, "Status");
    assert_ne!(
        status, EXPORT_FAILED,
        "case {case:?}: the export into the stack's own bucket must not fail, got {settled}"
    );
}
