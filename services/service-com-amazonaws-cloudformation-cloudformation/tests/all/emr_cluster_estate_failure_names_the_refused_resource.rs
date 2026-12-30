// SPDX-License-Identifier: CC0-1.0

//! An Amazon EMR estate deployed by ONE stack — the cluster and the Amazon S3 bucket it logs
//! into — and WHICH of the two a failure of that deployment is attributed to.
//!
//! RULE: a stack's resources are created by calling the service that OWNS each of them for the
//! stack's own Region, so what a resource is judged by is that service's answer about the
//! DECLARATION — never an answer about the address the provider's call reached or the Region its
//! credential scope named. A declaration the owning service accepts reaches `CREATE_COMPLETE` and
//! the resource is readable through that service's own read at the stack's Region, carrying what
//! the template declared; a declaration it refuses fails THAT resource, with that service's own
//! sentence as the event's `ResourceStatusReason`, while the resources the deployment had already
//! made stay reported as created.
//!
//! What the rule buys a client is the DIAGNOSIS. Every realistic analytics template stages its
//! logs, scripts and crawl targets in an `AWS::S3::Bucket` that everything else `DependsOn`, so a
//! provider whose call were answered about its own addressing would fail the BUCKET — and a stack
//! that rolls back on its bucket never attempts the resource whose property was actually wrong,
//! which leaves the real rejection unobservable. Both halves are therefore asserted on every row:
//! no event reason may carry either answer Amazon S3 gives a request that reached another Region
//! than the one it was signed for, and the bucket must reach `CREATE_COMPLETE` even on the rows
//! where the deployment fails.
//!
//! The rows differ along what the rule generalises over: the REGION the estate is deployed in
//! (the one whose buckets report no location constraint, another of the same partition, and one
//! on another continent), and whether the cluster's `JobFlowRole` names an EC2 instance profile
//! the account HOLDS — which Amazon EMR resolves when it launches a cluster, refusing the launch
//! with `Invalid InstanceProfile: <name>.` for a value that names none.
//!
//! Amazon EMR is mounted by THIS suite's own router, beside the Amazon S3 and IAM the shared
//! harness carries: no other suite of this target deploys a cluster, so the service that owns it
//! is mounted here rather than in `harness::router_with_engine`.
//!
//! Nothing here sleeps for a span: the wait is for the stack's own STATUS
//! ([`crate::harness::settled_stack_status`]), looked at again until it is terminal or a generous
//! deadline passes, and no assertion reads the wall clock.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    assert_sdk_diagnostic_with_attempts, call_in, envelope_parts, member, physical_resource_id_in,
    settled_stack_status, xml_blocks, xml_text, xml_unescape, AMBIENT_ACCESS_KEY_ID,
};
use crate::stack_lifecycle::iam;
use crate::stack_resource_provisioning::s3_in;

/// The statuses a `CreateStack` comes to rest in, as `StackStatus` spells them
/// (`smithy_query(query="shape", shape="StackStatus")`).
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const CREATE_FAILED: &str = "CREATE_FAILED";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";

/// The two answers Amazon S3 gives a request that reached another Region than the one serving the
/// bucket it addressed: the refusal for the credential scope the request was signed under, and
/// the redirect to the Region the bucket is served at. Neither is an answer about a DECLARATION,
/// so neither may appear in the events of a stack whose providers called the owning service for
/// the stack's own Region.
const WRONG_REGION_ANSWERS: [&str; 2] = ["AuthorizationHeaderMalformed", "PermanentRedirect"];

/// The EC2 instance profile the rows that deploy name as their cluster's `JobFlowRole`, created
/// in this account before any stack is deployed — the same prerequisite a template naming
/// `EMR_EC2_DefaultRole` has on AWS ("In order to use the default role, you must have already
/// created it", `RunJobFlow$JobFlowRole`).
const HELD_PROFILE: &str = "EMR_EC2_DefaultRole";

