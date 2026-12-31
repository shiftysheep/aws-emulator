// SPDX-License-Identifier: CC0-1.0

//! The task resource of this service's store.
//!
//! A task is the asynchronous import an agent context runs: it is started PENDING,
//! runs, writes what it imported as change sets, and ends in a terminal status. The
//! statuses and the change sets are the emulator's own STATE — each transition is
//! recorded as a due INSTANT when the call that starts it is served, and materialised
//! once the clock has passed it, so no request ever waits and a caller reading
//! straight after the start still sees the transient status.
//!
//! The derivations (the id, the ARN, the reported input summary, the statistics every
//! read computes) live beside the record rather than in one operation's file, because
//! `StartTask`, `GetTask` and `CancelTask` all report the same projection of it.

use std::time::SystemTime;

use super::*;
use crate::ops::types::{
    AccessControlConfig, ChangeSetReference, ImportDataDictionaryTaskSummary,
    ImportOntologyTaskSummary, ImportVerifiedQueriesTaskSummary, InputDocument,
    OntologyReferenceSummary, TaskDocument, TaskInputConfiguration,
    TaskInputConfigurationSummary, TaskOutput, TaskStatistics, TaskSummary,
};

/// The prefix of a `TaskId`, as the model's own examples write one
/// (`task-7c1b9e4d2a6f8c0e3b5d7f9a1c3e5b7d`).
pub const TASK_ID_PREFIX: &str = "task-";

/// The ARN resource segment a task is published under — `TaskArn`'s pattern is
/// `…:agent-context/<agentContextId>/task/<taskId>`.
pub const TASK_ARN_RESOURCE: &str = "task";

/// The ARN resource type an ontology is published under — `OntologyArn`'s pattern is
/// `…:ontology/<ontologyId>`.
pub const ONTOLOGY_ARN_RESOURCE: &str = "ontology";

/// `TaskStatus`: "The task hasn't started."
pub const TASK_STATUS_PENDING: &str = "PENDING";

/// `TaskStatus`: "The task is running."
pub const TASK_STATUS_IN_PROGRESS: &str = "IN_PROGRESS";

/// `TaskStatus`: "The task finished. This status is final."
pub const TASK_STATUS_COMPLETED: &str = "COMPLETED";

/// `TaskStatus`: "The task failed. This status is final."
pub const TASK_STATUS_FAILED: &str = "FAILED";

/// `TaskStatus`: "The task was canceled. This status is final."
pub const TASK_STATUS_CANCELLED: &str = "CANCELLED";

/// `TaskStatus`: "You called `CancelTask`, and the task hasn't stopped yet."
pub const TASK_STATUS_CANCELLING: &str = "CANCELLING";

/// `TaskStatusReasonCode`: "The agent context was deleted, or was not yet available,
/// while the task ran."
pub const TASK_REASON_GRAPH_NOT_ACTIVE: &str = "GRAPH_NOT_ACTIVE";

/// `TaskType`, set by the `inputConfiguration` member the task was started with.
pub const TASK_TYPE_IMPORT_DATA_DICTIONARY: &str = "IMPORT_DATA_DICTIONARY";

/// `TaskType` for `importVerifiedQueries`.
pub const TASK_TYPE_IMPORT_VERIFIED_QUERIES: &str = "IMPORT_VERIFIED_QUERIES";

/// `TaskType` for `importOntology`.
pub const TASK_TYPE_IMPORT_ONTOLOGY: &str = "IMPORT_ONTOLOGY";

/// The `Activity` a change set written by a data-dictionary import carries:
/// "`IMPORT_DATA_DICTIONARY_TASK` - An `IMPORT_DATA_DICTIONARY` task wrote the
/// content."
pub const ACTIVITY_IMPORT_DATA_DICTIONARY_TASK: &str = "IMPORT_DATA_DICTIONARY_TASK";

/// The `Activity` a change set written by a verified-queries import carries:
/// "`IMPORT_VERIFIED_QUERIES_TASK` - An `IMPORT_VERIFIED_QUERIES` task wrote the
/// content."
///
/// `IMPORT_DATA_DICTIONARY_TASK`'s own doc adds that "Change sets from earlier
/// `IMPORT_VERIFIED_QUERIES` tasks can also carry this value", which is about change
/// sets earlier task runs left behind rather than the value a task writes now.
pub const ACTIVITY_IMPORT_VERIFIED_QUERIES_TASK: &str = "IMPORT_VERIFIED_QUERIES_TASK";

