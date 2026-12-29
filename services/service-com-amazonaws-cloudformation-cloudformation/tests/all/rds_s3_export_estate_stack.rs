// SPDX-License-Identifier: CC0-1.0

//! The Amazon RDS SNAPSHOT-EXPORT ESTATE a stack deploys, end to end over the awsQuery wire:
//! the destination bucket, the key the export is encrypted under, the IAM role the export runs
//! as and the DB instance whose snapshot is exported.
//!
//! RULE under test: **a stack that declares an `AWS::RDS::DBInstance` beside the bucket, key and
//! role a snapshot export needs reaches a TERMINAL status with every declared resource created in
//! the service that OWNS it, whatever OPTIONAL properties the declaration carries; the endpoint
//! the stack publishes for that instance is the one Amazon RDS reports for it — an address of
//! this emulator's own with the port its engine listener is bound to, never a name nothing here
//! answers on; and the work that follows the deploy is then reachable: a manual snapshot of that
//! instance settles at `available`, and `StartExportTask` is DECIDED on the call — refused with
//! the modelled `InvalidS3BucketFault` for a destination the object store holds no bucket under,
//! recording no task, and accepted for the bucket the stack created, settling at a terminal
//! status that is not `FAILED`.**
//!
//! Why it matters: every client that deploys a database by template polls for a terminal stack
//! status and then drives the estate it deployed. A resource left waiting for a readiness nobody
//! reports, an endpoint published as a host this emulator does not serve, or an export that never
//! leaves its running statuses each leave such a client polling until its own budget runs out,
//! with none of the decisions it exists to make ever reached.
//!
//! The rows differ along what the rule generalises over: WHICH optional properties the
//! declaration carries — storage encryption under the stack's own key, a destination encrypted
//! under it, an instance placed in a DB subnet group of the stack's own VPC, an export role
//! carrying a managed policy beside its inline one, an alias for the key, and all of them at once
//! — since each adds a dependency the deployment has to resolve before the instance comes up.
//!
//! Every wait here is on the CONDITION the next step needs, looked at again until it holds or a
//! deadline far beyond this emulator's own spans passes, so a loaded host cannot decide any
//! outcome.
//!
//! Three further tests span the same rule along three axes the rows cannot: the REGION the estate
//! is deployed in ([`a_deployed_export_estate_is_decided_the_same_way_in_whatever_region_it_was_deployed_in`]),
//! whether the front door VERIFIES the signature of every request
//! ([`a_deployed_export_estate_is_decided_the_same_way_on_a_verifying_front_door`]) — which is how
//! the emulator is run, and the one configuration in which Amazon S3 judges the credential scope
//! of the deployment's own in-process calls at all — and how many reads of its own a client that
//! drives the chain by POLLING spends on it
//! ([`the_estate_is_decided_within_the_poll_budget_of_a_client_that_drives_it`]).

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call_in, settled_stack as settled_stack_in, REGION};
use crate::stack_lifecycle::{
    create_stack, form_encode, member, rds, rds_in, router, settled_stack, xml_blocks, xml_text,
    xml_texts, xml_unescape,
};
use service_com_amazonaws_cloudformation_cloudformation::state::{
    resource_status, status, IN_PROGRESS_SUFFIX,
};

/// The `Capabilities` a create whose template names an IAM role under a name of its own has to
/// acknowledge ("if you have IAM resources with custom names, you must specify
/// CAPABILITY_NAMED_IAM").
const NAMED_IAM: &str = "CAPABILITY_NAMED_IAM";

/// The master user every declared instance is created with, and its password — test credentials,
/// and the only place in this suite they appear.
const MASTER_USER: &str = "estateadmin";
const MASTER_PASSWORD: &str = "estate-Secret-99";

/// `DBSnapshot$Status` — the status a snapshot that has been taken reports, and the one it
/// carries while it is still being taken.
const SNAPSHOT_AVAILABLE: &str = "available";
const SNAPSHOT_CREATING: &str = "creating";

/// `ExportTask$Status` — the statuses an accepted export carries while it is still on its way,
/// and the terminal one an export that did not finish its work carries. The values AWS documents
/// for this member are `CANCELED`, `CANCELING`, `COMPLETE`, `FAILED`, `IN_PROGRESS` and
/// `STARTING` (`smithy_query(query="shape",shape="ExportTask")`, member `Status`).
const RUNNING_EXPORT_STATUSES: [&str; 3] = ["STARTING", "IN_PROGRESS", "CANCELING"];
const EXPORT_FAILED: &str = "FAILED";

/// What Amazon RDS answers for an export whose destination it cannot find: the `httpError` of
/// the `InvalidS3BucketFault` `StartExportTask` models, and the `awsQueryError` code that fault
/// carries (`smithy_query(query="operation",operation="StartExportTask")`).
const INVALID_BUCKET_STATUS: u16 = 400;
const INVALID_BUCKET_CODE: &str = "InvalidS3BucketFault";

/// How long a wait on a condition is given, and how often it looks again. The deadline is far
/// beyond every span this emulator gives these transitions, so a loaded host cannot decide an
/// outcome; what a caller asserts is the condition, never the time it took.
const CONDITION_DEADLINE: Duration = Duration::from_secs(60);
const CONDITION_POLL: Duration = Duration::from_millis(50);

/// One row: the optional properties the estate's declaration carries.
struct Row {
    case: &'static str,
    /// Whether the instance declares `StorageEncrypted` under the stack's own key.
    encrypted_instance: bool,
    /// Whether the destination bucket declares KMS encryption under that same key.
    encrypted_bucket: bool,
    /// Whether the instance sits in a DB subnet group of the stack's own VPC.
    subnet_group: bool,
    /// Whether the export role carries a managed policy ARN beside its inline policy.
    managed_policy: bool,
    /// Whether the stack declares an alias for its key.
    alias: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "an estate whose instance is encrypted under the stack's own key",
        encrypted_instance: true,
        encrypted_bucket: false,
        subnet_group: false,
        managed_policy: false,
        alias: false,
    },
    Row {
        case: "an estate whose destination is encrypted under that key",
        encrypted_instance: false,
        encrypted_bucket: true,
        subnet_group: false,
        managed_policy: false,
        alias: false,
    },
    Row {
        case: "an estate whose instance sits in the stack's own subnet group",
        encrypted_instance: false,
        encrypted_bucket: false,
        subnet_group: true,
        managed_policy: false,
        alias: false,
    },
    Row {
        case: "an estate whose export role carries a managed policy",
        encrypted_instance: false,
        encrypted_bucket: false,
        subnet_group: false,
        managed_policy: true,
        alias: false,
    },
    Row {
        case: "an estate whose key carries an alias",
        encrypted_instance: false,
        encrypted_bucket: false,
        subnet_group: false,
        managed_policy: false,
        alias: true,
    },
    Row {
        case: "an estate carrying all of them at once",
        encrypted_instance: true,
        encrypted_bucket: true,
        subnet_group: true,
        managed_policy: true,
        alias: true,
    },
];

/// The names one row's resources are declared under, each derived from the row's own stack so
/// every row is an estate of its own.
struct Names {
    stack: String,
    bucket: String,
    role: String,
    instance: String,
    snapshot: String,
}

impl Names {
    fn of(index: usize) -> Self {
        let stack = format!("rds-export-estate-{index}");
        Self {
            bucket: format!("{stack}-destination"),
            role: format!("{stack}-role"),
            instance: format!("{stack}-instance"),
            snapshot: format!("{stack}-snapshot"),
            stack,
        }
    }
}

