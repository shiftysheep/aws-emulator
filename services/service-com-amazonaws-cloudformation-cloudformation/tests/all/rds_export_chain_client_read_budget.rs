// SPDX-License-Identifier: CC0-1.0

//! What the Amazon RDS snapshot-export estate a stack deploys owes a client that reads it on an
//! interval of its OWN.
//!
//! RULE under test: **every status this chain puts a polling client through reaches its terminal
//! value within ONE further read of that client — the stack's `StackStatus`, the manual
//! snapshot's `Status` and the accepted export's `ExportTask$Status` — and the resources the
//! deployment created are reported ready by the services that OWN them at the moment the stack
//! reports them created, so none of them costs that client a read of its own. A client therefore
//! reaches the DECISION it deployed the estate to make — `StartExportTask` refused for a
//! destination the object store holds no bucket under — after one read per status it polls, not
//! one per status TRANSITION and not one per resource the template declares.**
//!
//! Why it matters: every client that deploys a database by template polls, and a poll interval is
//! the unit it pays in. A status held past one interval, a resource reported created before the
//! owning service will answer for it, or a progression that advances one step per read each cost
//! such a client a whole interval of its own, and a chain of four polled statuses paid for that
//! way outlives the budget of any tool driving it — `aws cloudformation deploy`, a CDK deploy, a
//! CI step — with none of the decisions it exists to make ever reached. That is what the chain
//! LOOKS like from outside when it is wrong, and it is indistinguishable from a stack that never
//! settles at all.
//!
//! What the sibling suites pin and this one does not: `rds_s3_export_estate_stack.rs` asserts the
//! VALUES this chain produces (the endpoint the stack publishes, the fault's own sentence, the
//! export the stack's own bucket accepts) by reading on a span far shorter than any client's, and
//! `crate::rds_snapshot_and_endpoint_resource_types` the resource types a template may declare.
//! Neither bounds what the chain costs a client that reads it at a client's pace, which is the
//! only thing a deploying tool ever observes.
//!
//! The rows differ along what the rule generalises over: how DEEP the dependency chain the
//! deployment has to walk is before the DB instance can come up — an estate whose instance reads
//! only the key and the role, and one placed in a DB subnet group of the stack's own VPC, so the
//! instance sits four levels down — since a deployment that cost a client a read per level rather
//! than per status would be settled by this budget in the first and not in the second; WHICH
//! Region the estate is deployed in, every service the chain spans being Regional; and whether the
//! front door the client reads it over VERIFIES every request's signature, which is how the
//! emulator is run and which is the only state in which the deployment's own hops into the
//! services that own the declared resources are judged on the credential scope they carry
//! (Amazon S3 holds a request's scope Region against the endpoint it reached only for a credential
//! this process can read). A chain that costs one read per status on a router that waves
//! signatures through in the default Region, and an interval more per status — or a rollback —
//! outside it or behind a verifying door, leaves the deploying client exactly where an unsettled
//! stack does.
//!
//! Every wait here is a READ of the condition the next step needs, taken again after an interval
//! far wider than every span this emulator gives these transitions; what each case asserts is the
//! status it found and how many reads it took, never how long the host took to answer.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::stack_lifecycle::{
    call_in, member, rds_in, router, xml_blocks, xml_text, xml_texts, xml_unescape, REGION,
};
// The front door that verifies every request's signature, written once for this target by the
// suite that asserts the VALUES this estate produces, reused rather than built a second time.
use crate::rds_s3_export_estate_stack::Verifying;

/// The `Capabilities` a create whose template names an IAM role under a name of its own has to
/// acknowledge ("if you have IAM resources with custom names, you must specify
/// CAPABILITY_NAMED_IAM").
const NAMED_IAM: &str = "CAPABILITY_NAMED_IAM";

/// The master user every declared instance is created with, and its password — test credentials,
/// and the only place in this suite they appear.
const MASTER_USER: &str = "budgetadmin";
const MASTER_PASSWORD: &str = "budget-Secret-99";

/// How far apart a client's reads of one status are, and how many of them this rule allows it.
///
/// The interval is an order of magnitude wider than every span this emulator puts between the
/// statuses below, so what the count measures is whether a status is held for a span of this
/// emulator's own or for an interval of the READER's — not how fast the host is. Two reads is
/// what observing one transition costs: the read taken straight after the call that starts it,
/// which may still find the transient value, and the next one, which has to find the terminal
/// value whatever happened in between.
pub(crate) const CLIENT_INTERVAL: Duration = Duration::from_secs(5);
/// See [`CLIENT_INTERVAL`].
pub(crate) const READS_ALLOWED: usize = 2;

