// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the TRANSITION a job's lifecycle account describes.
//!
//! The rules under test:
//!
//! * a job's `lifecycleStatus` and `lifecycleStatusMessage` describe the LAST transition the
//!   job underwent. An update applied to the job's tasks is such a transition, whenever it
//!   lands: the job reports `UPDATE_SUCCEEDED` and states the status the update asked for with
//!   the three tallies of its own tasks — updated, failed to update, skipped — and a move the
//!   clock still owed the job (its creation converging) no longer rewrites that account;
//! * a job's `taskRunStatus` is what its tasks have settled to, so a job whose tasks an update
//!   moved reports what they now carry rather than the status its create asked them to start
//!   in, and a task an update has already moved keeps what that update left it in;
//! * every reader of a job projects the one stored account, so `GetJob`, `ListJobs` and
//!   `BatchGetJob` report the same `lifecycleStatusMessage` for one job.
//!
//! The rows of the first table differ along what those rules generalise over: whether the
//! update lands while the job's creation is still converging or after it has, which call
//! carries the update, how many tasks the job holds and the status the update asks for.
//!
//! The boundary of the first rule is the second test: a transition the service itself makes
//! AFTER the update — the placement of work no fleet can run — is the later transition, so
//! the job then describes that one instead.
//!
//! The harness (`Emulator`) is the one the other suites drive the service with, so these
//! tests go through routing, deserialization, constraint validation, the handler and
//! serialization, exactly as the router does in production.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::farm_queue_job::{
    assert_update_recorded, caller, string_at, tasks_updated_message, Emulator,
};
use crate::service_made_updates::SERVICE_PRINCIPAL;

/// How long a test waits for a move the clock owes a job before it gives up.
///
/// Generous on purpose: every wait here polls for the CONDITION and returns as soon as it
/// holds, so this bounds only a run in which the emulator never gets there.
const CONDITION_DEADLINE: Duration = Duration::from_secs(90);

/// How long a poll loop waits between looks.
const POLL_PAUSE: Duration = Duration::from_millis(20);

/// An Open Job Description job template whose one step runs `tasks` tasks.
///
/// The parameter space is declared as the list of values the step runs over, which is one of
/// the forms an Open Job Description `INT` range takes, so the step holds one task per element
/// of that list; a step declaring no parameter space at all holds a single task.
fn template(name: &str, tasks: i64) -> String {
    let mut step = json!({
        "name": "Render",
        "script": {"actions": {"onRun": {"command": "echo"}}},
    });
    if tasks > 1 {
        let range: Vec<i64> = (1..=tasks).collect();
        if let Some(step) = step.as_object_mut() {
            step.insert(
                "parameterSpace".to_string(),
                json!({
                    "taskParameterDefinitions": [
                        {"name": "Frame", "type": "INT", "range": range},
                    ],
                }),
            );
        }
    }
    json!({
        "specificationVersion": "jobtemplate-2023-09",
        "name": name,
        "steps": [step],
    })
    .to_string()
}

/// A farm and a queue NO fleet is associated with, and the calls these tests make about the
/// jobs of that queue.
///
/// No fleet is associated with the queue on purpose: the service's own placement of such a
/// job's work is the later transition the second test is about, and the first test's rows are
/// exactly the jobs that placement leaves alone.
struct Fixture {
    emulator: Emulator,
    farm_id: String,
    queue_id: String,
}

impl Fixture {
    async fn new(name: &str) -> Self {
        let emulator = Emulator::new();
        let farm_id = emulator.farm(name).await;
        let queue_id = emulator.queue(&farm_id, name).await;
        Self {
            emulator,
            farm_id,
            queue_id,
        }
    }

    fn jobs_path(&self) -> String {
        format!(
            "/2023-10-12/farms/{}/queues/{}/jobs",
            self.farm_id, self.queue_id
        )
    }

    fn job_path(&self, job_id: &str) -> String {
        format!("{}/{job_id}", self.jobs_path())
    }

