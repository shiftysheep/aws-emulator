// SPDX-License-Identifier: CC0-1.0

//! When a SNAPSHOT job is COMPLETED, including the one whose targets name no device at all.
//!
//! The rule under test: `Job$targetSelection` documents a SNAPSHOT job as one that "will be
//! complete after all those things specified as targets have completed the job", so such a
//! job is COMPLETED once NONE of its executions is still pending — and a job that has no
//! execution at all, which is a job whose target group holds no member, satisfies that of
//! every one of no things: it completes on its own once its own rollout is finished with,
//! stamping `completedAt`, reporting `isConcurrent` false and agreeing with its `ListJobs`
//! summary on every member the two shapes share. A CONTINUOUS job "will continue to run", so
//! it reaches no such point, and a snapshot job a device still owes work keeps the status its
//! creator recorded.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! request signed for the `iot` signing name — so what is asserted is what an AWS SDK client
//! would see.
//!
//! The rows differ along what the rule generalises over: the `targetSelection` the job rolls
//! out under and how many devices its target group holds. Nothing here asserts on elapsed
//! time or sleeps for a fixed wait: the completion is waited for by reading the job again
//! until it reports it, under a deadline generous enough that a loaded host answers within
//! it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "eu-west-1";

/// How long a case waits for a job to report its completion before failing. Generous on
/// purpose: it bounds a wait on a CONDITION the service's own rollout reaches, so a loaded
/// host still answers within it, and no case asserts how much of it was used.
const COMPLETION_DEADLINE: Duration = Duration::from_secs(60);

/// How long a case waits before reading the job again while it is still rolling out.
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// The status a job that is finished with reports.
const JOB_STATUS_COMPLETED: &str = "COMPLETED";

/// The status a job its creator scheduled reports until it is finished with.
const JOB_STATUS_IN_PROGRESS: &str = "IN_PROGRESS";

/// The members `Job` and `JobSummary` share, which a reader of one and a reader of the other
/// cannot disagree about (`smithy_query(query="shape",shape="JobSummary")`:
/// `jobArn`, `jobId`, `thingGroupId`, `targetSelection`, `status`, `createdAt`,
/// `lastUpdatedAt`, `completedAt`, `isConcurrent` — `thingGroupId` is the summary's own, so
/// it is not one of the shared ones).
const SHARED_MEMBERS: [&str; 8] = [
    "jobArn",
    "jobId",
    "targetSelection",
    "status",
    "createdAt",
    "lastUpdatedAt",
    "completedAt",
    "isConcurrent",
];

/// One emulator: a router with this service mounted on its own engine.
struct Emulator {
    router: MultiServiceRouter,
}

/// One answered request, as a client reads it.
struct Reply {
    status: u16,
    body: Value,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    async fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Reply {
        let payload = body.map_or_else(Bytes::new, |value| Bytes::from(value.to_string()));
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://iot.{REGION}.amazonaws.com{path}"))
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/iot/aws4_request, \
                     SignedHeaders=host, Signature=0123456789abcdef"
                ),
            )
            .body(payload)
            .expect("the request builds");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply { status, body }
    }

    /// `CreateThingGroup`, answering the group's ARN — which is what a job targets it by.
    async fn create_thing_group(&self, case: &str, group_name: &str) -> String {
        let created = self
            .call(
                "POST",
                &format!("/thing-groups/{group_name}"),
                Some(&json!({})),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateThingGroup({group_name}) answered {} with {}",
            created.status, created.body
        );
        created.body["thingGroupArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no thingGroupArn in {}", created.body))
            .to_string()
    }

    /// `CreateThing` followed by `AddThingToThingGroup`: one member of the target group.
    async fn add_member(&self, case: &str, group_name: &str, thing_name: &str) {
        let created = self
            .call("POST", &format!("/things/{thing_name}"), Some(&json!({})))
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateThing({thing_name}) answered {} with {}",
            created.status, created.body
        );
        let added = self
            .call(
                "PUT",
                "/thing-groups/addThingToThingGroup",
                Some(&json!({"thingGroupName": group_name, "thingName": thing_name})),
            )
            .await;
        assert_eq!(
            added.status, 200,
            "case {case:?}: AddThingToThingGroup({thing_name}) answered {} with {}",
            added.status, added.body
        );
    }

    /// `CreateJob` targeting one thing group, under the `targetSelection` the row names.
    async fn create_job(&self, case: &str, job_id: &str, target: &str, selection: Option<&str>) {
        let mut request = json!({
            "targets": [target],
            "document": r#"{"operation":"reboot"}"#,
        });
        if let Some(selection) = selection {
            request["targetSelection"] = json!(selection);
        }
        let created = self
            .call("PUT", &format!("/jobs/{job_id}"), Some(&request))
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateJob({job_id}) answered {} with {}",
            created.status, created.body
        );
    }

    /// `DescribeJob`: the `job` it reports.
    async fn describe_job(&self, case: &str, job_id: &str) -> Value {
        let described = self.call("GET", &format!("/jobs/{job_id}"), None).await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: DescribeJob({job_id}) answered {} with {}",
            described.status, described.body
        );
        described.body["job"].clone()
    }

    /// `ListJobs`: the summary of `job_id`, out of the page the listing answers.
    async fn job_summary(&self, case: &str, job_id: &str) -> Value {
        let listed = self.call("GET", "/jobs", None).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: ListJobs answered {} with {}",
            listed.status, listed.body
        );
        listed.body["jobs"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no jobs in {}", listed.body))
            .iter()
            .find(|summary| summary["jobId"] == json!(job_id))
            .unwrap_or_else(|| panic!("case {case:?}: no summary of {job_id} in {}", listed.body))
            .clone()
    }

    /// Read the job again until it reports `status` and counts `queued` of its target group's
    /// devices as owing the work, and answer that reading.
    ///
    /// Both halves are the job's OWN state, never the clock: a job reports `IN_PROGRESS` as
    /// soon as it is rolling out, and the executions it rolls out to the devices of its target
    /// group are counted as they are created, so a host that lands that rollout a moment after
    /// the status is looked at again rather than failed.
    async fn poll_until_status(
        &self,
        case: &str,
        job_id: &str,
        status: &str,
        queued: usize,
    ) -> Value {
        let deadline = Instant::now() + COMPLETION_DEADLINE;
        loop {
            let job = self.describe_job(case, job_id).await;
            let counted = job["jobProcessDetails"]["numberOfQueuedThings"].as_i64();
            if job["status"] == json!(status) && counted == Some(queued as i64) {
                return job;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected {job_id} to report {status} with {queued} device(s) \
                 queued, got {job}"
            );
            tokio::time::sleep(LOOK_AGAIN).await;
        }
    }
}