/// Which service's wire one polled status is read over.
///
/// `pub(crate)` for the reason [`Door`] is: the sibling budget suite
/// ([`crate::rds_cluster_role_chain_client_read_budget`]) measures another chain of this same
/// estate over the same two wires, so there is ONE calling convention for both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wire {
    CloudFormation,
    Rds,
}

/// One status this chain puts a polling client through: how it is read, what the answer reports it
/// in, and the values it carries while it is still on its way.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PolledStatus {
    /// What the status is about, for the message a failing case carries.
    pub(crate) stage: &'static str,
    pub(crate) wire: Wire,
    pub(crate) action: &'static str,
    /// The element of the answer that reports the status.
    pub(crate) tag: &'static str,
    /// The values the status carries while the work behind it is still owed.
    pub(crate) transient: &'static [&'static str],
}

/// `StackStatus` — the value a create carries while it is running, from the modelled
/// `StackStatus` enum.
pub(crate) const STACK: PolledStatus = PolledStatus {
    stage: "the stack's own status",
    wire: Wire::CloudFormation,
    action: "DescribeStacks",
    tag: "StackStatus",
    transient: &["CREATE_IN_PROGRESS"],
};

/// `DBSnapshot$Status` — the status a snapshot carries while it is still being taken.
const SNAPSHOT: PolledStatus = PolledStatus {
    stage: "the manual snapshot's status",
    wire: Wire::Rds,
    action: "DescribeDBSnapshots",
    tag: "Status",
    transient: &["creating"],
};

/// `ExportTask$Status` — the statuses an accepted export carries while it is still on its way. The
/// values AWS documents for this member are `CANCELED`, `CANCELING`, `COMPLETE`, `FAILED`,
/// `IN_PROGRESS` and `STARTING` (`smithy_query(query="shape",shape="ExportTask")`, member
/// `Status`).
const EXPORT: PolledStatus = PolledStatus {
    stage: "the accepted export's status",
    wire: Wire::Rds,
    action: "DescribeExportTasks",
    tag: "Status",
    transient: &["STARTING", "IN_PROGRESS", "CANCELING"],
};

/// The terminal `StackStatus` a create that deployed everything reaches.
pub(crate) const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
/// `DBInstance$DBInstanceStatus` / `DBSnapshot$Status` — what each reports once it is up.
const AVAILABLE: &str = "available";
/// `ExportTask$Status` — the terminal status an export that did not finish its work carries.
const EXPORT_FAILED: &str = "FAILED";

/// What Amazon RDS answers for an export whose destination it cannot find: the `httpError` of the
/// `InvalidS3BucketFault` `StartExportTask` models, and the `awsQueryError` code that fault
/// carries (`smithy_query(query="operation",operation="StartExportTask")`).
const INVALID_BUCKET_STATUS: u16 = 400;
const INVALID_BUCKET_CODE: &str = "InvalidS3BucketFault";

/// The sentence Amazon RDS refuses an export whose destination it cannot find with, built from the
/// name the REQUEST carried: the two sentences are fixed and the bucket name is the only part that
/// varies.
fn invalid_bucket_sentence(bucket: &str) -> String {
    format!(
        "The S3 bucket {bucket} isn't valid. Either it isn't located in the current AWS Region or \
         it doesn't exist."
    )
}

/// One row: how deep the dependency chain the deployment walks before the instance can come up,
/// which Region the estate is deployed in, and whether the front door it is read over verifies
/// every request's signature.
struct Row {
    case: &'static str,
    /// Whether the instance sits in a DB subnet group of the stack's own VPC, which puts three
    /// more levels (the VPC, its subnets, the group over them) in front of it.
    subnet_group: bool,
    /// The Region every call of the row is signed for and the estate is deployed in.
    region: &'static str,
    /// Whether the emulator the row drives verifies every request's signature.
    verifying: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "an estate whose instance reads only the key and the role",
        subnet_group: false,
        region: REGION,
        verifying: false,
    },
    Row {
        case: "an estate whose instance sits four levels down, in the stack's own subnet group",
        subnet_group: true,
        region: REGION,
        verifying: false,
    },
    Row {
        case: "an estate deployed outside the default Region, read over a verifying front door",
        subnet_group: false,
        region: "us-west-2",
        verifying: true,
    },
];