    /// Create a job whose one step runs `tasks` tasks and return its id.
    async fn job(&self, case: &str, tasks: i64) -> String {
        let (status, created) = self
            .emulator
            .post(
                &self.jobs_path(),
                json!({
                    "template": template(case, tasks),
                    "templateType": "JSON",
                    "priority": 50,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateJob to answer 200, got {status} with {created}"
        );
        string_at(&created, "jobId")
    }

    /// `GetJob`, which must succeed.
    async fn read_job(&self, case: &str, job_id: &str) -> Value {
        let (status, job) = self.emulator.get(&self.job_path(job_id)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetJob to answer 200, got {status} with {job}"
        );
        job
    }

    /// Poll `GetJob` until `wanted` holds for the job, and answer the read it held on.
    ///
    /// The moves a created job makes are owed by the clock, so this waits for the CONDITION
    /// rather than for a span: it looks again until the job is there or the deadline passes.
    async fn job_until(
        &self,
        case: &str,
        job_id: &str,
        what: &str,
        wanted: impl Fn(&Value) -> bool,
    ) -> Value {
        let deadline = Instant::now() + CONDITION_DEADLINE;
        loop {
            let job = self.read_job(case, job_id).await;
            if wanted(&job) {
                return job;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected {what} within the deadline, last read {job}"
            );
            tokio::time::sleep(POLL_PAUSE).await;
        }
    }

    /// The step summaries of a successful `ListSteps`.
    async fn list_steps(&self, case: &str, job_id: &str) -> Vec<Value> {
        let (status, body) = self
            .emulator
            .get(&format!("{}/steps", self.job_path(job_id)))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListSteps to answer 200, got {status} with {body}"
        );
        body["steps"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a steps list in {body}"))
            .clone()
    }

    /// The task summaries of a successful `ListTasks` for `step_id`.
    async fn list_tasks(&self, case: &str, job_id: &str, step_id: &str) -> Vec<Value> {
        let (status, body) = self
            .emulator
            .get(&format!("{}/steps/{step_id}/tasks", self.job_path(job_id)))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListTasks to answer 200, got {status} with {body}"
        );
        body["tasks"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a tasks list in {body}"))
            .clone()
    }

    /// The job as each implemented reader of a job reports it: `GetJob`, the entry `ListJobs`
    /// reports for it, and the item `BatchGetJob` reports for it.
    ///
    /// A job's account is stored once, so a rule about it holds for every reader: each case
    /// asserts against all three.
    async fn read_three_ways(&self, case: &str, job_id: &str) -> Vec<(&'static str, Value)> {
        let single = self.read_job(case, job_id).await;

        let (status, listed) = self.emulator.get(&self.jobs_path()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListJobs to answer 200, got {status} with {listed}"
        );
        let summary = listed
            .get("jobs")
            .and_then(Value::as_array)
            .and_then(|jobs| {
                jobs.iter()
                    .find(|job| job.get("jobId").and_then(Value::as_str) == Some(job_id))
                    .cloned()
            })
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected ListJobs to report {job_id}: {listed}")
            });

        let (status, batch) = self
            .emulator
            .post(
                "/2023-10-12/batch-get-job",
                json!({
                    "identifiers": [{
                        "farmId": self.farm_id,
                        "queueId": self.queue_id,
                        "jobId": job_id,
                    }],
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected BatchGetJob to answer 200, got {status} with {batch}"
        );
        let item = batch
            .get("jobs")
            .and_then(Value::as_array)
            .and_then(|jobs| jobs.first().cloned())
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected BatchGetJob to report {job_id}: {batch}")
            });

        vec![
            ("GetJob", single),
            ("ListJobs", summary),
            ("BatchGetJob", item),
        ]
    }
}

/// Which call carries the update of a job's tasks, and how many of them it addresses.
#[derive(Debug, Clone, Copy)]
enum Update {
    /// `BatchUpdateTask`, addressing every task of the job's step.
    BatchOfEveryTask,
    /// `UpdateTask`, addressing the first task of the job's step.
    OneTask,
    /// `UpdateStep`, addressing every task of the step at once.
    WholeStep,
}

/// Whether the update lands while the job's creation is still converging or after it has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum When {
    /// Straight after `CreateJob`, while the job is still being assembled.
    WhileCreating,
    /// Once the job reports the status its creation settles it to.
    OnceCreated,
}

