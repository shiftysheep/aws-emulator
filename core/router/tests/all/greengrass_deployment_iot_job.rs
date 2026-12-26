// SPDX-License-Identifier: CC0-1.0

//! The IoT JOB a Greengrass V2 deployment is applied by, across the two services that
//! share it.
//!
//! `greengrassv2:CreateDeployment` answers an `iotJobId` and an `iotJobArn` — "the ID
//! of the IoT job that applies the deployment to target devices" — and a client that
//! drives deployments the way AWS does then tracks the rollout through the IoT jobs
//! plane: `iot:DescribeJob` on that id, and the per-device executions under it. The two
//! services are separate crates, so the job one of them MINTS is only resolvable in the
//! other because both reach the one shared jobs store.
//!
//! The rule these rows pin: an identifier an operation hands back addresses a resource
//! that exists in the plane that owns it. So the job a deployment reports is a real job
//! of the IoT jobs plane — `DescribeJob` answers 200 for it, with `job.jobArn` equal to
//! the `iotJobArn` the deployment reported and a non-terminal status while the
//! deployment is `ACTIVE` — a `jobId` nothing minted is that operation's modelled
//! `ResourceNotFoundException` (HTTP 404), and the job's lifecycle follows the
//! deployment's: cancelling the deployment cancels the job that applies it.
//!
//! Only a deployment to a thing GROUP is rolled out by a job at all; a deployment to ONE
//! core device is delivered through that device's managed named shadow and reports no job,
//! which is the sibling suite `all/greengrass_core_device_deployment_shadow.rs`.
//!
//! The same rule runs the other way at the create: a deployment's TARGET is a record of
//! the IoT control plane, so each deployment below is preceded by the thing or thing
//! group it targets being created there — and a target that plane holds nothing under is
//! refused, which is the last row-set in this suite (merged here from the former
//! `all/greengrass_deployment_target_resolution.rs`, whose harness was a second copy of
//! this one's).
//!
//! Rows span what the rule generalises over: a deployment with and without an IoT job
//! configuration, a second revision for one target,
//! and — for a job this plane creates itself — both `targetSelection` values, so a job
//! whose targets have all finished is reported finished exactly when the model says it
//! is finished by them.
//!
//! The job's CONFIGURATION joins the two services the same way: `iotJobConfiguration`
//! "specifies the rollout, timeout, and stop configurations", and those configure the job,
//! so what a deployment sends is what `iot:DescribeJob` reports — including the one member
//! of it the service checks rather than keeps, the in-progress timeout the jobs plane
//! refuses outside its documented interval.
//!
//! Only this configuration — Greengrass V2, the IoT control plane, the IoT Jobs data
//! plane and the IoT data plane mounted on ONE engine, which is what `core/router` ships —
//! makes the join observable at all.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The account every emulated ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";
/// The region every request here is signed for.
const REGION: &str = "us-east-1";

/// The four signing names this suite signs for, which is how the router picks the
/// service that serves each request.
const GREENGRASS: &str = "greengrass";
const IOT: &str = "iot";
const IOT_JOBS_DATA: &str = "iot-jobs-data";
const IOT_DATA: &str = "iotdata";

/// Modelled `JobStatus` values (`IN_PROGRESS`, `CANCELED`, `COMPLETED`,
/// `DELETION_IN_PROGRESS`, `SCHEDULED`).
pub(crate) const JOB_IN_PROGRESS: &str = "IN_PROGRESS";
pub(crate) const JOB_CANCELED: &str = "CANCELED";
const JOB_COMPLETED: &str = "COMPLETED";

/// The `JobExecutionStatus` values these rows name
/// (`smithy_query(query="shape",shape="JobExecutionStatus")`): the one a device that has
/// been handed work and not started it is in, and the one a cancel moves it to.
const EXECUTION_QUEUED: &str = "QUEUED";
const EXECUTION_CANCELED: &str = "CANCELED";

/// The `DeploymentStatus` values these rows name, from the modelled enum
/// (`smithy_query(query="shape",shape="DeploymentStatus")`: `ACTIVE`, `COMPLETED`,
/// `CANCELED`, `FAILED`, `INACTIVE`) — the one a deployment that has just been created
/// carries, the one a cancelled deployment reports, and the one a superseded revision
/// settles in.
pub(crate) const DEPLOYMENT_ACTIVE: &str = "ACTIVE";
pub(crate) const DEPLOYMENT_CANCELED: &str = "CANCELED";
pub(crate) const DEPLOYMENT_INACTIVE: &str = "INACTIVE";

type GreengrassV2 =
    service_com_amazonaws_greengrassv2_greengrassv2::EmulatedService<engine::InMemoryEngine>;
type Iot = service_com_amazonaws_iot_awsiotservice::EmulatedService<engine::InMemoryEngine>;
type IotJobsData =
    service_com_amazonaws_iotjobsdataplane_iotlaserthingjobmanagerexternalservice::EmulatedService<
        engine::InMemoryEngine,
    >;
type IotData =
    service_com_amazonaws_iotdataplane_iotmoonrakerservice::EmulatedService<engine::InMemoryEngine>;