/// The `Activity` a change set written by an ontology import carries:
/// "An ontology was imported by an `IMPORT_ONTOLOGY` task."
pub const ACTIVITY_IMPORT_ONTOLOGY_TASK: &str = "IMPORT_ONTOLOGY_TASK";

/// How many tasks one agent context holds before `StartTask` refuses.
///
/// The emulator's OWN ceiling rather than a claim about any account's quota, for the
/// same reason as [`MAX_AGENT_CONTEXTS`]: it is what stops a caller looping on
/// `StartTask` from growing the store until the process runs out of memory.
pub const MAX_TASKS_PER_AGENT_CONTEXT: usize = 1_000;

/// The `quotaCode` a task-count refusal names, so a caller can look the quota up.
pub const TASKS_QUOTA_CODE: &str = "TasksPerAgentContext";

/// The page size a task listing uses when the request names no `maxResults`.
///
/// `ListTasks`' own `maxResults` doc: "The maximum number of tasks to return in one
/// page, from 1–100. The service can return fewer. Defaults to 20."
pub const DEFAULT_TASKS_MAX_RESULTS: i32 = 20;

/// The sequence a task page cursor names, so a cursor minted for one collection
/// cannot be replayed against another.
const TASK_PAGE_TOKEN_PREFIX: &str = "tasks:";

/// The one `accessControlConfig` entry AWS Context supports on a task, from the
/// member's own doc: "AWS Context supports only one entry: ALLOW with principalId *".
pub const TASK_ACCESS_CONTROL_PRINCIPAL: &str = "*";

/// `AccessEffect`'s value for the entry that grants access.
pub const ACCESS_EFFECT_ALLOW: &str = "ALLOW";

/// A stored task: everything `StartTask` persisted, which every read of the resource
/// projects.
#[derive(Debug, Clone)]
pub struct StoredTask {
    pub id: String,
    pub arn: String,
    /// The agent context the task imports into, by its `agentContextId`.
    pub agent_context_id: String,
    pub description: Option<String>,
    pub status: String,
    /// `statusReasonCode`, "Present only when status is FAILED".
    pub status_reason_code: Option<String>,
    /// `statusMessage`, "The reason the task failed."
    pub status_message: Option<String>,
    /// The input as the wire reports it: "Each document is returned as its name,
    /// size, and content type, not its content". The content a document carried is
    /// `@sensitive` and no read reports it, so the store does not hold it.
    pub input_summary: TaskInputConfigurationSummary,
    /// How many input documents the task has analysed, which is none until it runs.
    pub analyzed_documents: i64,
    /// The change sets the task wrote, in creation order — the `outputs` a finished
    /// task reports.
    pub change_set_ids: Vec<String>,
    pub created_at: SystemTime,
    pub updated_at: SystemTime,
    /// When a PENDING task is due to start running, or `None` once it has started or
    /// ended. Recorded as an instant rather than waited for.
    pub starts_at: Option<SystemTime>,
    /// When a running task is due to finish — the instant its change sets are
    /// applied — or `None` while it is not running.
    pub finishes_at: Option<SystemTime>,
    /// When a CANCELLING task's work is due to have stopped — the instant it
    /// becomes CANCELLED — or `None` while no cancel is in flight. Recorded by the
    /// cancel rather than waited for, like every other transition here.
    pub cancels_at: Option<SystemTime>,
    /// Position in this store's insertion order, so a listing pages deterministically.
    pub seq: u64,
}