/// The export role's declaration: the principal that performs a snapshot export, and the actions
/// "to allow the transfer of files from Amazon RDS or Amazon Aurora to an S3 bucket"
/// (`StartExportTask$IamRoleArn`) on the bucket this stack creates and the objects in it, plus
/// the two operations the caller of an export "must be authorized to run" on the key
/// (`StartExportTask$KmsKeyId`).
fn export_role(name: &str, managed_policy: bool) -> Value {
    let mut properties = json!({
        "RoleName": name,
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
                "Statement": [
                    {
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
                    },
                    {
                        "Effect": "Allow",
                        "Action": ["kms:CreateGrant", "kms:DescribeKey"],
                        "Resource": {"Fn::GetAtt": ["ExportKey", "Arn"]},
                    },
                ],
            },
        }],
    });
    if managed_policy {
        properties["ManagedPolicyArns"] = json!(["arn:aws:iam::aws:policy/AmazonS3ReadOnlyAccess"]);
    }
    json!({"Type": "AWS::IAM::Role", "Properties": properties})
}

/// One row's whole template: the four resources an export needs, the network the row places the
/// instance in where it declares one, and the outputs a deploying client reads the identities and
/// the endpoint of what it created from.
fn template(row: &Row, names: &Names) -> String {
    let mut resources = serde_json::Map::new();

    let mut bucket = json!({"BucketName": names.bucket});
    if row.encrypted_bucket {
        bucket["BucketEncryption"] = json!({
            "ServerSideEncryptionConfiguration": [{
                "ServerSideEncryptionByDefault": {
                    "SSEAlgorithm": "aws:kms",
                    "KMSMasterKeyID": {"Fn::GetAtt": ["ExportKey", "Arn"]},
                },
            }],
        });
    }
    resources.insert(
        "GoodBucket".to_string(),
        json!({
            "Type": "AWS::S3::Bucket",
            "DeletionPolicy": "Delete",
            "Properties": bucket,
        }),
    );

    resources.insert(
        "ExportKey".to_string(),
        json!({
            "Type": "AWS::KMS::Key",
            "DeletionPolicy": "Delete",
            "Properties": {
                "Description": "the export's own key",
                "KeyPolicy": {
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Sid": "Default",
                        "Effect": "Allow",
                        "Principal": {"AWS": {"Fn::Sub": "arn:aws:iam::${AWS::AccountId}:root"}},
                        "Action": "kms:*",
                        "Resource": "*",
                    }],
                },
            },
        }),
    );
    if row.alias {
        resources.insert(
            "ExportKeyAlias".to_string(),
            json!({
                "Type": "AWS::KMS::Alias",
                "Properties": {
                    "AliasName": format!("alias/{}", names.stack),
                    "TargetKeyId": {"Ref": "ExportKey"},
                },
            }),
        );
    }

    resources.insert(
        "ExportRole".to_string(),
        export_role(&names.role, row.managed_policy),
    );

    let mut instance = json!({
        "DBInstanceIdentifier": names.instance,
        "Engine": "postgres",
        "DBInstanceClass": "db.t3.micro",
        "AllocatedStorage": "20",
        "MasterUsername": MASTER_USER,
        "MasterUserPassword": MASTER_PASSWORD,
        "BackupRetentionPeriod": 0,
        "PubliclyAccessible": false,
    });
    if row.encrypted_instance {
        instance["StorageEncrypted"] = json!(true);
        instance["KmsKeyId"] = json!({"Fn::GetAtt": ["ExportKey", "Arn"]});
    }
    if row.subnet_group {
        resources.insert(
            "Vpc".to_string(),
            json!({"Type": "AWS::EC2::VPC", "Properties": {"CidrBlock": "10.9.0.0/16"}}),
        );
        for (logical, cidr, zone) in [("SubA", "10.9.1.0/24", 0), ("SubB", "10.9.2.0/24", 1)] {
            resources.insert(
                logical.to_string(),
                json!({
                    "Type": "AWS::EC2::Subnet",
                    "Properties": {
                        "VpcId": {"Ref": "Vpc"},
                        "CidrBlock": cidr,
                        "AvailabilityZone": {"Fn::Select": [zone, {"Fn::GetAZs": ""}]},
                    },
                }),
            );
        }
        resources.insert(
            "SubnetGroup".to_string(),
            json!({
                "Type": "AWS::RDS::DBSubnetGroup",
                "Properties": {
                    "DBSubnetGroupDescription": "the stack's own subnets",
                    "SubnetIds": [{"Ref": "SubA"}, {"Ref": "SubB"}],
                },
            }),
        );
        instance["DBSubnetGroupName"] = json!({"Ref": "SubnetGroup"});
    }
    resources.insert(
        "DbInstance".to_string(),
        json!({
            "Type": "AWS::RDS::DBInstance",
            "DeletionPolicy": "Delete",
            "Properties": instance,
        }),
    );

    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": Value::Object(resources),
        "Outputs": {
            "ExportRoleArn": {"Value": {"Fn::GetAtt": ["ExportRole", "Arn"]}},
            "ExportKmsKeyArn": {"Value": {"Fn::GetAtt": ["ExportKey", "Arn"]}},
            "GoodBucketName": {"Value": {"Ref": "GoodBucket"}},
            "DbInstanceId": {"Value": {"Ref": "DbInstance"}},
            "DbEndpointAddress": {"Value": {"Fn::GetAtt": ["DbInstance", "Endpoint.Address"]}},
            "DbEndpointPort": {"Value": {"Fn::GetAtt": ["DbInstance", "Endpoint.Port"]}},
        },
    })
    .to_string()
}

/// The stack's outputs, keyed by `OutputKey`: the answer carries one `OutputValue` per key, so
/// the two parallel lists zip.
fn outputs_of(case: &str, described: &str) -> std::collections::BTreeMap<String, String> {
    let keys = xml_texts(described, "OutputKey");
    let values = xml_texts(described, "OutputValue");
    assert_eq!(
        keys.len(),
        values.len(),
        "case {case:?}: expected one OutputValue per OutputKey {keys:?}, got {values:?} in \
         {described}"
    );
    keys.into_iter().zip(values).collect()
}

/// The `(LogicalResourceId, ResourceStatus)` pairs the stack reports, for a failure message that
/// names the resource that did not come up.
async fn resource_statuses(
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
) -> Vec<(String, String)> {
    let (_, body) = call_in(
        router,
        region,
        "DescribeStackResources",
        &[member("StackName", stack)],
    )
    .await;
    xml_blocks(&body, "member")
        .iter()
        .map(|entry| {
            (
                xml_text(entry, "LogicalResourceId").unwrap_or_default(),
                xml_text(entry, "ResourceStatus").unwrap_or_default(),
            )
        })
        .collect()
}

/// Read the Amazon RDS `action` again until the `tag` of its answer leaves `running`, and answer
/// the body that reported it. The wait is on that CONDITION, under [`CONDITION_DEADLINE`].
async fn read_until_settled(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    action: &str,
    params: &[(&str, &str)],
    tag: &str,
    running: &[&str],
) -> String {
    let deadline = Instant::now() + CONDITION_DEADLINE;
    let mut seen: Vec<String> = Vec::new();
    loop {
        let (code, body) = rds_in(router, region, action, params).await;
        assert_eq!(
            code, 200,
            "case {case:?}: {action} must answer 200, got {code} {body}"
        );
        let reported = xml_text(&body, tag).unwrap_or_default();
        if !running.contains(&reported.as_str()) {
            return body;
        }
        if seen.last().map(String::as_str) != Some(reported.as_str()) {
            seen.push(reported);
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {action} to report a settled {tag}, saw {seen:?}"
        );
        tokio::time::sleep(CONDITION_POLL).await;
    }
}