/// One answer, reduced to what the rows assert on.
///
/// This suite OWNS the Greengrass V2 + IoT harness (the router, the deployment calls and
/// the answer readers); the sibling suite
/// `all/greengrass_deployment_supersede_status.rs` drives the same front door through it,
/// so a deployment request is built and read exactly one way across these rows.
#[derive(Debug)]
pub(crate) struct Answer {
    pub(crate) status: u16,
    pub(crate) error_code: String,
    pub(crate) body: Value,
}

impl Answer {
    /// A string member, addressed by JSON pointer so a nested member is one call.
    pub(crate) fn text(&self, pointer: &str) -> String {
        self.body
            .pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    fn list(&self, pointer: &str) -> Vec<String> {
        self.body
            .pointer(pointer)
            .and_then(Value::as_array)
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }

    fn number(&self, pointer: &str) -> Option<i64> {
        self.body.pointer(pointer).and_then(Value::as_i64)
    }

    /// A boolean member, `None` when the answer carries none — so a member that is
    /// missing is never read as `false`.
    pub(crate) fn flag(&self, pointer: &str) -> Option<bool> {
        self.body.pointer(pointer).and_then(Value::as_bool)
    }
}

/// The four services, over ONE shared engine exactly as `router/src/lib.rs` mounts
/// them, so what one service writes is what the next one reads.
pub(crate) struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    pub(crate) fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These tests exercise handler behaviour, not request signing.
        router.set_request_authentication(false);
        router.register_service(GreengrassV2::new(Arc::clone(&engine)));
        router.register_service(Iot::new(Arc::clone(&engine)));
        router.register_service(IotJobsData::new(Arc::clone(&engine)));
        router.register_service(IotData::new(Arc::clone(&engine)));
        Self { router }
    }

    /// Dispatch one request signed for `signing_name`.
    async fn call(&self, signing_name: &str, method: &str, uri: &str, body: Option<Value>) -> Answer {
        let payload = body.map_or_else(Bytes::new, |value| Bytes::from(value.to_string()));
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/{REGION}/{signing_name}/aws4_request, \
             SignedHeaders=host, Signature=0000"
        );
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://localhost:9297{uri}"))
            .header("host", "localhost:9297")
            .header("authorization", authorization)
            .header("content-type", "application/json")
            .body(payload)
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let raw = response.into_body();
        let body: Value = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or(Value::Null)
        };
        let error_code = if error_code.is_empty() {
            body.get("__type")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        } else {
            error_code
        };
        Answer {
            status,
            error_code,
            body,
        }
    }

    pub(crate) async fn create_deployment(&self, request: Value) -> Answer {
        self.call(GREENGRASS, "POST", "/greengrass/v2/deployments", Some(request))
            .await
    }

    pub(crate) async fn get_deployment(&self, deployment_id: &str) -> Answer {
        self.call(
            GREENGRASS,
            "GET",
            &format!("/greengrass/v2/deployments/{deployment_id}"),
            None,
        )
        .await
    }

    /// `ListDeployments` with `query` as its query string — how a client reads the
    /// deployment history of a target rather than one deployment.
    pub(crate) async fn list_deployments(&self, query: &str) -> Answer {
        self.call(
            GREENGRASS,
            "GET",
            &format!("/greengrass/v2/deployments?{query}"),
            None,
        )
        .await
    }

    pub(crate) async fn cancel_deployment(&self, deployment_id: &str) -> Answer {
        self.call(
            GREENGRASS,
            "POST",
            &format!("/greengrass/v2/deployments/{deployment_id}/cancel"),
            None,
        )
        .await
    }

    /// `greengrassv2:DeleteDeployment` — the management feature the jobs plane's refusal
    /// points a caller at.
    async fn delete_deployment(&self, deployment_id: &str) -> Answer {
        self.call(
            GREENGRASS,
            "DELETE",
            &format!("/greengrass/v2/deployments/{deployment_id}"),
            None,
        )
        .await
    }

    /// `iot:DescribeJob` — the job one of the two planes MINTED, read in the plane that owns
    /// jobs. Shared with the sibling suite
    /// `all/greengrass_deployment_supersede_status.rs`, whose rows read the job of a
    /// revision a later one replaced.
    pub(crate) async fn describe_job(&self, job_id: &str) -> Answer {
        self.call(IOT, "GET", &format!("/jobs/{job_id}"), None).await
    }

    /// Read the job again until `member` of its `jobProcessDetails` reports `expected`, and
    /// answer that read.
    ///
    /// A job's counters follow the fan-out that hands each target its execution, which the
    /// create returns before carrying out, so the landing is waited for by looking at the
    /// job again rather than by sleeping a fixed time. The deadline is generous on purpose,
    /// and nothing here asserts how much of it was used.
    async fn describe_job_once_counted(
        &self,
        case: &str,
        job_id: &str,
        member: &str,
        expected: i64,
    ) -> Answer {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        loop {
            let described = self.describe_job(job_id).await;
            if described.number(&format!("/job/jobProcessDetails/{member}")) == Some(expected) {
                return described;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "case {case:?}: expected jobProcessDetails.{member} == {expected} once the \
                 rollout reached the targets, got {:?}",
                described.body
            );
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    }

    /// `iot:DescribeJobExecution` — the work ONE device was handed under a job.
    pub(crate) async fn describe_job_execution(&self, thing_name: &str, job_id: &str) -> Answer {
        self.call(
            IOT,
            "GET",
            &format!("/things/{thing_name}/jobs/{job_id}"),
            None,
        )
        .await
    }

    /// `iot-data:GetThingShadow` — the shadow document a device reads, named or classic.
    pub(crate) async fn get_thing_shadow(&self, thing_name: &str, shadow_name: &str) -> Answer {
        self.call(
            IOT_DATA,
            "GET",
            &format!("/things/{thing_name}/shadow?name={shadow_name}"),
            None,
        )
        .await
    }

    /// `iot:AddThingToThingGroup` — the membership that makes a thing one of the devices a
    /// group-targeted deployment reaches.
    pub(crate) async fn add_thing_to_thing_group(&self, thing_group_name: &str, thing_name: &str) {
        let added = self
            .call(
                IOT,
                "PUT",
                "/thing-groups/addThingToThingGroup",
                Some(json!({
                    "thingGroupName": thing_group_name,
                    "thingName": thing_name,
                })),
            )
            .await;
        assert_eq!(
            added.status, 200,
            "setup: adding {thing_name:?} to {thing_group_name:?} must answer 200, got {} {:?}",
            added.status, added.body
        );
    }

    async fn create_job(&self, job_id: &str, request: Value) -> Answer {
        self.call(IOT, "PUT", &format!("/jobs/{job_id}"), Some(request))
            .await
    }

    /// `iot-jobs-data:UpdateJobExecution` — the device reporting what it made of the
    /// execution it was handed.
    async fn report_execution(&self, thing: &str, job_id: &str, status: &str) -> Answer {
        self.call(
            IOT_JOBS_DATA,
            "POST",
            &format!("/things/{thing}/jobs/{job_id}"),
            Some(json!({ "status": status })),
        )
        .await
    }

    /// Create the IoT thing or thing group `target_arn` names, in the plane that OWNS
    /// that record.
    ///
    /// The prerequisite every deployment has, here as on AWS: `CreateDeployment`
    /// resolves its target against the IoT control plane before it records anything, so
    /// a target that plane holds nothing under is refused. A target an earlier row
    /// already created answers `ResourceAlreadyExistsException`, which is the same
    /// prerequisite met.
    pub(crate) async fn ensure_target(&self, target_arn: &str) {
        let resource = target_arn
            .split_once(":thing")
            .map(|(_, resource)| format!("thing{resource}"))
            .unwrap_or_default();
        let (space, name) = match resource.split_once('/') {
            Some(("thinggroup", name)) => ("/thing-groups", name.to_string()),
            Some(("thing", name)) => ("/things", name.to_string()),
            _ => panic!("setup: {target_arn:?} names no IoT thing or thing group"),
        };
        let created = self
            .call(IOT, "POST", &format!("{space}/{name}"), Some(json!({})))
            .await;
        assert!(
            created.status == 200 || created.error_code == "ResourceAlreadyExistsException",
            "setup: creating the target {target_arn:?} must succeed or report it already \
             exists, got {} {:?}",
            created.status,
            created.body
        );
    }
}