impl StoredTask {
    /// The `TaskType` the task carries: "It is set by the `inputConfiguration` member
    /// that the task was started with."
    pub fn task_type(&self) -> &'static str {
        match &self.input_summary {
            TaskInputConfigurationSummary::importDataDictionary(_) => {
                TASK_TYPE_IMPORT_DATA_DICTIONARY
            }
            TaskInputConfigurationSummary::importVerifiedQueries(_) => {
                TASK_TYPE_IMPORT_VERIFIED_QUERIES
            }
            TaskInputConfigurationSummary::importOntology(_) => TASK_TYPE_IMPORT_ONTOLOGY,
        }
    }

    /// The `Activity` the change sets this task writes carry: the one each task type
    /// names, since `generatedBy` is "The activity that generated the change set."
    pub fn change_set_activity(&self) -> &'static str {
        match &self.input_summary {
            TaskInputConfigurationSummary::importDataDictionary(_) => {
                ACTIVITY_IMPORT_DATA_DICTIONARY_TASK
            }
            TaskInputConfigurationSummary::importVerifiedQueries(_) => {
                ACTIVITY_IMPORT_VERIFIED_QUERIES_TASK
            }
            TaskInputConfigurationSummary::importOntology(_) => ACTIVITY_IMPORT_ONTOLOGY_TASK,
        }
    }

    /// How many input documents the task was started with —
    /// `numberOfDocumentsAnalyzed` counts these once the task has analysed them. An
    /// ontology import carries none: it imports ontologies, not documents.
    pub fn document_count(&self) -> i64 {
        let documents = match &self.input_summary {
            TaskInputConfigurationSummary::importDataDictionary(summary) => {
                summary.documents.len()
            }
            TaskInputConfigurationSummary::importVerifiedQueries(summary) => {
                summary.documents.len()
            }
            TaskInputConfigurationSummary::importOntology(_) => 0,
        };
        i64::try_from(documents).unwrap_or(i64::MAX)
    }

    /// How many things the task imports — one change set each, since a change set is
    /// how a write reaches the agent context and each document or ontology is one
    /// write.
    pub fn imported_item_count(&self) -> usize {
        match &self.input_summary {
            TaskInputConfigurationSummary::importDataDictionary(summary) => {
                summary.documents.len()
            }
            TaskInputConfigurationSummary::importVerifiedQueries(summary) => {
                summary.documents.len()
            }
            TaskInputConfigurationSummary::importOntology(summary) => summary.ontologies.len(),
        }
    }

    /// Whether the task has stopped: the three statuses `TaskStatus` calls final.
    pub fn is_terminal(&self) -> bool {
        matches!(
            self.status.as_str(),
            TASK_STATUS_COMPLETED | TASK_STATUS_FAILED | TASK_STATUS_CANCELLED
        )
    }

    /// Start running: the task analyses its documents and writes `change_set_ids`,
    /// and is due to finish once those change sets are applied.
    pub fn begin_running(&mut self, change_set_ids: Vec<String>, at: SystemTime) {
        self.status = TASK_STATUS_IN_PROGRESS.to_string();
        self.analyzed_documents = self.document_count();
        self.change_set_ids = change_set_ids;
        self.starts_at = None;
        self.finishes_at = Some(at + CHANGE_SET_APPLIES_AFTER);
        self.updated_at = at;
    }

    /// Finish: the status `TaskStatus` describes as "The task finished."
    pub fn complete(&mut self, at: SystemTime) {
        self.status = TASK_STATUS_COMPLETED.to_string();
        self.finishes_at = None;
        self.updated_at = at;
    }

    /// Stop with a failure, which `statusReasonCode` and `statusMessage` report.
    pub fn fail(&mut self, reason_code: &str, message: String, at: SystemTime) {
        self.status = TASK_STATUS_FAILED.to_string();
        self.status_reason_code = Some(reason_code.to_string());
        self.status_message = Some(message);
        self.starts_at = None;
        self.finishes_at = None;
        self.cancels_at = None;
        self.updated_at = at;
    }

    /// Begin stopping: "The task moves to CANCELLING, and then to CANCELLED when it
    /// stops."
    ///
    /// The work the task has not done yet is dropped — it neither starts nor
    /// finishes on its own any more — while "AWS Context keeps the change sets that
    /// the task already created", so `change_set_ids` is left as it stands and goes
    /// on being applied.
    pub fn begin_cancelling(&mut self, at: SystemTime) {
        self.status = TASK_STATUS_CANCELLING.to_string();
        self.starts_at = None;
        self.finishes_at = None;
        self.cancels_at = Some(at + STATUS_SETTLE_AFTER);
        self.updated_at = write_instant(at, self.updated_at);
    }

    /// The work has stopped: the status `TaskStatus` describes as "The task was
    /// canceled. This status is final."
    pub fn cancel(&mut self, at: SystemTime) {
        self.status = TASK_STATUS_CANCELLED.to_string();
        self.cancels_at = None;
        self.updated_at = at;
    }
}

