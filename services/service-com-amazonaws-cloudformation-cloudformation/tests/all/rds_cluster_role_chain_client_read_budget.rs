// SPDX-License-Identifier: CC0-1.0

//! What the Aurora DB cluster and the IAM roles one of its Amazon S3 features would act under cost
//! a client that deploys them by template and then drives the estate by POLLING, on an interval of
//! its own.
//!
//! RULE under test: **every status this chain puts a polling client through reaches its terminal
//! value within ONE further read of that client — the stack's `StackStatus`, and the
//! `DBClusterRole$Status` of the association a client records afterwards — and the cluster the
//! stack reports created is reported ready by the service that OWNS it on that client's FIRST read
//! of it, so it costs no read of its own. The DECISION the estate is deployed to make is therefore
//! taken ON the call: `AddRoleToDBCluster` accepts a role whose stored trust policy lets the
//! service principal Amazon RDS acts under perform `sts:AssumeRole` on it at the FIRST attempt, and
//! refuses one that does not with HTTP 400 `InvalidParameterValue` at that attempt and at every
//! attempt after it, recording nothing for it.**
//!
//! Why it matters: a client that enables an Aurora S3 integration polls — for the stack, then for
//! the association's own status — and a poll interval is the unit it pays in. A status held past
//! one interval, a cluster reported created before Amazon RDS will answer for it, or an
//! association that advances one step per read each cost such a client a whole interval of its own,
//! and a chain paid for that way outlives the budget of any tool driving it with none of the
//! decisions it exists to make ever reached. That is what the chain LOOKS like from outside when it
//! is wrong, and it is indistinguishable from a stack that never settles at all.
//!
//! What the sibling suites pin and this one does not: the trust DOCUMENT's forms on bare roles
//! ([`crate::rds_cluster_role_association_after_deploy`]) and everything else a declaration can
//! carry around them ([`crate::rds_cluster_mixed_trust_role_deployment`]) both decide the
//! association by reading on a span far shorter than any client's; neither bounds what the chain
//! COSTS a client that reads it at a client's pace, which is the only thing a deploying tool ever
//! observes. The export-estate chain of the same services is bounded the same way by
//! [`crate::rds_export_chain_client_read_budget`], whose door and read-budget reader this suite
//! shares rather than growing a second copy of.
//!
//! The rows differ along what the rule generalises over: how DEEP the dependency chain the
//! deployment has to walk is before the cluster can come up — an estate whose cluster reads only
//! the bucket's ARN through its roles, and one placed in a DB subnet group of the stack's own VPC,
//! so the cluster sits four levels down — since a deployment that cost a client a read per LEVEL
//! rather than per STATUS would be settled by this budget in the first and not in the second; WHICH
//! Region the estate is deployed in, every service the chain spans being Regional; and whether the
//! front door the client reads it over VERIFIES every request's signature, which is how the
//! emulator is run and the only state in which the deployment's own hops into the services that own
//! the declared resources are judged on the credential scope they carry.
//!
//! Every wait here is a READ of the condition the next step needs, taken again after an interval
//! far wider than every span this emulator gives these transitions; what each case asserts is the
//! status it found and how many reads it took, never how long the host took to answer.

use serde_json::{json, Value};

use crate::harness::{xml_blocks, xml_text, xml_unescape, REGION};
use crate::rds_export_chain_client_read_budget::{
    outputs_of, resource_statuses, settled_within_the_read_budget, Door, Wire, CLIENT_INTERVAL,
    CREATE_COMPLETE, READS_ALLOWED, STACK,
};

/// The `Capabilities` a create whose template names an IAM role under a name of its own has to
/// acknowledge ("if you have IAM resources with custom names, you must specify
/// CAPABILITY_NAMED_IAM").
const NAMED_IAM: &str = "CAPABILITY_NAMED_IAM";

/// The engine the declared cluster runs: Aurora PostgreSQL is the family whose published
/// `SupportedFeatureNames` carry the S3 features (`DescribeDBEngineVersions`), which is where a
/// client reads them.
const ENGINE: &str = "aurora-postgresql";

/// The master user every declared cluster is created with, and its password — test credentials, and
/// the only place in this suite they appear.
const MASTER_USER: &str = "clusteradmin";
const MASTER_PASSWORD: &str = "cluster-Secret-99";