/// The ARN of a thing group, as a deployment names one.
pub(crate) fn thing_group_arn(name: &str) -> String {
    format!("arn:aws:iot:{REGION}:{ACCOUNT}:thinggroup/{name}")
}

/// The ARN of a thing, the other target form a deployment may name.
pub(crate) fn thing_arn(name: &str) -> String {
    format!("arn:aws:iot:{REGION}:{ACCOUNT}:thing/{name}")
}

/// One row: a deployment to create, the whole `iotJobConfiguration` its create sends, and the
/// three configuration structures its IoT job then reports.
///
/// `iotJobConfiguration` "specifies the rollout, timeout, and stop configurations for the
/// deployment configuration", and those configure the JOB that applies the deployment — so
/// each structure a deployment sends is the job's, member for member, as `iot:DescribeJob`
/// reports it. That is the other half of the join these rows drive, so it is a column of this
/// table rather than a test of its own: every router suite links into ONE test binary, and a
/// second `Emulator` walk over the same front door is paid for in that binary's size.
struct DeploymentCase {
    case: &'static str,
    target_arn: String,
    deployment_name: &'static str,
    /// The `iotJobConfiguration` member of the create, or `None` for a create that sends
    /// none.
    configuration: Option<Value>,
    /// `job.jobExecutionsRolloutConfig`, which every job reports — the empty structure for a
    /// job whose creator configured no rollout.
    rollout: Value,
    /// `job.abortConfig`, or `None` for a job that carries no abort criteria: that member has
    /// no empty form.
    abort: Option<Value>,
    /// `job.timeoutConfig`, reported for every job in the same way.
    timeout: Value,
}

/// One `abortConfig` criterion, as a create sends one and a job reports it back.
fn abort_criterion(failure_type: &str, threshold: Value, minimum: i64) -> Value {
    json!({
        "failureType": failure_type,
        "action": "CANCEL",
        "thresholdPercentage": threshold,
        "minNumberOfExecutedThings": minimum,
    })
}