/// Why a task cannot be cancelled, as the two modelled errors `CancelTask` declares
/// for it.
///
/// The calling operation lifts each into its own error channel, so the transition
/// table itself stays beside the record it is about.
#[derive(Debug)]
pub enum TaskCancelRejection {
    /// The request names an agent context or a task this account does not hold
    /// (HTTP 404).
    NotFound(ResourceNotFoundException),
    /// The task has already stopped in a status a cancel cannot move (HTTP 409).
    Terminal(ConflictException),
}

/// One task as a read reports it.
///
/// `StartTask`, `GetTask` and `CancelTask` each generate their OWN output struct from
/// the model, and the model gives all three the same thirteen members — so the
/// projection is computed once into this shape and instantiated with the shape the
/// calling operation answers in ([`crate::task_output`]), rather than copied where the
/// copies could drift.
#[derive(Debug, Clone)]
pub struct ReportedTask {
    pub id: String,
    pub arn: String,
    pub agent_context_id: String,
    pub r#type: String,
    pub status: String,
    pub description: Option<String>,
    pub created_at: SystemTime,
    pub updated_at: SystemTime,
    pub status_reason_code: Option<String>,
    pub status_message: Option<String>,
    pub statistics: TaskStatistics,
    pub input_configuration: TaskInputConfigurationSummary,
    pub outputs: Option<Vec<TaskOutput>>,
}

impl ComAmazonawsContextContextState {
    /// Mint a `taskId` no stored task holds.
    pub fn mint_task_id(&self) -> String {
        loop {
            let candidate = format!("{TASK_ID_PREFIX}{}", fresh_hex32());
            if !self.tasks.contains_key(&candidate) {
                return candidate;
            }
        }
    }

    /// Materialise every task transition the clock has already made due, and every
    /// change-set application with them.
    ///
    /// Each transition was owed at the instant the call that started it recorded,
    /// whether or not anybody called afterwards — so a read that walks them reports
    /// the store's own state rather than a change the caller caused.
    pub fn settle_tasks(&mut self, now: SystemTime) {
        let starting: Vec<String> = self
            .tasks
            .values()
            .filter(|task| task.starts_at.is_some_and(|due| now >= due))
            .map(|task| task.id.clone())
            .collect();
        for id in starting {
            self.run_task(&id, now);
        }
        // A task finishes when what it wrote has been applied, so the change sets it
        // depends on are settled before it is.
        self.settle_change_sets(now);
        let finishing: Vec<String> = self
            .tasks
            .values()
            .filter(|task| task.finishes_at.is_some_and(|due| now >= due))
            .map(|task| task.id.clone())
            .collect();
        for id in finishing {
            self.finish_task(&id);
        }
        // "The task moves to CANCELLING, and then to CANCELLED when it stops": the
        // instant its work stops was recorded when the cancel was served.
        let stopping: Vec<String> = self
            .tasks
            .values()
            .filter(|task| task.cancels_at.is_some_and(|due| now >= due))
            .map(|task| task.id.clone())
            .collect();
        for id in stopping {
            if let Some(task) = self.tasks.get_mut(&id) {
                let due = task.cancels_at.unwrap_or(now);
                task.cancel(due);
            }
        }
    }