/// The service principal a role Amazon RDS acts under for a DB cluster feature must be granted
/// `sts:AssumeRole` by, and one that is not it.
const RDS_PRINCIPAL: &str = "rds.amazonaws.com";
const OTHER_PRINCIPAL: &str = "ec2.amazonaws.com";

/// The `FeatureName` the associations below are made for: an S3 integration of the engine family
/// the declared cluster runs.
const FEATURE_NAME: &str = "s3Import";

/// `DBCluster$Status` — what a cluster that is up reports, and the statuses a new one is still
/// coming up out of.
const AVAILABLE: &str = "available";

/// `DBClusterRole$Status` — the value an association that holds reports, and the one its own
/// documentation states is NOT terminal ("PENDING - the IAM role ARN is being associated with the
/// DB cluster"), which a settled association is therefore never left in.
const ACTIVE: &str = "ACTIVE";
const PENDING: &str = "PENDING";

/// The code and status Amazon RDS refuses a role integration it cannot perform with: the Query
/// API's client refusal, since `AddRoleToDBCluster` models no fault for it
/// (`smithy_query(query="operation",operation="AddRoleToDBCluster")`).
const REFUSED_STATUS: u16 = 400;
const REFUSED_CODE: &str = "InvalidParameterValue";

/// The ONE fixed sentence that refusal carries — no part of it is taken from the request or from
/// this emulator's state, so it is spelled out here rather than read from the code under test.
const REFUSED_MESSAGE: &str = "IAM role ARN value is invalid or does not include the required \
                               permissions for: AWS_ROLE_INTEGRATION";

/// How many times the role Amazon RDS may not assume is offered: the rule is about EVERY attempt,
/// and a client retrying while the refusal stands never stops retrying, so one call cannot settle
/// it.
const ATTEMPTS: usize = 3;

/// One row: how deep the dependency chain the deployment walks before the cluster can come up,
/// which Region the estate is deployed in, and whether the front door it is read over verifies
/// every request's signature.
struct Row {
    case: &'static str,
    /// Whether the cluster sits in a DB subnet group of the stack's own VPC, which puts three more
    /// levels (the VPC, its subnets, the group over them) in front of it.
    subnet_group: bool,
    /// The Region every call of the row is signed for and the estate is deployed in.
    region: &'static str,
    /// Whether the emulator the row drives verifies every request's signature.
    verifying: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "an estate whose cluster reads only the bucket its roles grant on",
        subnet_group: false,
        region: REGION,
        verifying: false,
    },
    Row {
        case: "an estate whose cluster sits four levels down, in the stack's own subnet group",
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

/// The names one row's resources are declared under, each derived from the row's own stack so every
/// row is an estate of its own.
struct Names {
    stack: String,
    bucket: String,
    trusted_role: String,
    mistrusted_role: String,
    cluster: String,
}

impl Names {
    fn of(index: usize) -> Self {
        let stack = format!("rds-cluster-role-budget-{index}");
        Self {
            bucket: format!("{stack}-data"),
            trusted_role: format!("{stack}-trusted"),
            mistrusted_role: format!("{stack}-mistrusted"),
            cluster: format!("{stack}-cluster"),
            stack,
        }
    }
}

/// A trust document granting `sts:AssumeRole` to one service principal, as the template declares it
/// inline.
fn trust_document(principal: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": principal},
            "Action": "sts:AssumeRole",
        }],
    })
}

/// One declared role: the trust document that decides the association, and the SAME S3 identity
/// policy on each — granted on the bucket by the ARN the stack published for it — so the trust is
/// the only difference between the two roles of the estate.
fn declared_role(name: &str, principal: &str) -> Value {
    json!({
        "Type": "AWS::IAM::Role",
        "Properties": {
            "RoleName": name,
            "AssumeRolePolicyDocument": trust_document(principal),
            "Policies": [{
                "PolicyName": "read-the-bucket",
                "PolicyDocument": {
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Action": ["s3:GetObject", "s3:ListBucket"],
                        "Resource": [
                            {"Fn::GetAtt": ["DataBucket", "Arn"]},
                            {"Fn::Sub": "${DataBucket.Arn}/*"},
                        ],
                    }],
                },
            }],
        },
    })
}