/// RULE: the `iotJobId` / `iotJobArn` a deployment reports address a job that EXISTS in
/// the IoT jobs plane, which answers 200 for it while the deployment is ACTIVE; a
/// `jobId` nothing minted is that operation's modelled 404.
#[tokio::test]
async fn a_deployments_iot_job_is_resolvable_in_the_iot_jobs_plane() {
    let emulator = Emulator::new();

    let cases = vec![
        DeploymentCase {
            case: "a thing-group target, no job configuration",
            target_arn: thing_group_arn("MyGreengrassCoreGroup"),
            deployment_name: "group-deployment",
            configuration: None,
            rollout: json!({}),
            abort: None,
            timeout: json!({}),
        },
        DeploymentCase {
            case: "a thing-group target with an in-progress timeout",
            target_arn: thing_group_arn("TimedGreengrassCoreGroup"),
            deployment_name: "timed-group-deployment",
            configuration: Some(json!({
                "timeoutConfig": { "inProgressTimeoutInMinutes": 10 },
            })),
            rollout: json!({}),
            abort: None,
            timeout: json!({ "inProgressTimeoutInMinutes": 10 }),
        },
        DeploymentCase {
            case: "a second revision for one target",
            target_arn: thing_group_arn("MyGreengrassCoreGroup"),
            deployment_name: "group-deployment-revised",
            configuration: Some(json!({
                "timeoutConfig": { "inProgressTimeoutInMinutes": 1 },
            })),
            rollout: json!({}),
            abort: None,
            timeout: json!({ "inProgressTimeoutInMinutes": 1 }),
        },
        DeploymentCase {
            case: "a rollout ceiling alone",
            target_arn: thing_group_arn("CappedFleet"),
            deployment_name: "capped-rollout",
            configuration: Some(json!({
                "jobExecutionsRolloutConfig": { "maximumPerMinute": 35 },
            })),
            rollout: json!({ "maximumPerMinute": 35 }),
            abort: None,
            timeout: json!({}),
        },
        DeploymentCase {
            case: "a growing rollout rate, grown on notified things, and a ceiling",
            target_arn: thing_group_arn("GrowingFleet"),
            deployment_name: "growing-rollout",
            configuration: Some(json!({
                "jobExecutionsRolloutConfig": {
                    "exponentialRate": {
                        "baseRatePerMinute": 6,
                        "incrementFactor": 1.7,
                        "rateIncreaseCriteria": { "numberOfNotifiedThings": 4 },
                    },
                    "maximumPerMinute": 35,
                },
            })),
            rollout: json!({
                "exponentialRate": {
                    "baseRatePerMinute": 6,
                    "incrementFactor": 1.7,
                    "rateIncreaseCriteria": { "numberOfNotifiedThings": 4 },
                },
                "maximumPerMinute": 35,
            }),
            abort: None,
            timeout: json!({}),
        },
        DeploymentCase {
            case: "a growing rate grown on succeeded things, at the range's bounds",
            target_arn: thing_group_arn("SucceededFleet"),
            deployment_name: "bounded-rollout",
            configuration: Some(json!({
                "jobExecutionsRolloutConfig": {
                    "exponentialRate": {
                        "baseRatePerMinute": 1000,
                        "incrementFactor": 5.0,
                        "rateIncreaseCriteria": { "numberOfSucceededThings": 1 },
                    },
                    "maximumPerMinute": 1000,
                },
            })),
            rollout: json!({
                "exponentialRate": {
                    "baseRatePerMinute": 1000,
                    "incrementFactor": 5.0,
                    "rateIncreaseCriteria": { "numberOfSucceededThings": 1 },
                },
                "maximumPerMinute": 1000,
            }),
            abort: None,
            timeout: json!({}),
        },
        DeploymentCase {
            case: "every structure at once, with several abort criteria",
            target_arn: thing_group_arn("FullyConfiguredFleet"),
            deployment_name: "fully-configured",
            configuration: Some(json!({
                "jobExecutionsRolloutConfig": { "maximumPerMinute": 1 },
                "abortConfig": {
                    "criteriaList": [
                        abort_criterion("REJECTED", json!(0.5), 2),
                        abort_criterion("TIMED_OUT", json!(99.99), 7),
                        abort_criterion("ALL", json!(100.0), 1),
                    ],
                },
                "timeoutConfig": { "inProgressTimeoutInMinutes": 45 },
            })),
            rollout: json!({ "maximumPerMinute": 1 }),
            abort: Some(json!({
                "criteriaList": [
                    abort_criterion("REJECTED", json!(0.5), 2),
                    abort_criterion("TIMED_OUT", json!(99.99), 7),
                    abort_criterion("ALL", json!(100.0), 1),
                ],
            })),
            timeout: json!({ "inProgressTimeoutInMinutes": 45 }),
        },
    ];

    for case in &cases {
        // The deployment's target has to exist in the plane that owns it before the
        // deployment can be created at all.
        emulator.ensure_target(&case.target_arn).await;
        let mut request = json!({
            "targetArn": case.target_arn,
            "deploymentName": case.deployment_name,
            "components": { "com.example.App": { "componentVersion": "1.0.0" } },
        });
        if let Some(configuration) = case.configuration.clone() {
            request["iotJobConfiguration"] = configuration;
        }

        let created = emulator.create_deployment(request).await;
        assert_eq!(
            created.status, 201,
            "case {:?}: CreateDeployment must answer 201, got {} {:?}",
            case.case, created.status, created.body
        );
        let deployment_id = created.text("/deploymentId");
        let iot_job_id = created.text("/iotJobId");
        let iot_job_arn = created.text("/iotJobArn");
        assert!(
            !deployment_id.is_empty() && !iot_job_id.is_empty() && !iot_job_arn.is_empty(),
            "case {:?}: the create reports a deployment id and an IoT job identity, got {:?}",
            case.case,
            created.body
        );
        assert_eq!(
            iot_job_arn,
            format!("arn:aws:iot:{REGION}:{ACCOUNT}:job/{iot_job_id}"),
            "case {:?}: expected the modelled IoTJobARN form, got {iot_job_arn:?}",
            case.case
        );

        // The deployment itself is ACTIVE and reports the same job identity.
        let deployment = emulator.get_deployment(&deployment_id).await;
        assert_eq!(
            (
                deployment.status,
                deployment.text("/deploymentStatus"),
                deployment.text("/targetArn"),
                deployment.text("/iotJobId"),
            ),
            (
                200,
                DEPLOYMENT_ACTIVE.to_string(),
                case.target_arn.clone(),
                iot_job_id.clone(),
            ),
            "case {:?}: expected an ACTIVE deployment of the requested target, got {:?}",
            case.case,
            deployment.body
        );

        // …and the job that applies it is a job of the IoT jobs plane.
        let job = emulator.describe_job(&iot_job_id).await;
        assert_eq!(
            job.status, 200,
            "case {:?}: DescribeJob on the deployment's job must answer 200, got {} {:?}",
            case.case, job.status, job.body
        );
        assert_eq!(
            (job.text("/job/jobId"), job.text("/job/jobArn")),
            (iot_job_id.clone(), iot_job_arn.clone()),
            "case {:?}: expected the job identity the deployment reported, got {:?}",
            case.case,
            job.body
        );
        assert_eq!(
            job.text("/job/status"),
            JOB_IN_PROGRESS,
            "case {:?}: a job applying an ACTIVE deployment is non-terminal, got {:?}",
            case.case,
            job.body
        );
        assert_eq!(
            job.list("/job/targets"),
            vec![case.target_arn.clone()],
            "case {:?}: expected the job to target what the deployment targets, got {:?}",
            case.case,
            job.body
        );
        assert_eq!(
            job.text("/job/targetSelection"),
            "CONTINUOUS",
            "case {:?}: a Greengrass deployment is continuous, so its job is too, got {:?}",
            case.case,
            job.body
        );
        // The job configuration the deployment sent IS the job's, structure for structure.
        assert_eq!(
            (
                job.body.pointer("/job/jobExecutionsRolloutConfig"),
                job.body.pointer("/job/abortConfig"),
                job.body.pointer("/job/timeoutConfig"),
            ),
            (
                Some(&case.rollout),
                case.abort.as_ref(),
                Some(&case.timeout),
            ),
            "case {:?}: expected the job configuration the deployment sent, got {:?}",
            case.case,
            job.body
        );
    }

    // A job id nothing minted: the modelled 404, not a 501 and not a success.
    for job_id in ["00000000-0000-4000-8000-000000000000", "no-such-job"] {
        let missing = emulator.describe_job(job_id).await;
        assert_eq!(
            missing.status, 404,
            "case {job_id:?}: expected 404, got {} {:?}",
            missing.status, missing.body
        );
        assert_eq!(
            missing.error_code, "ResourceNotFoundException",
            "case {job_id:?}: expected ResourceNotFoundException, got {:?}",
            missing.error_code
        );
    }
}

