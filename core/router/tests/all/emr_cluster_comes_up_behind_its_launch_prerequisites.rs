// SPDX-License-Identifier: CC0-1.0

//! A cluster launched behind the prerequisites a real client builds COMES UP, on this
//! emulator's own clock, and what is gated on its being up is served from that point on.
//!
//! THE RULE this suite asserts: `ClusterStatus$State` is "the current state of the cluster"
//! over "a timeline that represents the status of a cluster over the lifetime of the cluster"
//! (`ClusterStatus$Timeline`), so an accepted `RunJobFlow` — which models no client error for a
//! launch it answered a `JobFlowId` for — is observable only through the reads, and those reads
//! must walk the cluster through `com.amazonaws.emr#ClusterState` in order, from `STARTING`,
//! through `BOOTSTRAPPING`, to the state being up means for that launch: `RUNNING` while it has
//! a step in hand and `WAITING` once "the steps have completed", because "if the
//! `JobFlowInstancesConfig` `KeepJobFlowAliveWhenNoSteps` parameter is set to TRUE, the cluster
//! transitions to the `WAITING` state rather than shutting down" (`RunJobFlow` doc). The walk is
//! driven by the service's clock and not by whoever is watching, it never goes backwards, and no
//! phase of it is skipped; a launch that came up carries `Timeline.CreationDateTime` and
//! `Timeline.ReadyDateTime` and reports no `StateChangeReason` at all, and `ListClusters` names
//! the cluster under the very state `DescribeCluster` reports.
//!
//! Why this needs the whole router, and is not the EMR crate's own
//! `tests/all/cluster_provisioning_walk_is_observable.rs` over again: a client does not launch a
//! cluster into an empty account. It builds the prerequisites first, and EVERY one of them is
//! another service's resource that Amazon EMR resolves through the in-process callback once the
//! launch has been accepted — the Amazon VPC subnet the nodes are placed in, the main route table
//! of that VPC carrying a GATEWAY Amazon S3 endpoint, the IAM role Amazon EMR acts under and the
//! instance profile its nodes assume, each carrying the Amazon Web Services managed policy AWS
//! attaches to it. A role that STATES permissions is the authority on what it may do, so a
//! cluster whose launch resolves against roles carrying those documents is the one a real client
//! gets, and it is exactly the shape no single-service suite can launch. What this pins is that
//! none of those resolutions holds the cluster short of being up: it walks to its ready state
//! behind all of them, and the two behaviours gated on that state — the on-cluster application
//! UI's presigned URL and its refusal of a type outside
//! `com.amazonaws.emr#OnClusterAppUIType` — are then served.
//!
//! The rows differ along what the rule generalises over: how the launch STATES its capacity (an
//! explicit `MASTER` instance group, and the uniform `MasterInstanceType`/`InstanceCount` form),
//! and whether it carries a step (none, one that holds the cluster for a while) — which is what
//! decides whether being up is reported as `RUNNING` before it settles.
//!
//! Assembling the whole router costs stack (see `boot_serve.rs`), so it is built — and the
//! requests driven — on a sized thread. Every wait looks again for the CONDITION under a
//! generous deadline; nothing here sleeps for an outcome or asserts on elapsed time.

use std::sync::Arc;
use std::time::{Duration, Instant};

use aws_emulator_router::{build_router, InMemoryEngine};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{element, form_encode};

/// Keep this at or above `boot_serve.rs`'s stack: the same assembly runs here.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The Region every request below is signed for, and the zone the subnet lives in.
const REGION: &str = "us-west-2";
const ZONE: &str = "us-west-2a";

/// The EC2 API version a client sends in an ec2Query body.
const EC2_API_VERSION: &str = "2016-11-15";

/// The IAM API version an awsQuery IAM request carries.
const IAM_API_VERSION: &str = "2010-05-08";

/// The role Amazon EMR acts under and the role its nodes assume through an instance profile,
/// with the Amazon Web Services managed policy AWS attaches to each (Amazon EMR Management
/// Guide, "Configure IAM service roles for Amazon EMR permissions").
const SERVICE_ROLE: &str = "EMR_DefaultRole";
const JOB_FLOW_ROLE: &str = "EMR_EC2_DefaultRole";
const SERVICE_ROLE_POLICY: &str =
    "arn:aws:iam::aws:policy/service-role/AmazonElasticMapReduceRole";
const JOB_FLOW_ROLE_POLICY: &str =
    "arn:aws:iam::aws:policy/service-role/AmazonElasticMapReduceforEC2Role";