/// The service role every cluster below declares. Amazon EMR resolves the INSTANCE PROFILE when
/// it launches a cluster, so this value is not what any row turns on.
const SERVICE_ROLE: &str = "EMR_DefaultRole";

/// A trust policy EC2 may assume, so the role the instance profile carries is one a cluster's
/// instances could run as. Written with no `&`, `=`, `+` or `%`, so it travels in an awsQuery
/// form body as written.
const EC2_TRUST_POLICY: &str = "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Allow\",\
     \"Principal\":{\"Service\":\"ec2.amazonaws.com\"},\"Action\":\"sts:AssumeRole\"}]}";

/// The release every cluster below declares, and the logical ids the template gives its two
/// resources.
const RELEASE_LABEL: &str = "emr-6.15.0";
const BUCKET_ID: &str = "LogBucket";
const CLUSTER_ID: &str = "Cluster";

/// Amazon EMR's `X-Amz-Target` prefix (its own service shape, `ElasticMapReduce`), on the
/// `awsJson1_1` protocol its model declares, and the way its SDK names the service in the
/// diagnostic CloudFormation quotes its answers in.
const EMR_TARGET_PREFIX: &str = "ElasticMapReduce";
const EMR_SDK_NAME: &str = "Emr";

/// The status Amazon EMR answers a launch whose `JobFlowRole` names no instance profile of the
/// account with, which its SDK's diagnostic reports.
const EMR_REFUSAL_STATUS: u16 = 400;

/// The class CloudFormation files a provider's refusal of a malformed declaration under.
const INVALID_REQUEST: &str = "InvalidRequest";

/// Whether the cluster's `JobFlowRole` names an instance profile this account holds.
enum Profile {
    /// It names [`HELD_PROFILE`], which IAM holds: Amazon EMR launches the cluster.
    Held,
    /// It names a profile nothing created anywhere: Amazon EMR refuses the launch.
    Absent,
}

/// One row: the Region the estate is deployed in, the label its names are built from, and what
/// the cluster's `JobFlowRole` names.
struct Row {
    case: &'static str,
    label: &'static str,
    region: &'static str,
    profile: Profile,
}

/// The rows: the estate deployed in three Regions, and refused in two of them.
const ROWS: [Row; 5] = [
    Row {
        case: "the estate in the Region whose buckets report no location constraint",
        label: "use1",
        region: "us-east-1",
        profile: Profile::Held,
    },
    Row {
        case: "the estate in another Region of the same partition",
        label: "usw2",
        region: "us-west-2",
        profile: Profile::Held,
    },
    Row {
        case: "the estate in a Region on another continent",
        label: "euc1",
        region: "eu-central-1",
        profile: Profile::Held,
    },
    Row {
        case: "a cluster naming an instance profile the account does not hold",
        label: "absent-usw2",
        region: "us-west-2",
        profile: Profile::Absent,
    },
    Row {
        case: "the same declaration refused in the Region of the implicit location constraint",
        label: "absent-use1",
        region: "us-east-1",
        profile: Profile::Absent,
    },
];

/// The names one row declares, each carrying the row's label so no two rows read each other's
/// records.
struct Names {
    stack: String,
    bucket: String,
    cluster: String,
    /// The value the row's `JobFlowRole` states.
    job_flow_role: String,
}

impl Names {
    fn of(row: &Row) -> Self {
        Self {
            stack: format!("emr-estate-{}", row.label),
            bucket: format!("emr-estate-logs-{}", row.label),
            cluster: format!("emr-estate-cluster-{}", row.label),
            job_flow_role: match row.profile {
                Profile::Held => HELD_PROFILE.to_string(),
                Profile::Absent => format!("emr-estate-absent-profile-{}", row.label),
            },
        }
    }
}