/// One row's whole template: the bucket the integration would read, the two roles that would act on
/// it, and the cluster the association is recorded on, plus the network the deeper row places that
/// cluster in, and the outputs a deploying client reads the identities of what it created from.
fn template(row: &Row, names: &Names) -> String {
    let mut resources = serde_json::Map::new();
    resources.insert(
        "DataBucket".to_string(),
        json!({
            "Type": "AWS::S3::Bucket",
            "DeletionPolicy": "Delete",
            "Properties": {"BucketName": names.bucket},
        }),
    );
    resources.insert(
        "TrustedRole".to_string(),
        declared_role(&names.trusted_role, RDS_PRINCIPAL),
    );
    resources.insert(
        "MistrustedRole".to_string(),
        declared_role(&names.mistrusted_role, OTHER_PRINCIPAL),
    );

    let mut cluster = json!({
        "DBClusterIdentifier": names.cluster,
        "Engine": ENGINE,
        "MasterUsername": MASTER_USER,
        "MasterUserPassword": MASTER_PASSWORD,
    });
    if row.subnet_group {
        resources.insert(
            "Vpc".to_string(),
            json!({"Type": "AWS::EC2::VPC", "Properties": {"CidrBlock": "10.21.0.0/16"}}),
        );
        for (logical, cidr, zone) in [("SubA", "10.21.1.0/24", 0), ("SubB", "10.21.2.0/24", 1)] {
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
        cluster["DBSubnetGroupName"] = json!({"Ref": "SubnetGroup"});
    }
    resources.insert(
        "DbCluster".to_string(),
        json!({
            "Type": "AWS::RDS::DBCluster",
            "DeletionPolicy": "Delete",
            "Properties": cluster,
        }),
    );

    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": Value::Object(resources),
        "Outputs": {
            "ClusterId": {"Value": {"Ref": "DbCluster"}},
            "TrustedRoleArn": {"Value": {"Fn::GetAtt": ["TrustedRole", "Arn"]}},
            "MistrustedRoleArn": {"Value": {"Fn::GetAtt": ["MistrustedRole", "Arn"]}},
            "BucketName": {"Value": {"Ref": "DataBucket"}},
        },
    })
    .to_string()
}

/// The `(RoleArn, FeatureName, Status)` triples Amazon RDS reports on the cluster `identifier`, one
/// per `AssociatedRoles` entry of its answer.
async fn reported_roles(
    door: &Door,
    region: &str,
    case: &str,
    identifier: &str,
) -> Vec<(String, String, String)> {
    let (code, described) = door
        .call(
            Wire::Rds,
            region,
            "DescribeDBClusters",
            &[("DBClusterIdentifier", identifier)],
        )
        .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected Amazon RDS to report the deployed cluster {identifier:?}, got \
         {code} {described}"
    );
    xml_blocks(&described, "AssociatedRoles")
        .iter()
        .flat_map(|listed| xml_blocks(listed, "DBClusterRole"))
        .map(|entry| {
            (
                xml_text(&entry, "RoleArn").unwrap_or_default(),
                xml_text(&entry, "FeatureName").unwrap_or_default(),
                xml_text(&entry, "Status").unwrap_or_default(),
            )
        })
        .collect()
}

/// The `Status` the association of `role_arn` reports, read the way a CLIENT reads it — once, and
/// once more an interval of its own later — and answered once it is no longer on its way.
///
/// The budget is the thing under test, so it is the one bound stated tightly: an association still
/// `PENDING` on the last read this allows is one that costs its reader another whole interval,
/// which is the failure this suite exists to report.
async fn settled_role_status(
    door: &Door,
    region: &str,
    case: &str,
    identifier: &str,
    role_arn: &str,
) -> String {
    let mut seen: Vec<String> = Vec::new();
    for read in 1..=READS_ALLOWED {
        let reported = reported_roles(door, region, case, identifier).await;
        let held = reported
            .iter()
            .find(|(arn, _, _)| arn == role_arn)
            .map(|(_, _, status)| status.clone());
        match held {
            Some(status) if status != PENDING => return status,
            other => {
                seen.push(other.unwrap_or_else(|| "no entry at all".to_string()));
                assert!(
                    read < READS_ALLOWED,
                    "case {case:?}: expected the association the accepted call recorded to report \
                     a terminal status within {READS_ALLOWED} reads {CLIENT_INTERVAL:?} apart, saw \
                     {seen:?} among {reported:?}"
                );
                tokio::time::sleep(CLIENT_INTERVAL).await;
            }
        }
    }
    unreachable!("the read budget is asserted inside the loop")
}