/// The front door one row's client reaches the emulator through, and the ONE call shape every
/// read below is taken over — so a row that drives a verifying door asserts the same statuses as
/// one that does not.
pub(crate) enum Door {
    /// The router this crate's suites drive, which waves signatures through.
    Open(MultiServiceRouter),
    /// The same services behind a front door that verifies every request's signature, each call
    /// carrying the signature this process's own key pair produces.
    Verifying(Verifying),
}

impl Door {
    /// The door the row asks for, over services of its own: every row is an estate of its own, so
    /// no row can be decided by what another left behind.
    pub(crate) fn of(verifying: bool) -> Self {
        if verifying {
            Self::Verifying(Verifying::new())
        } else {
            Self::Open(router())
        }
    }

    /// One call to `wire` in `region`, answered with the HTTP status and the XML body.
    pub(crate) async fn call(
        &self,
        wire: Wire,
        region: &str,
        action: &str,
        params: &[(&str, &str)],
    ) -> (u16, String) {
        match (self, wire) {
            (Self::Open(router), Wire::CloudFormation) => {
                let members: Vec<(String, String)> = params
                    .iter()
                    .map(|(name, value)| member(name, value))
                    .collect();
                call_in(router, region, action, &members).await
            }
            (Self::Open(router), Wire::Rds) => rds_in(router, region, action, params).await,
            (Self::Verifying(door), Wire::CloudFormation) => {
                door.cloudformation(region, action, params).await
            }
            (Self::Verifying(door), Wire::Rds) => door.rds(region, action, params).await,
        }
    }
}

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
        let stack = format!("rds-export-budget-{index}");
        Self {
            bucket: format!("{stack}-destination"),
            role: format!("{stack}-role"),
            instance: format!("{stack}-instance"),
            snapshot: format!("{stack}-snapshot"),
            stack,
        }
    }
}