/// The gateway endpoint a private subnet reaches Amazon S3 through, named the way
/// `DescribeVpcEndpointServices` reports one for this Region.
const GATEWAY_ENDPOINT_SERVICE: &str = "com.amazonaws.us-west-2.s3";

/// The release every launch names, and the type every collection provisions.
const RELEASE_LABEL: &str = "emr-6.15.0";
const INSTANCE_TYPE: &str = "m5.xlarge";

/// The states of `com.amazonaws.emr#ClusterState` a cluster walks on its way up, in the order
/// it walks them — spelled out here rather than imported from the service crate, so a wrong
/// constant in the implementation cannot make a row below pass.
const WALK: [&str; 4] = ["STARTING", "BOOTSTRAPPING", "RUNNING", "WAITING"];

/// The states of that walk a cluster is still COMING UP in: the phases a client that polls from
/// the instant its launch answered must be able to see.
const COMING_UP: [&str; 2] = ["STARTING", "BOOTSTRAPPING"];

/// One listed value of `com.amazonaws.emr#OnClusterAppUIType` and one outside it, and the
/// sentence Amazon EMR refuses the unlisted one with: fixed text around the request's own
/// value.
const LISTED_APP_UI_TYPE: &str = "ResourceManager";
const UNLISTED_APP_UI_TYPE: &str = "ResourceManagerUI";
const APP_UI_REFUSAL_CODE: &str = "ValidationException";

/// How long a wait for a condition may take before the case fails, and how often it looks
/// again. Generous for a clock this emulator advances in seconds, so a host running the whole
/// workspace at once still reaches it; it times nothing.
const POLL_DEADLINE: Duration = Duration::from_secs(120);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// How long the step of the row that carries one asks its command line to wait. CHOSEN wider
/// than the cadence the walk is watched at, so the `RUNNING` the cluster reports while that step
/// is in hand cannot fall between two reads; the service holds a step's execution to a ceiling
/// of its own, so this bounds nothing of the suite.
const HELD_SECONDS: u32 = 20;

/// Send one request to the service `signing_name` addresses, and answer `(status, body)`.
fn send(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    signing_name: &str,
    target: Option<&str>,
    content_type: &str,
    body: String,
) -> (u16, String) {
    let mut request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{signing_name}.{REGION}.amazonaws.com/"))
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}\
                 /aws4_request, SignedHeaders=host, Signature=deadbeef"
            ),
        )
        .header("content-type", content_type);
    if let Some(target) = target {
        request = request.header("x-amz-target", target);
    }
    let request = request
        .body(bytes::Bytes::from(body))
        .expect("a well-formed request");
    let response = runtime.block_on(router.dispatch(request));
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// One form body: the action, the version and the parameters.
fn form(action: &str, version: &str, params: &[(&str, &str)]) -> String {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    body
}

/// Drive one ec2Query action that must succeed, and answer its body.
fn ec2_ok(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let (status, body) = send(
        router,
        runtime,
        "ec2",
        None,
        "application/x-www-form-urlencoded",
        form(action, EC2_API_VERSION, params),
    );
    assert_eq!(status, 200, "setup: EC2 {action} must succeed, got {body}");
    body
}

/// Drive one IAM action that must succeed.
fn iam_ok(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    action: &str,
    params: &[(&str, &str)],
) {
    let (status, body) = send(
        router,
        runtime,
        "iam",
        None,
        "application/x-www-form-urlencoded",
        form(action, IAM_API_VERSION, params),
    );
    assert_eq!(status, 200, "setup: IAM {action} must succeed, got {body}");
}

/// Drive one EMR operation: `POST /` with `X-Amz-Target` and an awsJson1_1 body.
fn emr(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let (status, text) = send(
        router,
        runtime,
        "elasticmapreduce",
        Some(&format!("ElasticMapReduce.{operation}")),
        "application/x-amz-json-1.1",
        body.to_string(),
    );
    let parsed = if text.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&text).unwrap_or_else(|error| {
            panic!("{operation} answered {status} with a body that is not JSON ({error}): {text}")
        })
    };
    (status, parsed)
}

/// Drive one EMR operation that must answer 200.
fn emr_ok(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, payload) = emr(router, runtime, operation, body);
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must answer 200, got {status} {payload}"
    );
    payload
}