/// One `AddRoleToDBCluster` over Amazon RDS's own wire, answered with the HTTP status and the XML
/// body.
async fn add_role(door: &Door, region: &str, identifier: &str, role_arn: &str) -> (u16, String) {
    door.call(
        Wire::Rds,
        region,
        "AddRoleToDBCluster",
        &[
            ("DBClusterIdentifier", identifier),
            ("RoleArn", role_arn),
            ("FeatureName", FEATURE_NAME),
        ],
    )
    .await
}

// Two worker threads: a declared DB cluster brings its own data plane up in this process, so the
// suite must not be the only thing the runtime can poll.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_cluster_role_chain_reaches_its_verdict_within_a_polling_clients_read_budget() {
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
        let identifier = outputs.get("ClusterId").cloned().unwrap_or_default();
        let trusted = outputs.get("TrustedRoleArn").cloned().unwrap_or_default();
        let mistrusted = outputs
            .get("MistrustedRoleArn")
            .cloned()
            .unwrap_or_default();

        // ---- the cluster the stack reports created is one Amazon RDS answers for, on the
        // client's FIRST read of it: a resource reported created before its owning service will
        // report it ready costs that client an interval of its own that the stack's own status
        // already spent ----
        let (code, cluster) = door
            .call(
                Wire::Rds,
                region,
                "DescribeDBClusters",
                &[("DBClusterIdentifier", &identifier)],
            )
            .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected Amazon RDS to hold the deployed cluster, got {code} {cluster}"
        );
        // Read inside the `DBCluster` the answer reports rather than over the whole body: a
        // cluster carries members of its own that report a `Status` (its associations, its domain
        // memberships), so the element this asserts on is the one the CLUSTER reports.
        let reported = xml_blocks(&cluster, "DBCluster");
        let block = reported.first().cloned().unwrap_or_default();
        assert_eq!(
            xml_text(&block, "Status").as_deref(),
            Some(AVAILABLE),
            "case {case:?}: expected the deployed cluster to be available on the first read a \
             client takes once the stack reports it created, got {cluster}"
        );

        // ---- the DECISION the estate was deployed to make, taken on the FIRST call for the role
        // the service may assume, and settled within the same read budget ----
        let (code, accepted) = add_role(&door, region, &identifier, &trusted).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected the role whose trust policy names {RDS_PRINCIPAL} to be \
             associated on the first attempt, got {code} {accepted}"
        );
        let status = settled_role_status(&door, region, case, &identifier, &trusted).await;
        assert_eq!(
            status, ACTIVE,
            "case {case:?}: expected the association to settle {ACTIVE}, got {status:?}"
        );

        // ---- and the role the service may NOT assume: refused on the call, at that attempt and at
        // every attempt after it, with nothing recorded for it ----
        for attempt in 1..=ATTEMPTS {
            let (code, refused) = add_role(&door, region, &identifier, &mistrusted).await;
            assert_eq!(
                code, REFUSED_STATUS,
                "case {case:?}/attempt {attempt}: expected the role whose trust policy names \
                 {OTHER_PRINCIPAL} to be refused on the call, got {code} {refused}"
            );
            assert_eq!(
                xml_text(&refused, "Code").as_deref(),
                Some(REFUSED_CODE),
                "case {case:?}/attempt {attempt}: expected the refusal Amazon RDS words a role \
                 integration it cannot perform in, got {refused}"
            );
            assert_eq!(
                xml_text(&refused, "Message")
                    .map(|message| xml_unescape(&message))
                    .as_deref(),
                Some(REFUSED_MESSAGE),
                "case {case:?}/attempt {attempt}: expected the one sentence that refusal carries, \
                 got {refused}"
            );
            let reported = reported_roles(&door, region, case, &identifier).await;
            assert!(
                reported.iter().all(|(arn, _, _)| arn != &mistrusted),
                "case {case:?}/attempt {attempt}: a refused association records nothing, got \
                 {reported:?}"
            );
            // ...and the association that WAS made is untouched by the refusals beside it.
            assert!(
                reported
                    .iter()
                    .any(|(arn, feature, status)| arn == &trusted
                        && feature == FEATURE_NAME
                        && status == ACTIVE),
                "case {case:?}/attempt {attempt}: expected the accepted association to stand \
                 {ACTIVE}, got {reported:?}"
            );
        }
    }
}