/// RULE: the job's lifecycle follows the deployment's — "cancels the deployment for
/// devices that haven't yet received it" is what cancelling its IoT job does, so the
/// deployment, the job that applies it and the work each device has not yet started all
/// read back cancelled in the planes that own them, while a deployment nobody cancelled is
/// untouched.
#[tokio::test]
async fn cancelling_a_deployment_cancels_the_job_that_applies_it() {
    let emulator = Emulator::new();

    let target_arn = thing_group_arn("CancelledGroup");
    emulator.ensure_target(&target_arn).await;
    emulator
        .ensure_target(&thing_arn("cancelled-group-member"))
        .await;
    emulator
        .add_thing_to_thing_group("CancelledGroup", "cancelled-group-member")
        .await;
    let created = emulator
        .create_deployment(json!({
            "targetArn": target_arn,
            "deploymentName": "to-be-cancelled",
        }))
        .await;
    assert_eq!(
        created.status, 201,
        "CreateDeployment must answer 201, got {} {:?}",
        created.status, created.body
    );
    let deployment_id = created.text("/deploymentId");
    let iot_job_id = created.text("/iotJobId");

    // An untouched TWIN for another group, so what the cancel moves is this deployment's
    // records and not every deployment's.
    let twin_target = thing_group_arn("UntouchedGroup");
    emulator.ensure_target(&twin_target).await;
    emulator
        .ensure_target(&thing_arn("untouched-group-member"))
        .await;
    emulator
        .add_thing_to_thing_group("UntouchedGroup", "untouched-group-member")
        .await;
    let twin = emulator
        .create_deployment(json!({
            "targetArn": twin_target,
            "deploymentName": "left-alone",
        }))
        .await;
    let twin_deployment_id = twin.text("/deploymentId");
    let twin_job_id = twin.text("/iotJobId");

    let before = emulator.describe_job(&iot_job_id).await;
    assert_eq!(
        before.text("/job/status"),
        JOB_IN_PROGRESS,
        "case \"before the cancel\": expected {JOB_IN_PROGRESS}, got {:?}",
        before.body
    );
    let execution_before = emulator
        .describe_job_execution("cancelled-group-member", &iot_job_id)
        .await;
    assert_eq!(
        (
            execution_before.status,
            execution_before.text("/execution/status")
        ),
        (200, EXECUTION_QUEUED.to_string()),
        "case \"before the cancel\": the member's execution is {EXECUTION_QUEUED}, got {} {:?}",
        execution_before.status,
        execution_before.body
    );

    // The job is the DEPLOYMENT's: the jobs plane refuses a caller's mutation of it and
    // names the surface that manages it, leaving the job as it stands. (The whole mutation
    // surface is tabled in the iot crate's own suite `tests/all/managed_job_mutations.rs`;
    // what needs BOTH services is that a deployment is what marks the job as managed.)
    let refused_delete = emulator
        .call(IOT, "DELETE", &format!("/jobs/{iot_job_id}?force=true"), None)
        .await;
    assert_eq!(
        (
            refused_delete.status,
            refused_delete.error_code.starts_with("InvalidRequestException"),
            refused_delete.text("/message"),
        ),
        (
            400,
            true,
            format!(
                "The job {iot_job_id} is fully managed by AWS IoT Greengrass Deployment. \
                 Please retry the operation using management feature provided by AWS IoT \
                 Greengrass Deployment."
            ),
        ),
        "case \"a direct delete of the deployment's job\": expected the managed-job refusal, \
         got {} {:?}",
        refused_delete.status,
        refused_delete.body
    );
    let unmoved = emulator.describe_job(&iot_job_id).await;
    assert_eq!(
        (unmoved.status, unmoved.text("/job/status")),
        (200, JOB_IN_PROGRESS.to_string()),
        "case \"after the refused delete\": expected the job untouched, got {} {:?}",
        unmoved.status,
        unmoved.body
    );

    let cancelled = emulator.cancel_deployment(&deployment_id).await;
    assert_eq!(
        cancelled.status, 200,
        "CancelDeployment must answer 200, got {} {:?}",
        cancelled.status, cancelled.body
    );

    let deployment = emulator.get_deployment(&deployment_id).await;
    assert_eq!(
        deployment.text("/deploymentStatus"),
        DEPLOYMENT_CANCELED,
        "case \"the cancelled deployment\": expected {DEPLOYMENT_CANCELED}, got {:?}",
        deployment.body
    );
    let after = emulator.describe_job(&iot_job_id).await;
    assert_eq!(
        (after.status, after.text("/job/status")),
        (200, JOB_CANCELED.to_string()),
        "case \"the cancelled deployment's job\": expected 200 {JOB_CANCELED}, got {} {:?}",
        after.status,
        after.body
    );
    let execution_after = emulator
        .describe_job_execution("cancelled-group-member", &iot_job_id)
        .await;
    assert_eq!(
        (
            execution_after.status,
            execution_after.text("/execution/status")
        ),
        (200, EXECUTION_CANCELED.to_string()),
        "case \"the cancelled deployment's member execution\": expected 200 \
         {EXECUTION_CANCELED}, got {} {:?}",
        execution_after.status,
        execution_after.body
    );

    // The twin is untouched, in all three records.
    let twin_deployment = emulator.get_deployment(&twin_deployment_id).await;
    let twin_job = emulator.describe_job(&twin_job_id).await;
    let twin_execution = emulator
        .describe_job_execution("untouched-group-member", &twin_job_id)
        .await;
    assert_eq!(
        (
            twin_deployment.text("/deploymentStatus"),
            twin_job.text("/job/status"),
            twin_execution.text("/execution/status"),
        ),
        (
            DEPLOYMENT_ACTIVE.to_string(),
            JOB_IN_PROGRESS.to_string(),
            EXECUTION_QUEUED.to_string(),
        ),
        "case \"the untouched twin\": expected it left as it was, got {:?} / {:?} / {:?}",
        twin_deployment.body,
        twin_job.body,
        twin_execution.body
    );

    // The management feature the jobs plane's refusal points the caller at DOES reach the
    // job: deleting the cancelled deployment deletes the job it was applying and the
    // devices' executions of it, while the twin's job is untouched.
    let removed = emulator.delete_deployment(&deployment_id).await;
    assert_eq!(
        removed.status, 204,
        "DeleteDeployment must answer 204, got {} {:?}",
        removed.status, removed.body
    );
    let job_gone = emulator.describe_job(&iot_job_id).await;
    let execution_gone = emulator
        .describe_job_execution("cancelled-group-member", &iot_job_id)
        .await;
    let twin_still_there = emulator.describe_job(&twin_job_id).await;
    assert_eq!(
        (
            job_gone.status,
            job_gone.error_code.as_str(),
            execution_gone.status,
            twin_still_there.status,
        ),
        (404, "ResourceNotFoundException", 404, 200),
        "case \"after the deployment was deleted\": expected its job and executions gone and \
         the twin's job kept, got {:?} / {:?} / {:?}",
        job_gone.body,
        execution_gone.body,
        twin_still_there.body
    );
}