/// A bucket name Amazon S3 refuses outright ("bucket names can consist only of lowercase
/// letters, numbers, dots and hyphens"), which is how the failure half below makes one resource
/// of the estate fail while the DB instance beside it is still being created.
const REFUSED_BUCKET_NAME: &str = "Invalid_Estate_Bucket_Name";

/// The sentence Amazon RDS refuses an export whose destination it cannot find with, built from
/// the name the REQUEST carried: the two sentences are fixed and the bucket name is the only part
/// that varies.
fn invalid_bucket_sentence(bucket: &str) -> String {
    format!(
        "The S3 bucket {bucket} isn't valid. Either it isn't located in the current AWS Region or \
         it doesn't exist."
    )
}

#[tokio::test]
async fn a_deployed_export_estate_settles_and_its_snapshot_export_is_decided_on_the_call() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let names = Names::of(index);
        let router = router();

        // ---- the estate: the stack settles, and every declared resource was created ----
        let (code, created) = create_stack(
            &router,
            &names.stack,
            &template(row, &names),
            &[member("Capabilities.member.1", NAMED_IAM)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );
        let described = settled_stack(&router, case, &names.stack).await;
        let reached = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            reached,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the deploy to complete, got {reached:?} with the resources \
             {:?}",
            resource_statuses(&router, REGION, &names.stack).await
        );
        for (logical, reported) in resource_statuses(&router, REGION, &names.stack).await {
            assert_eq!(
                reported,
                resource_status::CREATE_COMPLETE,
                "case {case:?}: expected {logical} to be created, got {reported:?}"
            );
        }

        // ---- the endpoint the stack publishes is the one Amazon RDS serves ----
        let outputs = outputs_of(case, &described);
        let (code, instance) = rds(
            &router,
            "DescribeDBInstances",
            &[("DBInstanceIdentifier", &names.instance)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected Amazon RDS to hold the deployed instance, got {code} \
             {instance}"
        );
        assert_eq!(
            xml_text(&instance, "DBInstanceStatus").as_deref(),
            Some("available"),
            "case {case:?}: expected the deployed instance to be available once the stack reports \
             it created, got {instance}"
        );
        let served_host = xml_text(&instance, "Address").unwrap_or_default();
        let served_port = xml_text(&instance, "Port").unwrap_or_default();
        assert_eq!(
            outputs.get("DbEndpointAddress").map(String::as_str),
            Some(served_host.as_str()),
            "case {case:?}: expected the stack to publish the address Amazon RDS reports \
             ({served_host:?}), got {outputs:?}"
        );
        assert_eq!(
            outputs.get("DbEndpointPort").map(String::as_str),
            Some(served_port.as_str()),
            "case {case:?}: expected the stack to publish the port Amazon RDS reports \
             ({served_port:?}), got {outputs:?}"
        );
        // That address is one of this emulator's own, which is what makes the endpoint one a
        // client can open a session on — never a public name nothing here answers on.
        let address: std::net::IpAddr = served_host.parse().unwrap_or_else(|_| {
            panic!("case {case:?}: expected an address of this emulator's own, got {served_host:?}")
        });
        assert!(
            address.is_loopback(),
            "case {case:?}: expected a loopback address of this emulator's own, got {address:?}"
        );
        assert!(
            served_port.parse::<u16>().is_ok_and(|port| port > 0),
            "case {case:?}: expected the port the engine listener is bound to, got {served_port:?}"
        );

        // ---- the manual snapshot the export reads settles ----
        let (code, taken) = rds(
            &router,
            "CreateDBSnapshot",
            &[
                ("DBInstanceIdentifier", &names.instance),
                ("DBSnapshotIdentifier", &names.snapshot),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateDBSnapshot must answer 200, got {code} {taken}"
        );
        let snapshot = read_until_settled(
            &router,
            REGION,
            case,
            "DescribeDBSnapshots",
            &[("DBSnapshotIdentifier", &names.snapshot)],
            "Status",
            &[SNAPSHOT_CREATING],
        )
        .await;
        assert_eq!(
            xml_text(&snapshot, "Status").as_deref(),
            Some(SNAPSHOT_AVAILABLE),
            "case {case:?}: expected the manual snapshot to settle available, got {snapshot}"
        );
        let snapshot_arn = xml_text(&snapshot, "DBSnapshotArn").unwrap_or_default();
        let role_arn = outputs.get("ExportRoleArn").cloned().unwrap_or_default();
        let key_arn = outputs.get("ExportKmsKeyArn").cloned().unwrap_or_default();

        // ---- an export to a destination the object store holds nothing under is refused ----
        let absent = format!("{}-absent", names.bucket);
        let task = format!("{}-absent-task", names.stack);
        let (code, refused) = rds(
            &router,
            "StartExportTask",
            &[
                ("ExportTaskIdentifier", &task),
                ("SourceArn", &snapshot_arn),
                ("S3BucketName", &absent),
                ("IamRoleArn", &role_arn),
                ("KmsKeyId", &key_arn),
            ],
        )
        .await;
        assert_eq!(
            code, INVALID_BUCKET_STATUS,
            "case {case:?}: expected the export to a destination nobody holds to be refused, got \
             {code} {refused}"
        );
        assert_eq!(
            xml_text(&refused, "Code").as_deref(),
            Some(INVALID_BUCKET_CODE),
            "case {case:?}: expected the fault that reports an impossible destination, got \
             {refused}"
        );
        assert_eq!(
            xml_text(&refused, "Message")
                .map(|message| xml_unescape(&message))
                .as_deref(),
            Some(invalid_bucket_sentence(&absent).as_str()),
            "case {case:?}: expected the sentence that fault carries for the bucket the request \
             named, got {refused}"
        );
        let (code, read) = rds(
            &router,
            "DescribeExportTasks",
            &[("ExportTaskIdentifier", &task)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeExportTasks must answer 200, got {code} {read}"
        );
        assert!(
            xml_text(&read, "ExportTaskIdentifier").is_none(),
            "case {case:?}: a refused export must record no task, got {read}"
        );

        // ---- and the same export to the bucket the stack created is accepted and settles ----
        let control = format!("{}-task", names.stack);
        let (code, accepted) = rds(
            &router,
            "StartExportTask",
            &[
                ("ExportTaskIdentifier", &control),
                ("SourceArn", &snapshot_arn),
                ("S3BucketName", &names.bucket),
                ("IamRoleArn", &role_arn),
                ("KmsKeyId", &key_arn),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected the export to the stack's own destination to be accepted, \
             got {code} {accepted}"
        );
        let settled = read_until_settled(
            &router,
            REGION,
            case,
            "DescribeExportTasks",
            &[("ExportTaskIdentifier", &control)],
            "Status",
            &RUNNING_EXPORT_STATUSES,
        )
        .await;
        let reported = xml_text(&settled, "Status").unwrap_or_default();
        assert_ne!(
            reported, EXPORT_FAILED,
            "case {case:?}: an export to the bucket the stack created, under the role and key it \
             created, must not fail; it reported {settled}"
        );
    }
}

/// The FAILURE half of the same rule: a deployment is carried to a terminal status whatever the
/// owning services answer, so a client polling for one is never left polling.
///
/// The estate is declared with a destination name Amazon S3 refuses, which fails that resource
/// while the DB instance beside it — declared at the same level, so both creates are started
/// together — is still being created. The rollback that earns has to remove the instance Amazon
/// RDS had already begun, which is the case a deployment can be left waiting on: the stack must
/// still reach a terminal status, and Amazon RDS must hold nothing of the estate afterwards.
#[tokio::test]
async fn an_estate_whose_destination_is_refused_rolls_back_to_a_terminal_status() {
    let case = "an estate whose destination the object store refuses";
    let names = Names::of(ROWS.len());
    let router = router();
    let row = &Row {
        case,
        encrypted_instance: false,
        encrypted_bucket: false,
        subnet_group: false,
        managed_policy: false,
        alias: false,
    };
    let declared = template(row, &names).replace(&names.bucket, REFUSED_BUCKET_NAME);
    let (code, created) = create_stack(
        &router,
        &names.stack,
        &declared,
        &[member("Capabilities.member.1", NAMED_IAM)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200 — the declaration is one a template may state \
         — got {code} {created}"
    );
    let described = settled_stack(&router, case, &names.stack).await;
    let reached = xml_text(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        reached,
        status::ROLLBACK_COMPLETE,
        "case {case:?}: expected the refused destination to roll the estate back, got {reached:?} \
         with the resources {:?}",
        resource_statuses(&router, REGION, &names.stack).await
    );
    let (code, read) = rds(
        &router,
        "DescribeDBInstances",
        &[("DBInstanceIdentifier", &names.instance)],
    )
    .await;
    assert_eq!(
        code, 404,
        "case {case:?}: expected Amazon RDS to hold no DB instance once the rollback finished, \
         got {code} {read}"
    );
    assert_eq!(
        xml_text(&read, "Code").as_deref(),
        Some("DBInstanceNotFound"),
        "case {case:?}: expected that service's modelled not-found code, got {read}"
    );
}

/// The Regions the estate above is deployed in by the test below, which is the one axis that test
/// adds to the rows at the top of this file.
///
/// Every service the chain spans is Regional, and the destination fault is worded about "the
/// current AWS Region", so WHICH Region the estate is deployed in is part of the rule rather than
/// a property of one deployment. The first is the Region the rows above deploy in, where a bucket
/// created by a stack carries no `CreateBucketConfiguration$LocationConstraint` at all ("buckets
/// in Region us-east-1 have a LocationConstraint of null"); the others are Regions where that
/// constraint is stated, and so the ones where the destination the stack created has to be
/// resolved against a Region that is not the object store's default.
const REGIONS: [&str; 3] = [REGION, "us-west-2", "eu-central-1"];

/// The SAME rule as the rows above — the estate settles with every declared resource created and
/// `StartExportTask` is decided on the call — in whatever Region the estate is deployed in.
///
/// The declaration, the waits and the assertions are the ones that test uses; the Region each
/// call is signed for is what differs. A chain that settles in one Region and stalls or answers
/// differently in another leaves a client that deployed outside the default Region exactly where
/// an un-settling stack leaves it, so the Region is asserted rather than assumed.
#[tokio::test]
async fn a_deployed_export_estate_is_decided_the_same_way_in_whatever_region_it_was_deployed_in() {
    for (offset, region) in REGIONS.iter().enumerate() {
        let region = *region;
        let case = region;
        // Past the indexes the rows above and the rollback case use, so a name says which case
        // deployed it.
        let names = Names::of(ROWS.len() + 1 + offset);
        let router = router();
        let row = &Row {
            case,
            encrypted_instance: false,
            encrypted_bucket: false,
            subnet_group: false,
            managed_policy: false,
            alias: false,
        };

        // ---- the estate: the stack settles, and every declared resource was created ----
        let (code, created) = call_in(
            &router,
            region,
            "CreateStack",
            &[
                member("StackName", &names.stack),
                member("TemplateBody", &template(row, &names)),
                member("Capabilities.member.1", NAMED_IAM),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );
        let described = settled_stack_in(case, &router, region, &names.stack).await;
        let reached = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            reached,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the deploy to complete, got {reached:?} with the resources \
             {:?}",
            resource_statuses(&router, region, &names.stack).await
        );
        for (logical, reported) in resource_statuses(&router, region, &names.stack).await {
            assert_eq!(
                reported,
                resource_status::CREATE_COMPLETE,
                "case {case:?}: expected {logical} to be created, got {reported:?}"
            );
        }

        // ---- what it published is scoped to the Region it was deployed in ----
        let outputs = outputs_of(case, &described);
        let key_arn = outputs.get("ExportKmsKeyArn").cloned().unwrap_or_default();
        assert!(
            key_arn.starts_with(&format!("arn:aws:kms:{region}:")),
            "case {case:?}: expected the key the stack created to be one of its own Region, got \
             {key_arn:?} in {outputs:?}"
        );

        // ---- the DB instance the stack reports created is available in that Region ----
        let (code, instance) = rds_in(
            &router,
            region,
            "DescribeDBInstances",
            &[("DBInstanceIdentifier", &names.instance)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected Amazon RDS to hold the deployed instance in the Region it \
             was deployed in, got {code} {instance}"
        );
        assert_eq!(
            xml_text(&instance, "DBInstanceStatus").as_deref(),
            Some("available"),
            "case {case:?}: expected the deployed instance to be available once the stack reports \
             it created, got {instance}"
        );

        // ---- the manual snapshot the export reads settles ----
        let (code, taken) = rds_in(
            &router,
            region,
            "CreateDBSnapshot",
            &[
                ("DBInstanceIdentifier", &names.instance),
                ("DBSnapshotIdentifier", &names.snapshot),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateDBSnapshot must answer 200, got {code} {taken}"
        );
        let snapshot = read_until_settled(
            &router,
            region,
            case,
            "DescribeDBSnapshots",
            &[("DBSnapshotIdentifier", &names.snapshot)],
            "Status",
            &[SNAPSHOT_CREATING],
        )
        .await;
        assert_eq!(
            xml_text(&snapshot, "Status").as_deref(),
            Some(SNAPSHOT_AVAILABLE),
            "case {case:?}: expected the manual snapshot to settle available, got {snapshot}"
        );
        let snapshot_arn = xml_text(&snapshot, "DBSnapshotArn").unwrap_or_default();
        assert!(
            snapshot_arn.starts_with(&format!("arn:aws:rds:{region}:")),
            "case {case:?}: expected the snapshot's ARN to name the Region it was taken in, got \
             {snapshot_arn:?}"
        );
        let role_arn = outputs.get("ExportRoleArn").cloned().unwrap_or_default();

        // ---- an export to a destination the object store holds nothing under is refused ----
        let absent = format!("{}-absent", names.bucket);
        let task = format!("{}-absent-task", names.stack);
        let (code, refused) = rds_in(
            &router,
            region,
            "StartExportTask",
            &[
                ("ExportTaskIdentifier", &task),
                ("SourceArn", &snapshot_arn),
                ("S3BucketName", &absent),
                ("IamRoleArn", &role_arn),
                ("KmsKeyId", &key_arn),
            ],
        )
        .await;
        assert_eq!(
            code, INVALID_BUCKET_STATUS,
            "case {case:?}: expected the export to a destination nobody holds to be refused, got \
             {code} {refused}"
        );
        assert_eq!(
            xml_text(&refused, "Code").as_deref(),
            Some(INVALID_BUCKET_CODE),
            "case {case:?}: expected the fault that reports an impossible destination, got \
             {refused}"
        );
        assert_eq!(
            xml_text(&refused, "Message")
                .map(|message| xml_unescape(&message))
                .as_deref(),
            Some(invalid_bucket_sentence(&absent).as_str()),
            "case {case:?}: expected the sentence that fault carries for the bucket the request \
             named, got {refused}"
        );
        let (code, read) = rds_in(
            &router,
            region,
            "DescribeExportTasks",
            &[("ExportTaskIdentifier", &task)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeExportTasks must answer 200, got {code} {read}"
        );
        assert!(
            xml_text(&read, "ExportTaskIdentifier").is_none(),
            "case {case:?}: a refused export must record no task, got {read}"
        );

        // ---- and the same export to the bucket the stack created is accepted and settles ----
        let control = format!("{}-task", names.stack);
        let (code, accepted) = rds_in(
            &router,
            region,
            "StartExportTask",
            &[
                ("ExportTaskIdentifier", &control),
                ("SourceArn", &snapshot_arn),
                ("S3BucketName", &names.bucket),
                ("IamRoleArn", &role_arn),
                ("KmsKeyId", &key_arn),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected the export to the stack's own destination, created in this \
             same Region, to be accepted, got {code} {accepted}"
        );
        let settled = read_until_settled(
            &router,
            region,
            case,
            "DescribeExportTasks",
            &[("ExportTaskIdentifier", &control)],
            "Status",
            &RUNNING_EXPORT_STATUSES,
        )
        .await;
        let reported = xml_text(&settled, "Status").unwrap_or_default();
        assert_ne!(
            reported, EXPORT_FAILED,
            "case {case:?}: an export to the bucket the stack created, under the role and key it \
             created, must not fail; it reported {settled}"
        );
    }
}

// ---------------------------------------------------------------------------
// The same estate over a front door that VERIFIES every request's signature
// ---------------------------------------------------------------------------

/// The emulator as it SERVES a client: every request's signature verified, and every call below
/// carrying the signature this process's own key pair produces.
///
/// The axis the tests above cannot see. Several of the judgements the chain passes through are
/// taken only for a request whose credential this process can READ — Amazon S3 holds a request's
/// SigV4 credential-scope Region against the Region of the endpoint it reached only then
/// (`service::refuses_the_addressed_region`), so with verification OFF that whole seam is skipped
/// and the deployment's own in-process hops into the object store are never judged at all. The
/// estate is exactly the one the rows above declare: what differs is that the front door
/// authenticates, which is how the emulator is run.
pub(crate) struct Verifying {
    router: MultiServiceRouter,
    callback: ::smithy_server_runtime::EmbeddedEmulator,
}

impl Verifying {
    /// The services the rows above deploy into, on one engine, behind a verifying front door,
    /// with a callback into that same router so this suite signs the way an in-process call does.
    pub(crate) fn new() -> Self {
        let (mut router, _engine) = crate::harness::router_with_engine();
        router.set_request_authentication(true);
        let callback = ::smithy_server_runtime::EmbeddedEmulator::from_router(router.clone());
        Self { router, callback }
    }

    /// One awsQuery call to `signing_name` in `region`, signed with this emulator's own key pair
    /// — the signature its verifier recomputes, which is what a verifying front door serves.
    async fn query(
        &self,
        signing_name: &str,
        version: &str,
        region: &str,
        action: &str,
        params: &[(&str, &str)],
    ) -> (u16, String) {
        let mut body = format!("Action={action}&Version={version}");
        for (name, value) in params {
            body.push('&');
            body.push_str(&form_encode(name));
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let host = format!("{signing_name}.{region}.amazonaws.com");
        let mut request = ::http::Request::builder()
            .method("POST")
            .uri(format!("https://{host}/"))
            .header("host", host.as_str())
            .header("content-type", "application/x-www-form-urlencoded")
            .body(body.into_bytes())
            .expect("a well-formed request");
        ::service_common::in_process_sigv4::sign_callback_request(
            &mut request,
            signing_name,
            region,
            &self.callback,
        )
        .await
        .unwrap_or_else(|error| panic!("signing {action} for {region} must succeed: {error}"));
        let (parts, payload) = request.into_parts();
        let response = self
            .router
            .dispatch(::http::Request::from_parts(
                parts,
                bytes::Bytes::from(payload),
            ))
            .await;
        let status = response.status().as_u16();
        (status, String::from_utf8_lossy(response.body()).to_string())
    }

    /// One CloudFormation call (`version: 2010-05-15`).
    pub(crate) async fn cloudformation(
        &self,
        region: &str,
        action: &str,
        params: &[(&str, &str)],
    ) -> (u16, String) {
        self.query("cloudformation", "2010-05-15", region, action, params)
            .await
    }

    /// One Amazon RDS call (`version: 2014-10-31`).
    pub(crate) async fn rds(
        &self,
        region: &str,
        action: &str,
        params: &[(&str, &str)],
    ) -> (u16, String) {
        self.query("rds", "2014-10-31", region, action, params).await
    }

    /// Read the stack again until it reports a status no operation is still in flight in, and
    /// answer the body that reported it. The wait is on that CONDITION, under
    /// [`CONDITION_DEADLINE`].
    async fn settled_stack(&self, case: &str, region: &str, stack: &str) -> String {
        let deadline = Instant::now() + CONDITION_DEADLINE;
        let mut seen: Vec<String> = Vec::new();
        loop {
            let (code, body) = self
                .cloudformation(region, "DescribeStacks", &[("StackName", stack)])
                .await;
            assert_eq!(
                code, 200,
                "case {case:?}: DescribeStacks must answer 200 on a verifying front door, got \
                 {code} {body}"
            );
            let reported = xml_text(&body, "StackStatus").unwrap_or_default();
            // Every status of an operation still in flight ends in this suffix
            // (`smithy_query(query="shape",shape="StackStatus")` — `CREATE_IN_PROGRESS`,
            // `ROLLBACK_IN_PROGRESS`, `REVIEW_IN_PROGRESS` and their siblings), and no terminal
            // one does.
            if !reported.ends_with("_IN_PROGRESS") {
                return body;
            }
            if seen.last().map(String::as_str) != Some(reported.as_str()) {
                seen.push(reported);
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the deploy to reach a terminal status, saw {seen:?}"
            );
            tokio::time::sleep(CONDITION_POLL).await;
        }
    }

    /// The `(LogicalResourceId, ResourceStatus)` pairs the stack reports, for a failure message
    /// that names the resource that did not come up.
    async fn resource_statuses(&self, region: &str, stack: &str) -> Vec<(String, String)> {
        let (_, body) = self
            .cloudformation(region, "DescribeStackResources", &[("StackName", stack)])
            .await;
        xml_blocks(&body, "member")
            .iter()
            .map(|entry| {
                (
                    xml_text(entry, "LogicalResourceId").unwrap_or_default(),
                    xml_text(entry, "ResourceStatus").unwrap_or_default(),
                )
            })
            .collect()
    }

    /// Read the Amazon RDS `action` again until the `tag` of its answer leaves `running`, and
    /// answer the body that reported it.
    async fn read_until_settled(
        &self,
        region: &str,
        case: &str,
        action: &str,
        params: &[(&str, &str)],
        tag: &str,
        running: &[&str],
    ) -> String {
        let deadline = Instant::now() + CONDITION_DEADLINE;
        let mut seen: Vec<String> = Vec::new();
        loop {
            let (code, body) = self.rds(region, action, params).await;
            assert_eq!(
                code, 200,
                "case {case:?}: {action} must answer 200, got {code} {body}"
            );
            let reported = xml_text(&body, tag).unwrap_or_default();
            if !running.contains(&reported.as_str()) {
                return body;
            }
            if seen.last().map(String::as_str) != Some(reported.as_str()) {
                seen.push(reported);
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected {action} to report a settled {tag}, saw {seen:?}"
            );
            tokio::time::sleep(CONDITION_POLL).await;
        }
    }
}

/// The SAME rule as the rows above — the estate settles with every declared resource created, and
/// `StartExportTask` is decided on the call — over a front door that VERIFIES every request's
/// signature, in each of the Regions [`REGIONS`] names.
///
/// What it adds: with verification ON, the deployment's own calls into the services that own the
/// declared resources are the only ones in this tree whose credential scope Amazon S3 judges, so
/// a hop addressed at one Region's endpoint while signed for another is refused for its
/// authorization header rather than served — and the resource that hop was creating fails, taking
/// the stack to a rollback the deploying client reads instead of its outputs. A chain that
/// settles on a router that waves signatures through and rolls back on the one a client really
/// talks to leaves that client exactly where an un-settling stack does, so the verifying front
/// door is asserted rather than assumed.
///
/// Two worker threads: the declared instance brings its own data plane up in this process, so the
/// suite must not be the only thing the runtime can poll.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_deployed_export_estate_is_decided_the_same_way_on_a_verifying_front_door() {
    for (offset, region) in REGIONS.iter().enumerate() {
        let region = *region;
        let case = region;
        // Past every index the tests above use, so a name says which case deployed it.
        let names = Names::of(ROWS.len() + 1 + REGIONS.len() + offset);
        let emulator = Verifying::new();
        let row = &Row {
            case,
            encrypted_instance: false,
            encrypted_bucket: false,
            subnet_group: false,
            managed_policy: false,
            alias: false,
        };

        // ---- the estate: the stack settles, and every declared resource was created ----
        let (code, created) = emulator
            .cloudformation(
                region,
                "CreateStack",
                &[
                    ("StackName", &names.stack),
                    ("TemplateBody", &template(row, &names)),
                    ("Capabilities.member.1", NAMED_IAM),
                ],
            )
            .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 on a verifying front door, got {code} \
             {created}"
        );
        let described = emulator.settled_stack(case, region, &names.stack).await;
        let reached = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            reached,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the deploy to complete, got {reached:?} with the resources \
             {:?} and the reasons {:?}",
            emulator.resource_statuses(region, &names.stack).await,
            xml_texts(&described, "StackStatusReason")
        );
        for (logical, reported) in emulator.resource_statuses(region, &names.stack).await {
            assert_eq!(
                reported,
                resource_status::CREATE_COMPLETE,
                "case {case:?}: expected {logical} to be created, got {reported:?}"
            );
        }

        // ---- the DB instance the stack reports created is available in that Region ----
        let outputs = outputs_of(case, &described);
        let key_arn = outputs.get("ExportKmsKeyArn").cloned().unwrap_or_default();
        let role_arn = outputs.get("ExportRoleArn").cloned().unwrap_or_default();
        let (code, instance) = emulator
            .rds(
                region,
                "DescribeDBInstances",
                &[("DBInstanceIdentifier", &names.instance)],
            )
            .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected Amazon RDS to hold the deployed instance, got {code} \
             {instance}"
        );
        assert_eq!(
            xml_text(&instance, "DBInstanceStatus").as_deref(),
            Some("available"),
            "case {case:?}: expected the deployed instance to be available once the stack reports \
             it created, got {instance}"
        );

        // ---- the manual snapshot the export reads settles ----
        let (code, taken) = emulator
            .rds(
                region,
                "CreateDBSnapshot",
                &[
                    ("DBInstanceIdentifier", &names.instance),
                    ("DBSnapshotIdentifier", &names.snapshot),
                ],
            )
            .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateDBSnapshot must answer 200, got {code} {taken}"
        );
        let snapshot = emulator
            .read_until_settled(
                region,
                case,
                "DescribeDBSnapshots",
                &[("DBSnapshotIdentifier", &names.snapshot)],
                "Status",
                &[SNAPSHOT_CREATING],
            )
            .await;
        assert_eq!(
            xml_text(&snapshot, "Status").as_deref(),
            Some(SNAPSHOT_AVAILABLE),
            "case {case:?}: expected the manual snapshot to settle available, got {snapshot}"
        );
        let snapshot_arn = xml_text(&snapshot, "DBSnapshotArn").unwrap_or_default();

        // ---- an export to a destination the object store holds nothing under is refused ----
        let absent = format!("{}-absent", names.bucket);
        let task = format!("{}-absent-task", names.stack);
        let (code, refused) = emulator
            .rds(
                region,
                "StartExportTask",
                &[
                    ("ExportTaskIdentifier", &task),
                    ("SourceArn", &snapshot_arn),
                    ("S3BucketName", &absent),
                    ("IamRoleArn", &role_arn),
                    ("KmsKeyId", &key_arn),
                ],
            )
            .await;
        assert_eq!(
            code, INVALID_BUCKET_STATUS,
            "case {case:?}: expected the export to a destination nobody holds to be refused, got \
             {code} {refused}"
        );
        assert_eq!(
            xml_text(&refused, "Code").as_deref(),
            Some(INVALID_BUCKET_CODE),
            "case {case:?}: expected the fault that reports an impossible destination, got \
             {refused}"
        );
        assert_eq!(
            xml_text(&refused, "Message")
                .map(|message| xml_unescape(&message))
                .as_deref(),
            Some(invalid_bucket_sentence(&absent).as_str()),
            "case {case:?}: expected the sentence that fault carries for the bucket the request \
             named, got {refused}"
        );

        // ---- and the same export to the bucket the stack created is accepted and settles ----
        let control = format!("{}-task", names.stack);
        let (code, accepted) = emulator
            .rds(
                region,
                "StartExportTask",
                &[
                    ("ExportTaskIdentifier", &control),
                    ("SourceArn", &snapshot_arn),
                    ("S3BucketName", &names.bucket),
                    ("IamRoleArn", &role_arn),
                    ("KmsKeyId", &key_arn),
                ],
            )
            .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected the export to the stack's own destination, created in this \
             same Region, to be accepted, got {code} {accepted}"
        );
        let settled = emulator
            .read_until_settled(
                region,
                case,
                "DescribeExportTasks",
                &[("ExportTaskIdentifier", &control)],
                "Status",
                &RUNNING_EXPORT_STATUSES,
            )
            .await;
        let reported = xml_text(&settled, "Status").unwrap_or_default();
        assert_ne!(
            reported, EXPORT_FAILED,
            "case {case:?}: an export to the bucket the stack created, under the role and key it \
             created, must not fail; it reported {settled}"
        );
    }
}

// ---------------------------------------------------------------------------
// The POLL BUDGET a client that drives the estate by polling spends on it
// ---------------------------------------------------------------------------

/// How long the client's own poll loop waits between two reads of one phase, and how many reads
/// of a phase the rule allows it.
///
/// The ONE bound stated tightly in this suite, because it is what the test below is about: every
/// phase of the chain is started by a call whose conclusion this emulator's clock makes due a span
/// later, so a client's FIRST read of a phase may find it in flight and the read after it must
/// find it settled.
///
/// Five seconds is TEN TIMES the longest span any of these phases is held by: the span this
/// service puts between a stack's own statuses is 500 ms
/// (`service_com_amazonaws_cloudformation_cloudformation::state::STATUS_TRANSITION_DELAY`, which
/// `crate::harness::wait_for_the_transition` waits out), Amazon RDS puts 300 ms on an instance's
/// and a snapshot's (`state::published_values::STATUS_TRANSITION_DELAY` there) and 500 ms on the
/// WHOLE of an export's progression (`state::export_tasks::EXPORT_PROGRESSION_SPAN`), and the
/// deploy and the teardown walk a few of the first of those one after another. So for the second
/// read of a phase to still find it in flight, this host would have to be running an order of
/// magnitude slow — which is what keeps the count a measure of how many intervals of its own the
/// chain costs that client rather than of how fast the host is.
const CLIENT_POLL_INTERVAL: Duration = Duration::from_secs(5);
const READS_PER_PHASE: usize = 2;

/// Which service's wire one phase of the chain is read on.
#[derive(Clone, Copy, Debug)]
enum Wire {
    CloudFormation,
    Rds,
}

/// What makes one phase SETTLED for the client reading it.
#[derive(Clone, Copy, Debug)]
enum Settled {
    /// A `StackStatus` that is no longer an operation in flight, which is what a client's own
    /// stack waiter accepts.
    StackNotInFlight,
    /// A status that is none of the ones the phase is still running in.
    NotRunning(&'static [&'static str]),
}

/// One phase of the chain as the client polling it sees it: the read it learns where that phase
/// has got from, and what makes the phase settled.
struct Phase<'a> {
    name: &'static str,
    wire: Wire,
    action: &'static str,
    params: &'a [(&'a str, &'a str)],
    tag: &'static str,
    settled: Settled,
}