/// The template one row deploys: the bucket the cluster logs into, and the cluster, which names
/// that bucket through `Fn::Sub` over its `Ref` and so is created after it.
fn template(names: &Names) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "an Amazon EMR cluster logging into the stack's own bucket",
        "Resources": {
            BUCKET_ID: {
                "Type": "AWS::S3::Bucket",
                "Properties": { "BucketName": &names.bucket },
            },
            CLUSTER_ID: {
                "Type": "AWS::EMR::Cluster",
                "DependsOn": [BUCKET_ID],
                "Properties": {
                    "Name": &names.cluster,
                    "ReleaseLabel": RELEASE_LABEL,
                    "JobFlowRole": &names.job_flow_role,
                    "ServiceRole": SERVICE_ROLE,
                    "LogUri": { "Fn::Sub": format!("s3://${{{BUCKET_ID}}}/logs/") },
                    "VisibleToAllUsers": true,
                    "Applications": [{ "Name": "Spark" }, { "Name": "Hive" }],
                    "Instances": {
                        "MasterInstanceGroup": {
                            "Name": "Primary",
                            "InstanceCount": 1,
                            "InstanceType": "m5.xlarge",
                        },
                    },
                },
            },
        },
        "Outputs": { "ClusterId": { "Value": { "Ref": CLUSTER_ID } } },
    })
    .to_string()
}

/// This suite's router: the shared harness's services are not enough, because none of its suites
/// deploys a cluster — so CloudFormation is mounted beside the Amazon S3 that owns the bucket, the
/// IAM that holds the instance profile a launch resolves, and the Amazon EMR that owns the
/// cluster, all on ONE engine exactly as `core/router/src/lib.rs` mounts them.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_emr_elasticmapreduce::EmulatedService::new(engine),
    );
    router
}

/// One Amazon EMR request over that service's own wire, at `region`'s endpoint and signed for
/// that same Region — the counterpart of the harness's one Amazon Data Firehose caller, for the
/// service this suite reads its cluster back through.
async fn emr(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://elasticmapreduce.{region}.amazonaws.com/"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{EMR_TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={AMBIENT_ACCESS_KEY_ID}/20260101/{region}/\
                 elasticmapreduce/aws4_request, SignedHeaders=host;x-amz-target, \
                 Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed Amazon EMR request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered = response.into_body().to_vec();
    (
        status,
        serde_json::from_slice(&answered).unwrap_or(Value::Null),
    )
}

/// Create the EC2 instance profile `name` the way AWS builds one: a role EC2 may assume, the
/// profile, and the role added to it.
async fn create_instance_profile(router: &MultiServiceRouter, name: &str) {
    for (action, members) in [
        (
            "CreateRole",
            vec![
                ("RoleName", name),
                ("AssumeRolePolicyDocument", EC2_TRUST_POLICY),
            ],
        ),
        ("CreateInstanceProfile", vec![("InstanceProfileName", name)]),
        (
            "AddRoleToInstanceProfile",
            vec![("InstanceProfileName", name), ("RoleName", name)],
        ),
    ] {
        let (status, body) = iam(router, action, &members).await;
        assert_eq!(
            status, 200,
            "setup: IAM {action} for {name} must answer 200, got {status} with body {body}"
        );
    }
}