/// RULE: a job's progress is counted from its executions, so a SNAPSHOT job — one that
/// "will be complete after all those things specified as targets have completed the
/// job" — reads back COMPLETED once its targets have, while a CONTINUOUS one, which
/// "will continue to run", does not.
#[tokio::test]
async fn a_jobs_progress_is_counted_from_the_executions_its_devices_report() {
    let emulator = Emulator::new();

    // (case, job id, targetSelection the create sends, the status after the device
    // reports SUCCEEDED)
    let rows: [(&str, &str, Option<&str>, &str); 3] = [
        (
            "a snapshot job every target finished",
            "snapshot-job",
            Some("SNAPSHOT"),
            JOB_COMPLETED,
        ),
        (
            "a continuous job keeps running",
            "continuous-job",
            Some("CONTINUOUS"),
            JOB_IN_PROGRESS,
        ),
        (
            // A create that names no selection creates the snapshot job that selection
            // defaults to, so its one target finishing completes it.
            "a job whose create named no selection",
            "unselected-job",
            None,
            JOB_COMPLETED,
        ),
    ];

    for (case, job_id, target_selection, expected_after) in rows {
        let thing = format!("device-for-{job_id}");
        // A job targets a DEVICE of this account, so the thing is registered first.
        emulator.ensure_target(&thing_arn(&thing)).await;
        let mut request = json!({
            "targets": [thing_arn(&thing)],
            "document": r#"{"operation":"reboot"}"#,
        });
        if let Some(selection) = target_selection {
            request["targetSelection"] = json!(selection);
        }
        let created = emulator.create_job(job_id, request).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateJob must answer 200, got {} {:?}",
            created.status, created.body
        );

        // The job's counters report the targets its rollout has REACHED, as of the read:
        // the fan-out that hands each target its execution proceeds after the create
        // answered, so the one target is counted once it has got there.
        let queued = emulator
            .describe_job_once_counted(case, job_id, "numberOfQueuedThings", 1)
            .await;
        assert_eq!(
            (
                queued.text("/job/status"),
                queued.number("/job/jobProcessDetails/numberOfQueuedThings"),
            ),
            (JOB_IN_PROGRESS.to_string(), Some(1)),
            "case {case:?}: a fresh job is rolling out to its one target, got {:?}",
            queued.body
        );

        // The DEVICE reports the execution finished, through the Jobs data plane.
        let reported = emulator.report_execution(&thing, job_id, "SUCCEEDED").await;
        assert_eq!(
            reported.status, 200,
            "case {case:?}: UpdateJobExecution must answer 200, got {} {:?}",
            reported.status, reported.body
        );

        let after = emulator.describe_job(job_id).await;
        assert_eq!(
            after.text("/job/status"),
            expected_after,
            "case {case:?}: expected {expected_after}, got {:?}",
            after.body
        );
        assert_eq!(
            (
                after.number("/job/jobProcessDetails/numberOfSucceededThings"),
                after.number("/job/jobProcessDetails/numberOfQueuedThings"),
                after.list("/job/jobProcessDetails/processingTargets"),
            ),
            // Each counter is "the number of things" in one status, so the status the
            // device left is counted as the zero things now in it.
            (Some(1), Some(0), Vec::new()),
            "case {case:?}: the counts follow the executions, got {:?}",
            after.body
        );
        assert_eq!(
            after.body.pointer("/job/completedAt").is_some(),
            expected_after == JOB_COMPLETED,
            "case {case:?}: completedAt is reported exactly for a completed job, got {:?}",
            after.body
        );
    }
}