    /// The PENDING -> IN_PROGRESS transition of one task, at the instant it fell due:
    /// the task writes one change set per thing it imports, or fails when the agent
    /// context it imports into is not there to receive them.
    fn run_task(&mut self, task_id: &str, now: SystemTime) {
        let Some(task) = self.tasks.get(task_id) else {
            return;
        };
        let due = task.starts_at.unwrap_or(now);
        let agent_context_id = task.agent_context_id.clone();
        let items = task.imported_item_count();
        let activity = task.change_set_activity();

        // "`GRAPH_NOT_ACTIVE` - The agent context was deleted, or was not yet
        // available, while the task ran." The agent context is read as it stood at
        // the instant the task started, which is what the task ran against; asking
        // the question leaves the record itself for its own reader to settle.
        let available = self
            .agent_contexts
            .get(&agent_context_id)
            .is_some_and(|context| context.is_active_at(due));
        if !available {
            if let Some(task) = self.tasks.get_mut(task_id) {
                task.fail(
                    TASK_REASON_GRAPH_NOT_ACTIVE,
                    format!(
                        "Agent context {agent_context_id} was deleted, or was not yet \
                         available, while the task ran."
                    ),
                    due,
                );
            }
            return;
        }

        let mut written = Vec::with_capacity(items);
        for _ in 0..items {
            let id = self.mint_change_set_id();
            let seq = self.next_seq();
            self.change_sets.insert(
                id.clone(),
                StoredChangeSet::drafted(&id, &agent_context_id, activity, due, seq),
            );
            written.push(id);
        }
        if let Some(task) = self.tasks.get_mut(task_id) {
            task.begin_running(written, due);
        }
    }

    /// The IN_PROGRESS -> COMPLETED transition of one task, which is owed once every
    /// change set it wrote has been applied.
    fn finish_task(&mut self, task_id: &str) {
        let Some(task) = self.tasks.get(task_id) else {
            return;
        };
        let Some(due) = task.finishes_at else {
            return;
        };
        let applied = task
            .change_set_ids
            .iter()
            .all(|id| self.change_sets.get(id).is_some_and(StoredChangeSet::is_published));
        if !applied {
            return;
        }
        if let Some(task) = self.tasks.get_mut(task_id) {
            task.complete(due);
        }
    }

    /// The stored task `task_id` names under the agent context `identifier`
    /// addresses, as a read reports it — or `None` when this account holds no such
    /// task, which includes a task whose agent context is gone.
    ///
    /// Every transition the clock owes is materialised first, so one walk both
    /// reports and settles the store.
    pub fn settled_task(
        &mut self,
        identifier: &str,
        task_id: &str,
        now: SystemTime,
    ) -> Option<ReportedTask> {
        self.settle_tasks(now);
        let agent_context_id = self.settled_agent_context(identifier, now)?.id.clone();
        let task = self
            .tasks
            .get(task_id)
            .filter(|task| task.agent_context_id == agent_context_id)?;
        Some(self.reported_task(task))
    }

    /// The stored task `task_id` names under the agent context `identifier`
    /// addresses, after a cancel has been applied to it, as the cancel reports it.
    ///
    /// The transition table is the operation's own documentation: a task that is
    /// PENDING or IN_PROGRESS moves to CANCELLING and then to CANCELLED when it
    /// stops, a CANCELLED or CANCELLING task is returned unchanged — "unless the
    /// task's work has already stopped", which the settle below has already
    /// materialised — and a task that has already stopped COMPLETED or FAILED
    /// refuses the cancel with the modelled 409, leaving the record untouched.
    pub fn cancelled_task(
        &mut self,
        identifier: &str,
        task_id: &str,
        now: SystemTime,
    ) -> Result<ReportedTask, TaskCancelRejection> {
        self.settle_tasks(now);
        // The resource this request addresses is the TASK, so a miss is refused about
        // the task the request named, whether the store misses the task itself or the
        // agent context it would be held under: an agent context this account does not
        // hold holds no task either.
        let agent_context_id = self
            .settled_agent_context(identifier, now)
            .map(|agent_context| agent_context.id.clone());
        // A task is held under the agent context it imports into, so one addressed
        // under any other agent context is a task this request names nothing of.
        let stopping = match self.tasks.get_mut(task_id) {
            Some(task) if Some(&task.agent_context_id) == agent_context_id.as_ref() => {
                match task.status.as_str() {
                    // "Cancels a task that is PENDING or IN_PROGRESS. The task moves
                    // to CANCELLING, and then to CANCELLED when it stops."
                    TASK_STATUS_PENDING | TASK_STATUS_IN_PROGRESS => task.begin_cancelling(now),
                    // "Canceling a COMPLETED or FAILED task fails with
                    // ConflictException."
                    TASK_STATUS_COMPLETED | TASK_STATUS_FAILED => {
                        return Err(TaskCancelRejection::Terminal(task_not_cancellable(
                            &task.id,
                            &task.status,
                        )))
                    }
                    // "Canceling a CANCELLED task returns it unchanged. Canceling a
                    // CANCELLING task returns it unchanged, unless the task's work
                    // has already stopped, in which case the cancel completes and the
                    // task is returned as CANCELLED" — the stop the clock already
                    // owed was materialised by the settle above, so there is nothing
                    // left to do.
                    _ => {}
                }
                task.clone()
            }
            _ => {
                return Err(TaskCancelRejection::NotFound(task_not_found(
                    identifier, task_id,
                )))
            }
        };
        Ok(self.reported_task(&stopping))
    }