/// One read of a phase, on the wire of the service that decides it.
async fn read_phase(router: &MultiServiceRouter, phase: &Phase<'_>) -> (u16, String) {
    match phase.wire {
        Wire::CloudFormation => {
            let members: Vec<(String, String)> = phase
                .params
                .iter()
                .map(|(key, value)| member(key, value))
                .collect();
            call_in(router, REGION, phase.action, &members).await
        }
        Wire::Rds => rds_in(router, REGION, phase.action, phase.params).await,
    }
}

/// Poll one phase the way a client's own loop polls it — a read, then another one interval of its
/// own later — and answer how many reads it took, the HTTP status of the read that found it
/// settled, and that read's body.
///
/// A read the service no longer answers at all is settled too: that is what a concluded deletion
/// leaves a client reading the stack by name.
///
/// Not [`read_until_settled`] and not [`crate::harness::settled_stack`], which the tests above
/// poll with: those ask whether the condition EVER holds and look again as fast as they can, which
/// is the right question for every other test here and makes the number of reads meaningless. This
/// one asks the question this test is about — how many reads OF THE CLIENT'S OWN, spaced at the
/// client's own interval, one phase costs — so the read count and the cap are what it answers, and
/// the two wires are reached through [`read_phase`] because the chain's phases are decided by two
/// different services.
async fn polled_until_settled(
    router: &MultiServiceRouter,
    case: &str,
    phase: &Phase<'_>,
) -> (usize, u16, String) {
    let name = phase.name;
    let mut seen: Vec<String> = Vec::new();
    for reads in 1..=READS_PER_PHASE {
        let (code, body) = read_phase(router, phase).await;
        if code != 200 {
            return (reads, code, body);
        }
        let reported = xml_text(&body, phase.tag).unwrap_or_default();
        let still_running = match phase.settled {
            Settled::StackNotInFlight => reported.ends_with(IN_PROGRESS_SUFFIX),
            Settled::NotRunning(running) => running.contains(&reported.as_str()),
        };
        if !still_running {
            return (reads, code, body);
        }
        seen.push(reported);
        if reads < READS_PER_PHASE {
            tokio::time::sleep(CLIENT_POLL_INTERVAL).await;
        }
    }
    panic!(
        "case {case:?}: expected {name} to be settled within {READS_PER_PHASE} reads of a client \
         polling every {CLIENT_POLL_INTERVAL:?}, it reported {seen:?}"
    );
}