/// Ask for `target` through `update`, which must be served, and answer how many of the job's
/// tasks the update found it could move.
///
/// A task already carrying the asked-for status has nothing to move and one nothing can ever
/// run cannot be moved into a run, so the tasks the update moves are read off `ListTasks`
/// before it is asked for — which is what the tally the job then reports counts.
async fn ask_for(
    fixture: &Fixture,
    case: &str,
    job_id: &str,
    update: Update,
    target: &str,
) -> (usize, usize) {
    let steps = fixture.list_steps(case, job_id).await;
    let step = steps
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected the declared step, got {steps:?}"));
    let step_id = string_at(step, "stepId");
    let tasks = fixture.list_tasks(case, job_id, &step_id).await;
    let addressed: Vec<&Value> = match update {
        Update::BatchOfEveryTask | Update::WholeStep => tasks.iter().collect(),
        Update::OneTask => tasks.first().into_iter().collect(),
    };
    let movable = addressed
        .iter()
        .filter(|task| {
            let status = task.get("runStatus").and_then(Value::as_str).unwrap_or("");
            status != target && status != "NOT_COMPATIBLE"
        })
        .count();

    let (method, path, body) = match update {
        Update::BatchOfEveryTask => {
            let entries: Vec<Value> = tasks
                .iter()
                .map(|task| {
                    json!({
                        "farmId": fixture.farm_id,
                        "queueId": fixture.queue_id,
                        "jobId": job_id,
                        "stepId": step_id,
                        "taskId": string_at(task, "taskId"),
                        "targetRunStatus": target,
                    })
                })
                .collect();
            (
                "PATCH",
                "/2023-10-12/batch-update-task".to_string(),
                json!({"tasks": entries}),
            )
        }
        Update::OneTask => {
            let task_id = string_at(
                tasks.first().unwrap_or_else(|| {
                    panic!("case {case:?}: expected a task of {step_id}, got {tasks:?}")
                }),
                "taskId",
            );
            (
                "PATCH",
                format!("{}/steps/{step_id}/tasks/{task_id}", fixture.job_path(job_id)),
                json!({"targetRunStatus": target}),
            )
        }
        Update::WholeStep => (
            "PATCH",
            format!("{}/steps/{step_id}", fixture.job_path(job_id)),
            json!({"targetTaskRunStatus": target}),
        ),
    };
    let (status, answer) = fixture.emulator.call(method, &path, Some(body), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the update to answer 200, got {status} with {answer}"
    );
    (movable, tasks.len().saturating_sub(movable))
}

/// One row of the first table: the case, when the update lands, which call carries it, how
/// many tasks the job holds, and the status it asks for.
type Row = (&'static str, When, Update, i64, &'static str);

#[tokio::test]
async fn a_job_describes_the_update_made_to_its_tasks_whenever_it_lands() {
    let fixture = Fixture::new("task update account").await;

    // The rows differ along what the rule generalises over: when the update lands relative to
    // the move the job's creation still owes, which call carries it, how many tasks the job
    // holds and the status the update asks for. Each row's update addresses EVERY task of the
    // job, so the job is no longer waiting to be scheduled afterwards and nothing further is
    // owed it — the partial case is the second test.
    let rows: [Row; 6] = [
        (
            "a batch cancel of the one task, while the job is still being created",
            When::WhileCreating,
            Update::BatchOfEveryTask,
            1,
            "CANCELED",
        ),
        (
            "a batch cancel of both tasks, while the job is still being created",
            When::WhileCreating,
            Update::BatchOfEveryTask,
            2,
            "CANCELED",
        ),
        (
            "the one task suspended, while the job is still being created",
            When::WhileCreating,
            Update::OneTask,
            1,
            "SUSPENDED",
        ),
        (
            "the whole step suspended, while the job is still being created",
            When::WhileCreating,
            Update::WholeStep,
            3,
            "SUSPENDED",
        ),
        (
            "a batch cancel of both tasks, once the job has been created",
            When::OnceCreated,
            Update::BatchOfEveryTask,
            2,
            "CANCELED",
        ),
        (
            "the whole step canceled, once the job has been created",
            When::OnceCreated,
            Update::WholeStep,
            2,
            "CANCELED",
        ),
    ];

    // Each row that updates the job while it is still being created does so straight after its
    // own create, so the create and the update it races are one after the other.
    let mut subjects = Vec::new();
    for (case, when, update, tasks, target) in rows {
        let job_id = fixture.job(case, tasks).await;
        let tally = if when == When::WhileCreating {
            let before = fixture.read_job(case, &job_id).await;
            assert_eq!(
                before.get("lifecycleStatus").and_then(Value::as_str),
                Some("CREATE_IN_PROGRESS"),
                "case {case:?}: expected the job to still be being created when the update is \
                 asked for, got {before}"
            );
            Some(ask_for(&fixture, case, &job_id, update, target).await)
        } else {
            None
        };
        subjects.push((case, when, update, tasks, target, job_id, tally));
    }

    // The jobs whose update lands once they have been created wait for the creation to
    // converge first — the CONDITION, not a span — and are updated then.
    for (case, when, update, _, target, job_id, tally) in &mut subjects {
        if *when == When::OnceCreated {
            fixture
                .job_until(case, job_id, "the created job to converge", |job| {
                    job.get("lifecycleStatus").and_then(Value::as_str) != Some("CREATE_IN_PROGRESS")
                })
                .await;
            *tally = Some(ask_for(&fixture, case, job_id, *update, target).await);
        }
    }

    for (case, _, _, tasks, target, job_id, tally) in &subjects {
        let (updated, skipped) = tally
            .unwrap_or_else(|| panic!("case {case:?}: the row was never asked for a status"));
        let expected = tasks_updated_message(target, updated as i64, skipped as i64);
        let reports = fixture.read_three_ways(case, job_id).await;
        for (reader, job) in &reports {
            // The job describes the update, whichever reader projects it.
            assert_eq!(
                job.get("lifecycleStatusMessage").and_then(Value::as_str),
                Some(expected.as_str()),
                "case {case:?}: expected {reader} to report {expected:?}, got {job}"
            );
            assert_eq!(
                job.get("lifecycleStatus").and_then(Value::as_str),
                Some("UPDATE_SUCCEEDED"),
                "case {case:?}: expected {reader} to report the update as applied, got {job}"
            );
            // The update moved every task of the job, so what the job reports is what they
            // carry — never the status the create asked them to start in.
            assert_eq!(
                job.get("taskRunStatus").and_then(Value::as_str),
                Some(*target),
                "case {case:?}: expected {reader} to report the run status the job's tasks \
                 were moved to, got {job}"
            );
            // The call asked for the status, so the call's principal is what the job names.
            assert_update_recorded(case, "the job", job, &caller());
        }
        // Every task of the job carries what the update left it in.
        let steps = fixture.list_steps(case, job_id).await;
        let step_id = string_at(&steps[0], "stepId");
        let listed = fixture.list_tasks(case, job_id, &step_id).await;
        assert_eq!(
            listed.len() as i64,
            *tasks,
            "case {case:?}: expected the job to hold {tasks} task(s), got {listed:?}"
        );
        for task in &listed {
            assert_eq!(
                task.get("runStatus").and_then(Value::as_str),
                Some(*target),
                "case {case:?}: expected the task to carry what the update left it in, got \
                 {task}"
            );
        }
    }

    // Reading a settled job does not change what the next reader sees.
    for (case, _, _, _, _, job_id, _) in &subjects {
        let first = fixture.read_three_ways(case, job_id).await;
        let second = fixture.read_three_ways(case, job_id).await;
        for ((reader, first), (_, second)) in first.iter().zip(second.iter()) {
            assert_eq!(
                first, second,
                "case {case:?}: two {reader} reads of one job disagreed: {first} then {second}"
            );
        }
    }
}