    /// One stored task as a read reports it: the record, plus the counts and outputs
    /// derived from the change sets it wrote.
    pub fn reported_task(&self, task: &StoredTask) -> ReportedTask {
        // "The number of change sets that the agent context's curation policies
        // published without review": no curation policy holds an import task's change
        // set for review, so the ones already applied are the ones auto-approved.
        let auto_approved = task
            .change_set_ids
            .iter()
            .filter(|id| {
                self.change_sets
                    .get(*id)
                    .is_some_and(StoredChangeSet::is_published)
            })
            .count();
        // `outputs`: "What the task created, in creation order. Set when it
        // finishes."
        let outputs = task.is_terminal().then(|| {
            task.change_set_ids
                .iter()
                .map(|id| {
                    TaskOutput::changeSet(ChangeSetReference {
                        change_set_id: id.clone(),
                    })
                })
                .collect::<Vec<TaskOutput>>()
        });
        ReportedTask {
            id: task.id.clone(),
            arn: task.arn.clone(),
            agent_context_id: task.agent_context_id.clone(),
            r#type: task.task_type().to_string(),
            status: task.status.clone(),
            description: task.description.clone(),
            created_at: task.created_at,
            updated_at: task.updated_at,
            status_reason_code: task.status_reason_code.clone(),
            status_message: task.status_message.clone(),
            statistics: TaskStatistics {
                number_of_documents_analyzed: Some(task.analyzed_documents),
                number_of_change_sets_created: Some(
                    i64::try_from(task.change_set_ids.len()).unwrap_or(i64::MAX),
                ),
                number_of_change_sets_auto_approved: Some(
                    i64::try_from(auto_approved).unwrap_or(i64::MAX),
                ),
            },
            input_configuration: task.input_summary.clone(),
            outputs: outputs.filter(|written| !written.is_empty()),
        }
    }

    /// How many tasks the agent context `agent_context_id` holds, which its own quota
    /// counts.
    pub fn task_count_of(&self, agent_context_id: &str) -> usize {
        self.tasks
            .values()
            .filter(|task| task.agent_context_id == agent_context_id)
            .count()
    }

    /// One stored task as a LISTING reports it.
    ///
    /// `TaskSummary`'s own doc says it carries what a read of the whole resource
    /// carries "minus the task's input configuration and outputs, which GetTask
    /// returns", so the summary is projected from the same [`Self::reported_task`]
    /// every read of one task answers with — a listing and a `GetTask` cannot
    /// disagree about a task's status, timestamps or statistics.
    pub fn task_summary(&self, task: &StoredTask) -> TaskSummary {
        let reported = self.reported_task(task);
        TaskSummary {
            id: reported.id,
            arn: reported.arn,
            agent_context_id: reported.agent_context_id,
            r#type: reported.r#type,
            status: reported.status,
            description: reported.description,
            created_at: timestamp(reported.created_at),
            updated_at: timestamp(reported.updated_at),
            status_reason_code: reported.status_reason_code,
            status_message: reported.status_message,
            statistics: Some(reported.statistics),
        }
    }