/// One job, and what its target group holds.
struct Row {
    case: &'static str,
    job_id: &'static str,
    group_name: &'static str,
    /// How many devices the target group holds.
    members: usize,
    /// The `targetSelection` the create names, where it names one.
    selection: Option<&'static str>,
    /// The status the job has to reach, and stay in.
    status: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a snapshot job over a thing group with no member",
            job_id: "snapshot-over-nobody",
            group_name: "fleet-empty",
            members: 0,
            selection: Some("SNAPSHOT"),
            status: JOB_STATUS_COMPLETED,
        },
        Row {
            case: "a continuous job over the same empty group",
            job_id: "continuous-over-nobody",
            group_name: "fleet-empty-continuous",
            members: 0,
            selection: Some("CONTINUOUS"),
            status: JOB_STATUS_IN_PROGRESS,
        },
        Row {
            case: "a snapshot job over a group whose one device still owes the work",
            job_id: "snapshot-over-one",
            group_name: "fleet-one",
            members: 1,
            selection: Some("SNAPSHOT"),
            status: JOB_STATUS_IN_PROGRESS,
        },
        Row {
            case: "a snapshot job over a group whose two devices still owe the work",
            job_id: "snapshot-over-two",
            group_name: "fleet-two",
            members: 2,
            selection: Some("SNAPSHOT"),
            status: JOB_STATUS_IN_PROGRESS,
        },
    ]
}

/// A snapshot job whose target group holds no device completes by itself, and the listing's
/// summary of it agrees with `DescribeJob` member by member; a continuous job and a snapshot
/// job a device still owes work do not complete.
#[tokio::test]
async fn a_snapshot_job_with_no_execution_completes_and_its_summary_agrees() {
    let emulator = Emulator::new();
    let rows = rows();

    // Every job is created FIRST, so the rows that must not complete have had at least as
    // long to do so as the row that must — the one the case then waits on.
    for row in &rows {
        let target = emulator.create_thing_group(row.case, row.group_name).await;
        for index in 0..row.members {
            emulator
                .add_member(row.case, row.group_name, &format!("{}-{index}", row.job_id))
                .await;
        }
        emulator
            .create_job(row.case, row.job_id, &target, row.selection)
            .await;
    }

    for row in &rows {
        let case = row.case;
        let job = emulator
            .poll_until_status(case, row.job_id, row.status, row.members)
            .await;
        let completed = row.status == JOB_STATUS_COMPLETED;

        // `Job$completedAt` is "the time, in seconds since the epoch, when the job was
        // completed", so only a job that IS completed carries one — and never before it was
        // created.
        let created_at = job["createdAt"]
            .as_f64()
            .unwrap_or_else(|| panic!("case {case:?}: no createdAt in {job}"));
        if completed {
            let completed_at = job["completedAt"]
                .as_f64()
                .unwrap_or_else(|| panic!("case {case:?}: no completedAt in {job}"));
            assert!(
                completed_at >= created_at,
                "case {case:?}: expected completedAt >= createdAt, got {completed_at} and \
                 {created_at}"
            );
        } else {
            assert_eq!(
                job["completedAt"],
                Value::Null,
                "case {case:?}: expected no completedAt while the job is not completed, got \
                 {job}"
            );
        }

        // `Job$isConcurrent` is "true when a job is rolling out new job executions or
        // canceling previously created executions, otherwise false": the completed job is
        // rolling nothing out any more.
        assert_eq!(
            job["isConcurrent"],
            json!(!completed),
            "case {case:?}: expected isConcurrent {}, got {job}",
            !completed
        );

        // A job no execution was created for counts its targets in no bucket, and the one
        // whose devices still owe the work counts each of them as queued.
        let queued = job["jobProcessDetails"]["numberOfQueuedThings"].as_i64();
        assert_eq!(
            queued,
            Some(row.members as i64),
            "case {case:?}: expected numberOfQueuedThings {}, got {queued:?} in {}",
            row.members,
            job["jobProcessDetails"]
        );

        // The listing's summary of the same job agrees with the reader of it on every member
        // the two shapes share.
        let summary = emulator.job_summary(case, row.job_id).await;
        for member in SHARED_MEMBERS {
            assert_eq!(
                summary.get(member).cloned().unwrap_or(Value::Null),
                job.get(member).cloned().unwrap_or(Value::Null),
                "case {case:?}: expected the ListJobs summary to agree on {member}, got \
                 {summary} against {job}"
            );
        }
    }
}