#[tokio::test]
async fn a_job_the_service_places_after_an_update_describes_the_placement_instead() {
    let fixture = Fixture::new("placed after an update").await;

    // The boundary of the rule: the account a job carries is the LAST transition it underwent,
    // so an update that leaves part of the job's work still waiting for a worker is followed by
    // the service's own placement of that work, and the job then describes the placement. The
    // rows differ along how many tasks the job holds, and therefore along how much of its work
    // the update leaves waiting.
    let rows: [(&str, Update, i64, &str); 2] = [
        ("one task of two suspended", Update::OneTask, 2, "SUSPENDED"),
        (
            "one task of three suspended",
            Update::OneTask,
            3,
            "SUSPENDED",
        ),
    ];

    let mut subjects = Vec::new();
    for (case, update, tasks, target) in rows {
        let job_id = fixture.job(case, tasks).await;
        ask_for(&fixture, case, &job_id, update, target).await;
        subjects.push((case, tasks, job_id));
    }

    for (case, tasks, job_id) in &subjects {
        // Nothing a fleet can run is associated with the queue, so the placement the clock
        // owes the job settles every task of it on the status nothing can pick up.
        fixture
            .job_until(case, job_id, "the job to be placed", |job| {
                job.get("taskRunStatus").and_then(Value::as_str) == Some("NOT_COMPATIBLE")
            })
            .await;
        // Work nothing can ever run is work that will never run, so the placement cancels it,
        // and the job describes THAT cancellation: none of its tasks moved into a run by it,
        // and every one of them skipped.
        let expected = tasks_updated_message("CANCELED", 0, *tasks);
        for (reader, job) in &fixture.read_three_ways(case, job_id).await {
            assert_eq!(
                job.get("lifecycleStatusMessage").and_then(Value::as_str),
                Some(expected.as_str()),
                "case {case:?}: expected {reader} to report the placement as {expected:?}, got \
                 {job}"
            );
            // No call asked for the placement, so the service itself is what the job names.
            assert_update_recorded(case, "the job", job, SERVICE_PRINCIPAL);
        }
    }
}