/// The awsJson1_1 error code, without the namespace the envelope may prefix.
fn error_code(payload: &Value) -> String {
    payload
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit(['#', ':'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The error message, whichever casing the envelope carries it under.
fn error_message(payload: &Value) -> String {
    payload
        .get("Message")
        .or_else(|| payload.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// A trust policy admitting `principal` and nothing else, written compactly and with no
/// `&`, `=`, `+` or `%` so it travels in a form body as written.
fn trust_policy(principal: &str) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
         \"Principal\":{{\"Service\":\"{principal}\"}},\"Action\":\"sts:AssumeRole\"}}]}}"
    )
}

/// Seed the prerequisites a client builds before it launches anything, and answer the subnet
/// Amazon EC2 minted for the private network.
fn seed(router: &MultiServiceRouter, runtime: &tokio::runtime::Runtime) -> String {
    let vpc = element(
        &ec2_ok(router, runtime, "CreateVpc", &[("CidrBlock", "10.70.0.0/16")]),
        "vpcId",
    );
    let subnet = element(
        &ec2_ok(
            router,
            runtime,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", "10.70.1.0/24"),
                ("AvailabilityZone", ZONE),
            ],
        ),
        "subnetId",
    );
    // "Your VPC automatically comes with a main route table" (Amazon VPC User Guide), which is
    // the table a private subnet's gateway endpoint route goes into.
    let route_table = element(
        &ec2_ok(
            router,
            runtime,
            "DescribeRouteTables",
            &[("Filter.1.Name", "vpc-id"), ("Filter.1.Value.1", vpc.as_str())],
        ),
        "routeTableId",
    );
    ec2_ok(
        router,
        runtime,
        "CreateVpcEndpoint",
        &[
            ("VpcId", vpc.as_str()),
            ("ServiceName", GATEWAY_ENDPOINT_SERVICE),
            ("VpcEndpointType", "Gateway"),
            ("RouteTableId.1", route_table.as_str()),
        ],
    );

    // The two roles, each carrying the managed policy AWS attaches to it, and the instance
    // profile the cluster's nodes assume.
    for (role, principal, policy) in [
        (
            SERVICE_ROLE,
            "elasticmapreduce.amazonaws.com",
            SERVICE_ROLE_POLICY,
        ),
        (JOB_FLOW_ROLE, "ec2.amazonaws.com", JOB_FLOW_ROLE_POLICY),
    ] {
        iam_ok(
            router,
            runtime,
            "CreateRole",
            &[
                ("RoleName", role),
                ("AssumeRolePolicyDocument", &trust_policy(principal)),
            ],
        );
        iam_ok(
            router,
            runtime,
            "AttachRolePolicy",
            &[("RoleName", role), ("PolicyArn", policy)],
        );
    }
    iam_ok(
        router,
        runtime,
        "CreateInstanceProfile",
        &[("InstanceProfileName", JOB_FLOW_ROLE), ("Path", "/")],
    );
    iam_ok(
        router,
        runtime,
        "AddRoleToInstanceProfile",
        &[
            ("InstanceProfileName", JOB_FLOW_ROLE),
            ("RoleName", JOB_FLOW_ROLE),
        ],
    );

    subnet
}

/// One row: how its launch states its capacity, and whether it carries a step.
struct Row {
    case: &'static str,
    /// The cluster's name, so each row launches its own.
    cluster: &'static str,
    /// Whether the capacity is stated as an explicit `MASTER` instance group; a row that does
    /// not states it the uniform `MasterInstanceType`/`InstanceCount` way.
    instance_groups: bool,
    /// Whether the launch carries a step that holds the cluster for a while.
    carries_step: bool,
}

fn rows() -> [Row; 2] {
    [
        Row {
            case: "a keep-alive launch stating its capacity as an instance group, with no steps",
            cluster: "prerequisites-groups",
            instance_groups: true,
            carries_step: false,
        },
        Row {
            case: "a keep-alive launch stating its capacity the uniform way, carrying one step",
            cluster: "prerequisites-uniform",
            instance_groups: false,
            carries_step: true,
        },
    ]
}

/// The `RunJobFlow` one row sends: a single-primary cluster in the private subnet that stays up
/// once its queue has run.
fn run_job_flow_body(row: &Row, subnet_id: &str) -> Value {
    let instances = if row.instance_groups {
        json!({
            "Ec2SubnetId": subnet_id,
            "KeepJobFlowAliveWhenNoSteps": true,
            "TerminationProtected": false,
            "InstanceGroups": [{
                "Name": "primary",
                "InstanceRole": "MASTER",
                "InstanceType": INSTANCE_TYPE,
                "InstanceCount": 1,
            }],
        })
    } else {
        json!({
            "Ec2SubnetId": subnet_id,
            "KeepJobFlowAliveWhenNoSteps": true,
            "TerminationProtected": false,
            "MasterInstanceType": INSTANCE_TYPE,
            "InstanceCount": 1,
        })
    };
    let steps = if row.carries_step {
        json!([{
            "Name": "holds the cluster",
            "ActionOnFailure": "CONTINUE",
            "HadoopJarStep": {
                "Jar": "command-runner.jar",
                "Args": ["bash", "-c", format!("sleep {HELD_SECONDS}")],
            },
        }])
    } else {
        json!([])
    };
    json!({
        "Name": row.cluster,
        "ReleaseLabel": RELEASE_LABEL,
        "ServiceRole": SERVICE_ROLE,
        "JobFlowRole": JOB_FLOW_ROLE,
        "Applications": [{ "Name": "Hadoop" }],
        "VisibleToAllUsers": true,
        "Steps": steps,
        "Instances": instances,
    })
}

/// The cluster `DescribeCluster` reports for `cluster_id`.
fn describe(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    cluster_id: &str,
) -> Value {
    emr_ok(
        router,
        runtime,
        case,
        "DescribeCluster",
        &json!({ "ClusterId": cluster_id }),
    )["Cluster"]
        .clone()
}

/// The `Status.State` of a described cluster.
fn state(cluster: &Value) -> String {
    cluster["Status"]["State"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Whether every state in `observed` is one of the walk's, in the walk's own order: a cluster
/// that skipped backwards, or reported a state outside `ClusterState`, fails this.
fn walk_is_ordered(observed: &[String]) -> bool {
    let mut reached = 0usize;
    for seen in observed {
        match WALK.iter().position(|known| known == seen) {
            Some(index) if index >= reached => reached = index,
            _ => return false,
        }
    }
    true
}

/// Whether `ListClusters` filtered on `cluster_state` names `cluster_id`.
fn listed_under(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    cluster_state: &str,
    cluster_id: &str,
) -> bool {
    let listed = emr_ok(
        router,
        runtime,
        case,
        "ListClusters",
        &json!({ "ClusterStates": [cluster_state] }),
    );
    listed["Clusters"]
        .as_array()
        .map(|clusters| {
            clusters
                .iter()
                .any(|cluster| cluster["Id"].as_str() == Some(cluster_id))
        })
        .unwrap_or(false)
}

#[test]
fn a_cluster_walks_up_behind_the_prerequisites_a_client_builds() {
    std::thread::Builder::new()
        .name("emr-bring-up-prerequisites".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
            let mut router = build_router(engine);
            router.set_request_authentication(false);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .expect("a current-thread runtime");
            let subnet = seed(&router, &runtime);

            // Every row is launched before any of them is watched, so the spans the clock owes
            // them all run together rather than one row's wait standing in front of the next
            // row's launch.
            let rows = rows();
            let mut cluster_ids: Vec<String> = Vec::new();
            for row in &rows {
                let launched = emr_ok(
                    &router,
                    &runtime,
                    row.case,
                    "RunJobFlow",
                    &run_job_flow_body(row, &subnet),
                );
                let cluster_id = launched["JobFlowId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                assert!(
                    !cluster_id.is_empty(),
                    "case {:?}: the launch must answer a JobFlowId, got {launched}",
                    row.case
                );
                cluster_ids.push(cluster_id);
            }

            // ONE watch over all the rows at once: each pass reads every cluster that has not
            // settled yet and records the state it reports, so the walk of each row is observed
            // at the same cadence rather than one row being watched while the others run on.
            let mut walked: Vec<Vec<String>> = vec![Vec::new(); rows.len()];
            let mut settled: Vec<Option<Value>> = vec![None; rows.len()];
            let deadline = Instant::now() + POLL_DEADLINE;
            loop {
                let mut all_settled = true;
                for (at, (row, cluster_id)) in rows.iter().zip(&cluster_ids).enumerate() {
                    if settled[at].is_some() {
                        continue;
                    }
                    let cluster = describe(&router, &runtime, row.case, cluster_id);
                    let reported = state(&cluster);
                    if walked[at].last() != Some(&reported) {
                        walked[at].push(reported.clone());
                    }
                    // A row carrying a step has settled only once it is resting with that step
                    // out of its hands; a row carrying none settles as soon as it is up.
                    let done = reported == "WAITING"
                        && (!row.carries_step || walked[at].iter().any(|seen| seen == "RUNNING"));
                    if done {
                        settled[at] = Some(cluster);
                    } else {
                        all_settled = false;
                    }
                }
                if all_settled {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "expected every cluster to come up and rest, got walks {walked:?}"
                );
                std::thread::sleep(POLL_INTERVAL);
            }

            for (at, (row, cluster_id)) in rows.iter().zip(&cluster_ids).enumerate() {
                let case = row.case;
                let walk = &walked[at];
                let rested = settled[at]
                    .clone()
                    .unwrap_or_else(|| panic!("case {case:?}: the watch left no settled cluster"));

                // (1) The walk is the modelled one, in order, and the client saw the cluster
                // coming up: no phase fell between two of its reads.
                assert!(
                    walk_is_ordered(walk),
                    "case {case:?}: expected a walk ordered by {WALK:?}, got {walk:?}"
                );
                assert!(
                    walk.iter().any(|seen| COMING_UP.contains(&seen.as_str())),
                    "case {case:?}: expected the client to read the cluster coming up, got {walk:?}"
                );
                assert_eq!(
                    walk.last().map(String::as_str),
                    Some("WAITING"),
                    "case {case:?}: expected the cluster to rest in WAITING, got {walk:?}"
                );

                // (2) A cluster with a step in hand reports being up as RUNNING, and one with
                // none never does: that is what being up means for each launch.
                assert_eq!(
                    walk.iter().any(|seen| seen == "RUNNING"),
                    row.carries_step,
                    "case {case:?}: RUNNING must be reported for exactly as long as the cluster \
                     has a step in hand, got {walk:?}"
                );

                // (3) The cluster that came up carries both instants of its timeline and no
                // state-change reason at all.
                for member in ["CreationDateTime", "ReadyDateTime"] {
                    assert!(
                        !rested["Status"]["Timeline"][member].is_null(),
                        "case {case:?}: expected Timeline.{member} on a cluster that came up, \
                         got {rested}"
                    );
                }
                assert!(
                    rested["Status"]["StateChangeReason"]["Code"].is_null(),
                    "case {case:?}: a cluster that came up records no state-change reason, got \
                     {rested}"
                );

                // (4) ListClusters names it under the state DescribeCluster reports, and under
                // no other state of the walk.
                for candidate in WALK {
                    let named = listed_under(&router, &runtime, case, candidate, cluster_id);
                    assert_eq!(
                        named,
                        candidate == "WAITING",
                        "case {case:?}: ListClusters({candidate}) must name the cluster only \
                         where DescribeCluster agrees, got named={named}"
                    );
                }

                // (5) And what is gated on the cluster being up is served from here: the
                // on-cluster application UI answers an https URL for a listed type, refuses one
                // outside the enum with Amazon EMR's own sentence, and still serves the listed
                // type afterwards.
                for round in 0..2 {
                    let served = emr_ok(
                        &router,
                        &runtime,
                        case,
                        "GetOnClusterAppUIPresignedURL",
                        &json!({
                            "ClusterId": cluster_id,
                            "OnClusterAppUIType": LISTED_APP_UI_TYPE,
                        }),
                    );
                    let url = served["PresignedURL"].as_str().unwrap_or_default();
                    assert!(
                        url.starts_with("https://") && url.len() > "https://".len(),
                        "case {case:?}: round {round} must serve an https PresignedURL, got \
                         {served}"
                    );
                    if round == 0 {
                        let (status, refused) = emr(
                            &router,
                            &runtime,
                            "GetOnClusterAppUIPresignedURL",
                            &json!({
                                "ClusterId": cluster_id,
                                "OnClusterAppUIType": UNLISTED_APP_UI_TYPE,
                            }),
                        );
                        assert_eq!(
                            status, 400,
                            "case {case:?}: an unlisted OnClusterAppUIType must be refused, got \
                             {status} {refused}"
                        );
                        assert_eq!(
                            error_code(&refused),
                            APP_UI_REFUSAL_CODE,
                            "case {case:?}: expected the {APP_UI_REFUSAL_CODE} channel, got \
                             {refused}"
                        );
                        assert_eq!(
                            error_message(&refused),
                            format!("OnClusterAppUIType '{UNLISTED_APP_UI_TYPE}' is not valid."),
                            "case {case:?}: expected Amazon EMR's own sentence, got {refused}"
                        );
                    }
                }
            }
        })
        .expect("spawn the bring-up thread")
        .join()
        .expect("every cluster must come up behind its prerequisites");
}