/// The DB instance statuses a NEW instance is still coming up in, of the ones "Viewing DB instance
/// status" lists — what the client below is still waiting on when it reads the instance the deploy
/// created.
const COMING_UP_DB_INSTANCE_STATUSES: [&str; 3] = ["creating", "backing-up", "modifying"];

/// `DBInstance$DBInstanceStatus` — the status an instance that is up reports.
const DB_INSTANCE_AVAILABLE: &str = "available";

/// The two rows the test below drives, by their index in [`ROWS`]: the estate carrying ONE optional
/// property, and the one carrying every one of them at once, whose network, subnet group and alias
/// put the deepest chain of declared dependencies between the template and the DB instance.
///
/// The axis is the LENGTH of that chain, which is what the client's budget must not grow with.
const BUDGET_ROWS: [usize; 2] = [0, ROWS.len() - 1];

/// The POLL BUDGET the chain costs the client that drives it: the axis the rows above cannot see,
/// because every wait in them looks again as fast as it can.
///
/// RULE: **each phase of the chain — the deploy, the DB instance the owning service reports ready,
/// the manual snapshot, the export, and the teardown — is carried to its settled state by this
/// emulator's own clock within ONE interval of a client that polls on an interval of its own, so
/// the budget such a client spends on the whole chain is a fixed number of its own intervals and
/// does not grow with the chain of dependencies the template declares.**
///
/// Why it matters: a deploying client POLLS — a `DescribeStacks` loop, `aws cloudformation wait`,
/// a CDK or SAM deploy — and every one of them runs under a budget of its own. A phase that takes
/// more of that client's intervals than its budget holds is a phase it never sees conclude,
/// whatever this emulator would eventually have reported: the call behind the phase is never made,
/// so everything downstream of the deploy — here the export and its refusal — is unreachable,
/// which is exactly where an unsettling stack leaves that client.
///
/// What the rule does NOT say is that a transient status is skipped: this emulator owes a caller
/// reading straight after a call the in-flight status and the state errors that go with it, which
/// the suites above pin. What is bounded here is how long such a status lasts, not whether it is
/// reported.
///
/// Two worker threads: the declared instance brings its own data plane up in this process, so the
/// suite must not be the only thing the runtime can poll.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_estate_is_decided_within_the_poll_budget_of_a_client_that_drives_it() {
    for index in BUDGET_ROWS {
        let row = &ROWS[index];
        let case = row.case;
        let names = Names::of(index);
        let router = router();
        // Where the client's budget went, phase by phase, for the message a failure carries.
        let mut spent: Vec<(&str, usize)> = Vec::new();

        // ---- the deploy: started by CreateStack, carried by this service's own clock ----
        let (code, created) = create_stack(
            &router,
            &names.stack,
            &template(row, &names),
            &[member("Capabilities.member.1", NAMED_IAM)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );
        let stack_params = [("StackName", names.stack.as_str())];
        let deploy = Phase {
            name: "the deploy",
            wire: Wire::CloudFormation,
            action: "DescribeStacks",
            params: &stack_params,
            tag: "StackStatus",
            settled: Settled::StackNotInFlight,
        };
        let (reads, code, described) = polled_until_settled(&router, case, &deploy).await;
        spent.push((deploy.name, reads));
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeStacks must answer 200 for the stack being created, got {code} \
             {described}"
        );
        let reached = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            reached,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the deploy to complete within the client's budget, got \
             {reached:?} with the resources {:?}",
            resource_statuses(&router, REGION, &names.stack).await
        );
        let outputs = outputs_of(case, &described);

        // ---- the DB instance the deploy was waiting on, as its owning service reports it ----
        let instance_params = [("DBInstanceIdentifier", names.instance.as_str())];
        let instance = Phase {
            name: "the DB instance",
            wire: Wire::Rds,
            action: "DescribeDBInstances",
            params: &instance_params,
            tag: "DBInstanceStatus",
            settled: Settled::NotRunning(&COMING_UP_DB_INSTANCE_STATUSES),
        };
        let (reads, code, held) = polled_until_settled(&router, case, &instance).await;
        spent.push((instance.name, reads));
        assert_eq!(
            code, 200,
            "case {case:?}: expected Amazon RDS to hold the deployed instance, got {code} {held}"
        );
        assert_eq!(
            xml_text(&held, "DBInstanceStatus").as_deref(),
            Some(DB_INSTANCE_AVAILABLE),
            "case {case:?}: expected the deployed instance to be available within the client's \
             budget, got {held}; the budget went on {spent:?}"
        );

        // ---- the manual snapshot the export reads ----
        let (code, taken) = rds(
            &router,
            "CreateDBSnapshot",
            &[
                ("DBInstanceIdentifier", &names.instance),
                ("DBSnapshotIdentifier", &names.snapshot),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateDBSnapshot must answer 200 for the deployed instance, got {code} \
             {taken}"
        );
        let snapshot_params = [("DBSnapshotIdentifier", names.snapshot.as_str())];
        let snapshot_phase = Phase {
            name: "the manual snapshot",
            wire: Wire::Rds,
            action: "DescribeDBSnapshots",
            params: &snapshot_params,
            tag: "Status",
            settled: Settled::NotRunning(&[SNAPSHOT_CREATING]),
        };
        let (reads, code, snapshot) = polled_until_settled(&router, case, &snapshot_phase).await;
        spent.push((snapshot_phase.name, reads));
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeDBSnapshots must answer 200 for the snapshot just taken, got \
             {code} {snapshot}"
        );
        assert_eq!(
            xml_text(&snapshot, "Status").as_deref(),
            Some(SNAPSHOT_AVAILABLE),
            "case {case:?}: expected the manual snapshot to settle available within the client's \
             budget, got {snapshot}; the budget went on {spent:?}"
        );
        let snapshot_arn = xml_text(&snapshot, "DBSnapshotArn").unwrap_or_default();
        // The identities the stack PUBLISHED, which is where a deploying client takes the export's
        // role and key from: asserted present, so neither export below can be decided against an
        // empty ARN this test substituted for one the stack did not publish.
        let published = |key: &str| {
            let value = outputs.get(key).cloned().unwrap_or_default();
            assert!(
                !value.is_empty(),
                "case {case:?}: expected the stack to publish {key}, got {outputs:?}"
            );
            value
        };
        let role_arn = published("ExportRoleArn");
        let key_arn = published("ExportKmsKeyArn");
        assert!(
            !snapshot_arn.is_empty(),
            "case {case:?}: expected the settled snapshot to report its ARN, got {snapshot}"
        );

        // ---- the decision the client deployed the estate to make, taken ON the call ----
        let absent = format!("{}-absent", names.bucket);
        let refused_task = format!("{}-absent-task", names.stack);
        let (code, refused) = rds(
            &router,
            "StartExportTask",
            &[
                ("ExportTaskIdentifier", &refused_task),
                ("SourceArn", &snapshot_arn),
                ("S3BucketName", &absent),
                ("IamRoleArn", &role_arn),
                ("KmsKeyId", &key_arn),
            ],
        )
        .await;
        assert_eq!(
            code, INVALID_BUCKET_STATUS,
            "case {case:?}: expected the export to a destination nobody holds to be refused on the \
             call, costing the client no read of its own, got {code} {refused}; the budget went on \
             {spent:?}"
        );
        assert_eq!(
            xml_text(&refused, "Code").as_deref(),
            Some(INVALID_BUCKET_CODE),
            "case {case:?}: expected the fault that reports an impossible destination, got \
             {refused}"
        );
        assert_eq!(
            xml_text(&refused, "Message")
                .map(|message| xml_unescape(&message))
                .as_deref(),
            Some(invalid_bucket_sentence(&absent).as_str()),
            "case {case:?}: expected the sentence that fault carries for the bucket the request \
             named, got {refused}"
        );

        // ---- and the same export to the bucket the stack created ----
        let control = format!("{}-task", names.stack);
        let (code, accepted) = rds(
            &router,
            "StartExportTask",
            &[
                ("ExportTaskIdentifier", &control),
                ("SourceArn", &snapshot_arn),
                ("S3BucketName", &names.bucket),
                ("IamRoleArn", &role_arn),
                ("KmsKeyId", &key_arn),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected the export to the stack's own destination to be accepted, got \
             {code} {accepted}"
        );
        let export_params = [("ExportTaskIdentifier", control.as_str())];
        let export = Phase {
            name: "the export",
            wire: Wire::Rds,
            action: "DescribeExportTasks",
            params: &export_params,
            tag: "Status",
            settled: Settled::NotRunning(&RUNNING_EXPORT_STATUSES),
        };
        let (reads, code, settled) = polled_until_settled(&router, case, &export).await;
        spent.push((export.name, reads));
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeExportTasks must answer 200 for the accepted export, got \
             {code} {settled}"
        );
        assert_ne!(
            xml_text(&settled, "Status").unwrap_or_default(),
            EXPORT_FAILED,
            "case {case:?}: an export to the bucket the stack created, under the role and key it \
             created, must not fail; it reported {settled}"
        );

        // ---- and the teardown the client ends with ----
        let (code, asked) = call_in(
            &router,
            REGION,
            "DeleteStack",
            &[member("StackName", &names.stack)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: DeleteStack must answer 200, got {code} {asked}"
        );
        let teardown = Phase {
            name: "the teardown",
            wire: Wire::CloudFormation,
            action: "DescribeStacks",
            params: &stack_params,
            tag: "StackStatus",
            settled: Settled::StackNotInFlight,
        };
        let (reads, code, concluded) = polled_until_settled(&router, case, &teardown).await;
        spent.push((teardown.name, reads));
        // A deletion CONCLUDES within the budget: either the stack is resolvable by name no longer
        // — the `ValidationError` the reads of a stack refuse an unresolvable name with — or it
        // reports a terminal status, which for this estate is the one its own export earns it,
        // since Amazon S3 refuses to delete the destination the export wrote objects into (pinned,
        // with both documented ways past that refusal, by
        // `core/router/tests/all/cloudformation_rds_export_estate_teardown.rs`). Either answer is
        // one a client's waiter branches on; a status still in flight is not, and neither is a
        // read that failed for any other reason.
        let reported = xml_text(&concluded, "StackStatus").unwrap_or_default();
        let gone = code == 400
            && xml_text(&concluded, "Code").as_deref() == Some("ValidationError")
            && xml_text(&concluded, "Message")
                .is_some_and(|message| message.contains("does not exist"));
        assert!(
            gone || (code == 200 && !reported.ends_with(IN_PROGRESS_SUFFIX)),
            "case {case:?}: expected the deletion to conclude within the client's budget, got \
             {code} reporting {reported:?} in {concluded}; the budget went on {spent:?}"
        );
    }
}