/// The sentence `CreateDeployment` answers for a target the IoT control plane holds nothing
/// under, written here as the literal AWS answers rather than read from the implementation,
/// so a wording that drifts away from it fails this suite.
const TARGET_NOT_FOUND_MESSAGE: &str = "Invalid Input: Target not found";

/// RULE: a deployment is recorded only for a target the plane that OWNS that record answers
/// for — a `targetArn` naming a thing or thing group the IoT control plane holds is
/// accepted (201) and reads back in that target's history, one it holds nothing under is
/// refused 400 `ValidationException` with the fixed sentence and records nothing, and the
/// identical call follows that plane's records: refused before the target is created,
/// served after, refused again once it is deleted. A subdeployment's `parentTargetArn`
/// names a target the same way, so it is resolved the same way.
///
/// The rows span what the rule generalises over: both target forms, the parent member, and
/// a target that exists against one that does not.
#[tokio::test]
async fn a_deployment_is_recorded_only_for_a_target_iot_holds() {
    let emulator = Emulator::new();

    // Each row's target is created in IoT first, in the form that row names.
    for existing in [
        thing_arn("RegisteredCore"),
        thing_group_arn("RegisteredFleet"),
        thing_group_arn("RegisteredParent"),
    ] {
        emulator.ensure_target(&existing).await;
    }

    // (case, the request, whether IoT holds the target it names)
    let rows = vec![
        (
            "a thing IoT holds",
            json!({ "targetArn": thing_arn("RegisteredCore") }),
            true,
        ),
        (
            "a thing group IoT holds",
            json!({ "targetArn": thing_group_arn("RegisteredFleet") }),
            true,
        ),
        (
            "a subdeployment whose parent IoT holds",
            json!({
                "targetArn": thing_group_arn("RegisteredFleet"),
                "parentTargetArn": thing_group_arn("RegisteredParent"),
            }),
            true,
        ),
        (
            "a thing IoT holds nothing under",
            json!({ "targetArn": thing_arn("NeverCreatedCore") }),
            false,
        ),
        (
            "a thing group IoT holds nothing under",
            json!({ "targetArn": thing_group_arn("NeverCreatedFleet") }),
            false,
        ),
        (
            "a subdeployment whose parent IoT holds nothing under",
            json!({
                "targetArn": thing_group_arn("RegisteredFleet"),
                "parentTargetArn": thing_group_arn("NeverCreatedParent"),
            }),
            false,
        ),
    ];

    for (case, request, target_exists) in rows {
        let target_arn = request
            .pointer("/targetArn")
            .and_then(Value::as_str)
            .expect("every row names a target")
            .to_string();
        let query = format!("targetArn={}", target_arn.replace(':', "%3A"));
        let before = emulator.list_deployments(&query).await.list("/deployments");
        let created = emulator.create_deployment(request).await;

        if target_exists {
            assert_eq!(
                created.status, 201,
                "case {case:?}: CreateDeployment must answer 201, got {} {:?}",
                created.status, created.body
            );
            let deployment_id = created.text("/deploymentId");
            let stored = emulator.get_deployment(&deployment_id).await;
            assert_eq!(
                (stored.status, stored.text("/targetArn")),
                (200, target_arn.clone()),
                "case {case:?}: the deployment must read back for the target it names, got \
                 {} {:?}",
                stored.status,
                stored.body
            );
            let history = emulator.list_deployments(&query).await;
            assert!(
                history
                    .body
                    .pointer("/deployments")
                    .and_then(Value::as_array)
                    .is_some_and(|entries| entries.iter().any(|entry| {
                        entry.pointer("/deploymentId").and_then(Value::as_str)
                            == Some(deployment_id.as_str())
                    })),
                "case {case:?}: the created deployment must be in its target's history, got \
                 {:?}",
                history.body
            );
        } else {
            assert_eq!(
                (
                    created.status,
                    created.error_code.as_str(),
                    created.text("/message"),
                ),
                (
                    400,
                    "ValidationException",
                    TARGET_NOT_FOUND_MESSAGE.to_string(),
                ),
                "case {case:?}: expected the fixed refusal AWS answers, got {} {:?}",
                created.status,
                created.body
            );
            assert_eq!(
                emulator.list_deployments(&query).await.list("/deployments"),
                before,
                "case {case:?}: a refused create must record no deployment"
            );
        }
    }

    // The resolution reads that plane's records rather than remembering what it once
    // answered: the identical call is refused before the target exists, served once it is
    // created, and refused again once it is deleted.
    let late = thing_arn("LateCore");
    let request = json!({ "targetArn": late, "deploymentName": "same-request" });
    let refused = emulator.create_deployment(request.clone()).await;
    assert_eq!(
        (refused.status, refused.text("/message")),
        (400, TARGET_NOT_FOUND_MESSAGE.to_string()),
        "case \"before the target exists\": expected the fixed refusal, got {} {:?}",
        refused.status,
        refused.body
    );
    emulator.ensure_target(&late).await;
    let served = emulator.create_deployment(request.clone()).await;
    assert_eq!(
        (served.status, served.text("/deploymentId").is_empty()),
        (201, false),
        "case \"once the target exists\": the identical call must be served with a \
         deploymentId, got {} {:?}",
        served.status,
        served.body
    );
    let gone = emulator
        .call(IOT, "DELETE", "/things/LateCore", None)
        .await;
    assert_eq!(
        gone.status, 200,
        "deleting the thing must answer 200, got {} {:?}",
        gone.status, gone.body
    );
    let refused_again = emulator.create_deployment(request).await;
    assert_eq!(
        (refused_again.status, refused_again.text("/message")),
        (400, TARGET_NOT_FOUND_MESSAGE.to_string()),
        "case \"a deleted thing\": expected the fixed refusal, got {} {:?}",
        refused_again.status,
        refused_again.body
    );
}