/// One row's whole template: the destination bucket, the key the export is encrypted under, the
/// role the export runs as and the DB instance whose snapshot is exported, plus the network the
/// deeper row places that instance in, and the outputs a deploying client reads the identities of
/// what it created from.
fn template(row: &Row, names: &Names) -> String {
    let mut resources = serde_json::Map::new();
    resources.insert(
        "GoodBucket".to_string(),
        json!({
            "Type": "AWS::S3::Bucket",
            "DeletionPolicy": "Delete",
            "Properties": {"BucketName": names.bucket},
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
    resources.insert(
        "ExportRole".to_string(),
        json!({
            "Type": "AWS::IAM::Role",
            "Properties": {
                "RoleName": names.role,
                // The principal that performs a snapshot export, which is the only one that can
                // assume an export role.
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
            },
        }),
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
    if row.subnet_group {
        resources.insert(
            "Vpc".to_string(),
            json!({"Type": "AWS::EC2::VPC", "Properties": {"CidrBlock": "10.11.0.0/16"}}),
        );
        for (logical, cidr, zone) in [("SubA", "10.11.1.0/24", 0), ("SubB", "10.11.2.0/24", 1)] {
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
        },
    })
    .to_string()
}

/// The stack's outputs, keyed by `OutputKey`: the answer carries one `OutputValue` per key, so the
/// two parallel lists zip.
pub(crate) fn outputs_of(case: &str, described: &str) -> BTreeMap<String, String> {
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
pub(crate) async fn resource_statuses(
    door: &Door,
    region: &str,
    stack: &str,
) -> Vec<(String, String)> {
    let (_, body) = door
        .call(
            Wire::CloudFormation,
            region,
            "DescribeStackResources",
            &[("StackName", stack)],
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

/// Read one polled status the way a CLIENT does — once, and once more an interval of its own
/// later — and answer the body that reported it no longer on its way.
///
/// The budget is the thing under test, so it is the one bound stated tightly: a status still
/// transient on the last read this allows is one that costs its reader another whole interval,
/// which is the failure this suite exists to report.
pub(crate) async fn settled_within_the_read_budget(
    door: &Door,
    region: &str,
    case: &str,
    polled: &PolledStatus,
    params: &[(&str, &str)],
) -> String {
    let mut seen: Vec<String> = Vec::new();
    for read in 1..=READS_ALLOWED {
        let (code, body) = door.call(polled.wire, region, polled.action, params).await;
        assert_eq!(
            code, 200,
            "case {case:?}: {} must answer 200, got {code} {body}",
            polled.action
        );
        let reported = xml_text(&body, polled.tag).unwrap_or_default();
        if !polled.transient.contains(&reported.as_str()) {
            return body;
        }
        seen.push(reported);
        assert!(
            read < READS_ALLOWED,
            "case {case:?}: expected {} to have settled within {READS_ALLOWED} reads {:?} apart, \
             saw {seen:?}",
            polled.stage,
            CLIENT_INTERVAL
        );
        tokio::time::sleep(CLIENT_INTERVAL).await;
    }
    unreachable!("the read budget is asserted inside the loop")
}

// Two worker threads: a declared DB instance brings its own data plane up in this process, so the
// suite must not be the only thing the runtime can poll.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_export_chain_reaches_its_verdict_within_a_polling_clients_read_budget() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let region = row.region;
        let names = Names::of(index);
        let door = Door::of(row.verifying);

        // ---- the deploy: settled within the reads a client on its own interval takes ----
        let (code, created) = door
            .call(
                Wire::CloudFormation,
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
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );
        let described = settled_within_the_read_budget(
            &door,
            region,
            case,
            &STACK,
            &[("StackName", &names.stack)],
        )
        .await;
        let reached = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            reached, CREATE_COMPLETE,
            "case {case:?}: expected the deploy to complete, got {reached:?} with the resources \
             {:?}",
            resource_statuses(&door, region, &names.stack).await
        );
        let outputs = outputs_of(case, &described);

        // ---- the instance the stack reports created is one Amazon RDS answers for, on the
        // client's FIRST read of it: a resource reported created before its owning service will
        // report it ready costs that client an interval of its own that the stack's own status
        // already spent ----
        let (code, instance) = door
            .call(
                Wire::Rds,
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
            Some(AVAILABLE),
            "case {case:?}: expected the deployed instance to be available on the first read a \
             client takes once the stack reports it created, got {instance}"
        );

        // ---- the manual snapshot the export reads, settled within the same budget ----
        let (code, taken) = door
            .call(
                Wire::Rds,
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
        let snapshot = settled_within_the_read_budget(
            &door,
            region,
            case,
            &SNAPSHOT,
            &[("DBSnapshotIdentifier", &names.snapshot)],
        )
        .await;
        assert_eq!(
            xml_text(&snapshot, "Status").as_deref(),
            Some(AVAILABLE),
            "case {case:?}: expected the manual snapshot to settle available, got {snapshot}"
        );
        let snapshot_arn = xml_text(&snapshot, "DBSnapshotArn").unwrap_or_default();
        let role_arn = outputs.get("ExportRoleArn").cloned().unwrap_or_default();
        let key_arn = outputs.get("ExportKmsKeyArn").cloned().unwrap_or_default();

        // ---- the DECISION the estate was deployed to make, taken on the call ----
        let absent = format!("{}-absent", names.bucket);
        let task = format!("{}-absent-task", names.stack);
        let (code, refused) = door
            .call(
                Wire::Rds,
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
            "case {case:?}: expected the export to a destination nobody holds to be refused on \
             the call, got {code} {refused}"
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
        // ...and the refusal is a decision about the REQUEST, so it costs the client no read at
        // all: a report narrowed to the identifier it named carries no task, on the first read.
        let (code, after_refusal) = door
            .call(
                Wire::Rds,
                region,
                "DescribeExportTasks",
                &[("ExportTaskIdentifier", &task)],
            )
            .await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeExportTasks must be served after the refusal, got {code} \
             {after_refusal}"
        );
        assert!(
            xml_blocks(&after_refusal, "ExportTask").is_empty(),
            "case {case:?}: a refused export records no task, got {after_refusal}"
        );

        // ---- and the control, whose own progression costs the client one read too ----
        let control = format!("{}-task", names.stack);
        let (code, accepted) = door
            .call(
                Wire::Rds,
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
            "case {case:?}: expected the export to the bucket the stack created to be accepted, \
             got {code} {accepted}"
        );
        let exported = settled_within_the_read_budget(
            &door,
            region,
            case,
            &EXPORT,
            &[("ExportTaskIdentifier", &control)],
        )
        .await;
        let settled = xml_text(&exported, "Status").unwrap_or_default();
        assert_ne!(
            settled, EXPORT_FAILED,
            "case {case:?}: expected the accepted export to finish its work, got {exported}"
        );
    }
}