    /// One page of an agent context's task listing: the summaries of at most
    /// `page_size` of its tasks that the `status` and `task_type` filters admit and
    /// that resume after `next_token`, plus the `nextToken` that resumes where the
    /// page ended — `None` when nothing is left over. The whole answer is `None` when
    /// `next_token` is a value this store did not mint, which the caller refuses.
    ///
    /// A task is held under the agent context it imports into, so a listing reports
    /// that agent context's tasks and no other's. `ListTasks` orders them "newest
    /// first", which is by when each was created — not by when it last changed, so
    /// a status transition never reorders the collection a cursor is walking — and
    /// the insertion sequence breaks a tie between two tasks created in the same
    /// instant, which is what makes the order total and so a cursor over it sound.
    ///
    /// Every transition the clock owes is materialised first, so one walk both
    /// reports and settles the store, exactly as a read of a single task does.
    pub fn task_page(
        &mut self,
        agent_context_id: &str,
        status: Option<&str>,
        task_type: Option<&str>,
        now: SystemTime,
        next_token: Option<&str>,
        page_size: usize,
    ) -> Option<(Vec<TaskSummary>, Option<String>)> {
        let resume_after = match next_token {
            None => None,
            Some(token) => Some(decode_page_cursor(
                &self.page_token_key,
                TASK_PAGE_TOKEN_PREFIX,
                token,
            )?),
        };
        let key = self.page_token_key;
        self.settle_tasks(now);
        let (page, resume_at) = page_of(
            self.tasks
                .values()
                .filter(|task| task.agent_context_id == agent_context_id)
                // "Specify a status to list only the tasks with that status", and
                // "specify a type to list only the tasks of that type" — a filter the
                // request omits admits every task.
                .filter(|task| status.is_none_or(|wanted| task.status == wanted))
                .filter(|task| task_type.is_none_or(|wanted| task.task_type() == wanted))
                .map(|task| (record_cursor(task.created_at, task.seq), task)),
            resume_after,
            page_size,
        );
        let items: Vec<TaskSummary> = page
            .into_iter()
            .map(|task| self.task_summary(task))
            .collect();
        Some((
            items,
            resume_at.map(|cursor| encode_page_cursor(&key, TASK_PAGE_TOKEN_PREFIX, cursor)),
        ))
    }
}

/// `arn:aws:context:<region>:<account>:agent-context/<id>/task/<id>` — `TaskArn`'s
/// pattern.
pub fn task_arn(region: &str, agent_context_id: &str, task_id: &str) -> String {
    ::engine::emulator_arn(
        ARN_SERVICE,
        region,
        &format!(
            "{AGENT_CONTEXT_ARN_RESOURCE}/{agent_context_id}/{TASK_ARN_RESOURCE}/{task_id}"
        ),
    )
}

/// The ARN an `OntologyIdentifier` refers to, which an imported ontology is reported
/// by: the ARN the member already carried, or the id resolved against this account
/// and the request's Region, as every other identifier of this service is.
pub fn ontology_reference(region: &str, identifier: &str) -> String {
    if identifier.starts_with("arn:") {
        return identifier.to_string();
    }
    ::engine::emulator_arn(
        ARN_SERVICE,
        region,
        &format!("{ONTOLOGY_ARN_RESOURCE}/{identifier}"),
    )
}

/// The input a task was started with, as every read of the task reports it:
/// `inputConfiguration`'s summary, where "Each document is returned as its name,
/// size, and content type, not its content, and each ontology is returned as its ARN
/// and, if set, its version."
pub fn task_input_summary(
    requested: &TaskInputConfiguration,
    region: &str,
) -> TaskInputConfigurationSummary {
    match requested {
        TaskInputConfiguration::importDataDictionary(config) => {
            TaskInputConfigurationSummary::importDataDictionary(ImportDataDictionaryTaskSummary {
                documents: document_summaries(&config.documents),
            })
        }
        TaskInputConfiguration::importVerifiedQueries(config) => {
            TaskInputConfigurationSummary::importVerifiedQueries(
                ImportVerifiedQueriesTaskSummary {
                    documents: document_summaries(&config.documents),
                },
            )
        }
        TaskInputConfiguration::importOntology(config) => {
            TaskInputConfigurationSummary::importOntology(ImportOntologyTaskSummary {
                ontologies: config
                    .ontologies
                    .iter()
                    .map(|reference| OntologyReferenceSummary {
                        ontology_arn: ontology_reference(region, &reference.ontology_id),
                        ontology_version: reference.ontology_version.clone(),
                    })
                    .collect(),
            })
        }
    }
}

/// The documents of an import, as the summary reports them: `sizeBytes` is the length
/// of the content the request carried, which is the one thing a read states about it.
fn document_summaries(documents: &[InputDocument]) -> Vec<TaskDocument> {
    documents
        .iter()
        .map(|document| TaskDocument {
            name: document.name.clone(),
            size_bytes: i64::try_from(document.content.len()).unwrap_or(i64::MAX),
            content_type: document.content_type.clone(),
        })
        .collect()
}