/// Every event `DescribeStackEvents` reports for one stack, as the
/// `(LogicalResourceId, ResourceStatus, ResourceStatusReason)` triples a client reads them as.
///
/// The harness's own reader answers only the events of resources that FAILED
/// ([`crate::harness::reported_failures`]); this suite asserts about a resource that did NOT fail
/// as well, so it reads the same stream through the same XML readers without that filter.
async fn recorded_events(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    stack: &str,
) -> Vec<(String, String, String)> {
    let (status, events) = call_in(
        router,
        region,
        "DescribeStackEvents",
        &[member("StackName", stack)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeStackEvents must answer 200, got {status} with {events}"
    );
    xml_blocks(&events, "member")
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
        .collect()
}

/// Whether `id` has the form of an Amazon EMR job-flow id — `j-` and upper-case alphanumerics,
/// the form that service's own minted ids carry — which is what says the identifier the stack
/// reports for the cluster is EMR's rather than CloudFormation's.
fn is_job_flow_id(id: &str) -> bool {
    id.strip_prefix("j-").is_some_and(|body| {
        !body.is_empty()
            && body
                .chars()
                .all(|character| character.is_ascii_digit() || character.is_ascii_uppercase())
    })
}

/// The whole rule over one row.
async fn the_estate_is_deployed(router: &MultiServiceRouter, row: &Row) {
    let case = row.case;
    let region = row.region;
    let names = Names::of(row);

    let (status, body) = call_in(
        router,
        region,
        "CreateStack",
        &[
            member("StackName", &names.stack),
            member("TemplateBody", &template(&names)),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack in {region} must answer 200, got {status} with {body}"
    );
    let settled = settled_stack_status(case, router, region, &names.stack).await;
    let recorded = recorded_events(router, region, case, &names.stack).await;

    // NEITHER half of the estate may be judged by where a provider's call was addressed: that is
    // an answer about the request rather than about the declaration.
    for (logical_id, _, reason) in &recorded {
        for answer in WRONG_REGION_ANSWERS {
            assert!(
                !reason.contains(answer),
                "case {case:?}: no resource of a stack deployed in {region} may be answered \
                 {answer}, got {reason:?} for {logical_id:?}"
            );
        }
    }

    // The bucket everything else depends on is created in BOTH directions the rows span: a
    // deployment that fails on its cluster still made the bucket first.
    let created: BTreeSet<&str> = recorded
        .iter()
        .filter(|(_, status, _)| status == CREATE_COMPLETE)
        .map(|(logical_id, _, _)| logical_id.as_str())
        .collect();
    assert!(
        created.contains(BUCKET_ID),
        "case {case:?}: the stack's bucket must reach {CREATE_COMPLETE}, got {recorded:?}"
    );

    match row.profile {
        Profile::Held => {
            the_accepted_estate_is_held_by_its_services(router, row, &names, &settled, &recorded)
                .await;
        }
        Profile::Absent => {
            the_refused_cluster_is_the_failed_resource(router, row, &names, &settled, &recorded)
                .await;
        }
    }
}

/// The accepted half: the stack completes and each resource is held by the service that owns it,
/// at the stack's own Region.
async fn the_accepted_estate_is_held_by_its_services(
    router: &MultiServiceRouter,
    row: &Row,
    names: &Names,
    settled: &str,
    recorded: &[(String, String, String)],
) {
    let case = row.case;
    let region = row.region;
    assert_eq!(
        settled, CREATE_COMPLETE,
        "case {case:?}: the estate must deploy, it settled {settled:?} with {recorded:?}"
    );

    // The cluster's identifier is the one Amazon EMR assigned, and that service holds the cluster
    // under it at the stack's Region.
    let cluster_id = physical_resource_id_in(router, case, region, &names.stack, CLUSTER_ID).await;
    assert!(
        is_job_flow_id(&cluster_id),
        "case {case:?}: the cluster's physical id must be the job-flow id Amazon EMR assigned, \
         got {cluster_id:?}"
    );
    let (status, answered) = emr(
        router,
        region,
        "DescribeCluster",
        &json!({ "ClusterId": cluster_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeCluster in {region} must answer 200, got {status} with {answered}"
    );
    let cluster = &answered["Cluster"];
    let declared_log_uri = format!("s3://{}/logs/", names.bucket);
    assert_eq!(
        (
            cluster["Name"].as_str(),
            cluster["ReleaseLabel"].as_str(),
            cluster["LogUri"].as_str(),
        ),
        (
            Some(names.cluster.as_str()),
            Some(RELEASE_LABEL),
            Some(declared_log_uri.as_str()),
        ),
        "case {case:?}: the cluster must carry what the template declared, got {cluster}"
    );
    assert_eq!(
        cluster["ClusterArn"]
            .as_str()
            .and_then(|arn| arn.split(':').nth(3)),
        Some(region),
        "case {case:?}: the cluster's ARN must name the stack's Region, got {cluster}"
    );

    // And the bucket is served at that Region's own endpoint.
    let answer = s3_in(
        router,
        region,
        AMBIENT_ACCESS_KEY_ID,
        "HEAD",
        &format!("/{}", names.bucket),
        b"",
    )
    .await;
    assert_eq!(
        (answer.status, answer.header("x-amz-bucket-region")),
        (200, Some(region.to_string())),
        "case {case:?}: the stack's bucket must be served at {region}, got {} with body {}",
        answer.status,
        answer.body
    );
}

/// The refused half: the resource Amazon EMR refused is the one the stack failed, carrying that
/// service's own sentence, and no cluster was created.
async fn the_refused_cluster_is_the_failed_resource(
    router: &MultiServiceRouter,
    row: &Row,
    names: &Names,
    settled: &str,
    recorded: &[(String, String, String)],
) {
    let case = row.case;
    let region = row.region;
    assert!(
        settled == ROLLBACK_COMPLETE || settled == CREATE_FAILED,
        "case {case:?}: a declaration Amazon EMR refuses must fail the deployment, it settled \
         {settled:?} with {recorded:?}"
    );

    // The failure is the CLUSTER's, and nothing else's: the bucket the cluster depends on was
    // created, so the resource whose property is wrong is the one reported.
    let failed: BTreeSet<&str> = recorded
        .iter()
        .filter(|(_, status, _)| status == CREATE_FAILED)
        .map(|(logical_id, _, _)| logical_id.as_str())
        .collect();
    assert_eq!(
        failed,
        BTreeSet::from([CLUSTER_ID]),
        "case {case:?}: exactly the cluster must be reported as failed, got {recorded:?}"
    );

    // ...and its reason is Amazon EMR's own answer about the value it resolved, naming the profile
    // the declaration stated, wrapped in the envelope CloudFormation reports a provider's answer
    // in and the diagnostic that service's SDK appends.
    let reason = recorded
        .iter()
        .find(|(logical_id, status, _)| logical_id == CLUSTER_ID && status == CREATE_FAILED)
        .map(|(_, _, reason)| reason.clone())
        .unwrap_or_default();
    let (quoted, _token, class) = envelope_parts(case, &reason);
    assert_eq!(
        class, INVALID_REQUEST,
        "case {case:?}: expected the refusal of a malformed declaration, got {reason:?}"
    );
    assert!(
        quoted.starts_with(&format!(
            "Invalid InstanceProfile: {}.",
            names.job_flow_role
        )),
        "case {case:?}: the failed cluster's reason must open with Amazon EMR's own sentence \
         about {:?}, got {quoted:?}",
        names.job_flow_role
    );
    assert_sdk_diagnostic_with_attempts(case, &quoted, EMR_SDK_NAME, EMR_REFUSAL_STATUS);

    // Nothing was created for the refused declaration: Amazon EMR holds no cluster of that name.
    let (status, listed) = emr(router, region, "ListClusters", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListClusters must answer 200, got {status} with {listed}"
    );
    let names_held: Vec<&str> = listed["Clusters"]
        .as_array()
        .map(|clusters| {
            clusters
                .iter()
                .filter_map(|cluster| cluster["Name"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert!(
        !names_held.contains(&names.cluster.as_str()),
        "case {case:?}: no cluster may have been created for a refused launch, got {names_held:?}"
    );
}

#[tokio::test]
async fn a_stacks_emr_estate_is_judged_by_the_owning_services_answer_in_the_stacks_region() {
    let router = router();
    create_instance_profile(&router, HELD_PROFILE).await;
    for row in &ROWS {
        the_estate_is_deployed(&router, row).await;
    }
}