/// Why a requested `accessControlConfig` cannot start a task, or `None` when it can.
///
/// The member's own doc: "AWS Context supports only one entry: ALLOW with principalId
/// *, so that every reader of the agent context can see it. If you omit it or send no
/// entries, AWS Context uses that entry. If you name any other principal, include a
/// DENY entry, or send more than one entry, the request fails with
/// ValidationException, and no task is started."
pub fn task_access_control_rejection(
    requested: Option<&AccessControlConfig>,
) -> Option<ValidationException> {
    let entries = requested
        .and_then(|config| config.access_control_list.as_deref())
        .unwrap_or_default();
    let supported = match entries {
        // "If you omit it or send no entries, AWS Context uses that entry."
        [] => true,
        [only] => {
            only.access == ACCESS_EFFECT_ALLOW
                && only.principal_id == TASK_ACCESS_CONTROL_PRINCIPAL
        }
        // "… or send more than one entry, the request fails."
        _ => false,
    };
    (!supported).then(|| {
        field_validation(
            "accessControlConfig",
            format!(
                "accessControlConfig supports only one entry: {ACCESS_EFFECT_ALLOW} with \
                 principalId {TASK_ACCESS_CONTROL_PRINCIPAL}."
            ),
        )
    })
}

/// The modelled 404 for a task this agent context does not hold.
///
/// `ResourceType` carries no value for a task, so the member every refusal of this
/// service fills with the kind it addressed is absent here; the sentence names the
/// task the request asked for and the agent context it asked for it under, which is
/// the pair that addresses a task — the id the identifier carries, whichever of the
/// two forms `AgentContextIdentifier` accepts the request sent it in.
pub fn task_not_found(identifier: &str, task_id: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: format!(
            "No task {task_id} in agent context {}.",
            agent_context_id_of(identifier)
        ),
        resource_id: Some(task_id.to_string()),
        resource_type: None,
    }
}

/// The modelled 409 for a cancel the task's own status refuses: "Canceling a
/// COMPLETED or FAILED task fails with ConflictException."
///
/// `ResourceType` carries no value for a task, as [`task_not_found`] says, so the
/// member is absent here too and the sentence names the task by the id the request
/// addressed it with, beside the status that refused the request.
pub fn task_not_cancellable(task_id: &str, status: &str) -> ConflictException {
    ConflictException {
        message: format!("Task {task_id} is {status} and cannot be cancelled."),
        resource_id: Some(task_id.to_string()),
        resource_type: None,
    }
}

/// The modelled 402 for a `StartTask` that would grow one agent context's tasks past
/// the ceiling this emulator holds them at.
pub fn tasks_quota_exceeded(agent_context_id: &str) -> ServiceQuotaExceededException {
    ServiceQuotaExceededException {
        message: format!(
            "This agent context already holds the maximum of {MAX_TASKS_PER_AGENT_CONTEXT} tasks."
        ),
        quota_code: Some(TASKS_QUOTA_CODE.to_string()),
        service_code: Some(SERVICE_CODE.to_string()),
        resource_id: Some(agent_context_id.to_string()),
        resource_type: Some(RESOURCE_TYPE_AGENT_CONTEXT.to_string()),
    }
}

/// Project a reported task into one of the output shapes that report the whole
/// resource.
#[macro_export]
macro_rules! task_output {
    ($shape:ident, $reported:expr) => {{
        let reported: &$crate::state::ReportedTask = $reported;
        $shape {
            id: reported.id.clone(),
            arn: reported.arn.clone(),
            agent_context_id: reported.agent_context_id.clone(),
            r#type: reported.r#type.clone(),
            status: reported.status.clone(),
            description: reported.description.clone(),
            created_at: $crate::state::timestamp(reported.created_at),
            updated_at: $crate::state::timestamp(reported.updated_at),
            status_reason_code: reported.status_reason_code.clone(),
            status_message: reported.status_message.clone(),
            statistics: Some(reported.statistics.clone()),
            input_configuration: reported.input_configuration.clone(),
            outputs: reported.outputs.clone(),
        }
    }};
}
