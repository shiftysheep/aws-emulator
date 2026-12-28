// SPDX-License-Identifier: CC0-1.0

//! Stopping a task: the state machine `CancelTask` documents, driven over the wire.
//!
//! The rule is the operation's own doc: "Cancels a task that is PENDING or
//! IN_PROGRESS. The task moves to CANCELLING, and then to CANCELLED when it stops.
//! AWS Context keeps the change sets that the task already created. Canceling a
//! CANCELLED task returns it unchanged. Canceling a CANCELLING task returns it
//! unchanged, unless the task's work has already stopped, in which case the cancel
//! completes and the task is returned as CANCELLED. Canceling a COMPLETED or FAILED
//! task fails with ConflictException." A task this agent context does not hold is the
//! modelled 404, as it is for every other read of the resource.
//!
//! Every wait here is a poll for the CONDITION, not for a duration: the suite looks
//! again until the stored status has settled or a generous deadline passes, and
//! asserts nothing about how long it took.

use std::time::{Duration, Instant};

use crate::context_wire::{expected_agent_context_arn, mapping, Wire};

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    CancelTaskInput, CancelTaskOutput, CreateAgentContextInput, CreateAgentContextOutput,
    GetTaskInput, GetTaskOutput, ImportDataDictionaryTaskConfiguration,
    ImportOntologyTaskConfiguration, ImportVerifiedQueriesTaskConfiguration, InputDocument,
    OntologyReference, StartTaskInput, StartTaskOutput, TaskInputConfiguration, TaskOutput,
    TaskStatistics, UpdateAgentContextInput, UpdateAgentContextOutput, CANCEL_TASK_INPUT_SCHEMA,
    CREATE_AGENT_CONTEXT_INPUT_SCHEMA, GET_TASK_INPUT_SCHEMA, START_TASK_INPUT_SCHEMA,
    UPDATE_AGENT_CONTEXT_INPUT_SCHEMA,
};

/// How long a poll loop keeps looking before it calls a transition lost. Far above
/// the spans the service records, so a loaded or slow host still passes.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long a loop waits between looks.
const BETWEEN_LOOKS: Duration = Duration::from_millis(25);

/// The statuses a cancel may answer with: CANCELLING while the task is stopping, or
/// CANCELLED once its work has already stopped.
const ACCEPTED_STATUSES: &[&str] = &["CANCELLING", "CANCELLED"];


/// One row of the accepted-cancel table: an import to start, and the form the cancel
/// addresses its agent context in.
struct Cancellation {
    case: &'static str,
    input: TaskInputConfiguration,
    /// Whether the cancel names the agent context by the ARN form
    /// `AgentContextIdentifier` also accepts, rather than by its bare id.
    by_arn: bool,
    /// How many change sets the import writes before it is stopped: one per thing it
    /// imports.
    imported_items: usize,
}

/// The table: every `TaskInputConfiguration` member the model declares, in more than
/// one size, and addressed both ways `AgentContextIdentifier` accepts. The document
/// content types are `DocumentContentType`'s own values
/// (`smithy_query(query="shape",shape="DocumentContentType")`: CSV, JSON, YAML,
/// MARKDOWN, SQL, TXT).
fn cancellations() -> Vec<Cancellation> {
    vec![
        Cancellation {
            case: "a verified-queries import of one SQL document, cancelled by id",
            input: TaskInputConfiguration::importVerifiedQueries(
                ImportVerifiedQueriesTaskConfiguration {
                    documents: vec![document("queries.sql", "SQL", "SELECT 1;\n")],
                },
            ),
            by_arn: false,
            imported_items: 1,
        },
        Cancellation {
            case: "a data-dictionary import of three documents, cancelled by ARN",
            input: TaskInputConfiguration::importDataDictionary(
                ImportDataDictionaryTaskConfiguration {
                    documents: vec![
                        document("entities.csv", "CSV", "id\n1\n"),
                        document("glossary.md", "MARKDOWN", "# orders\n"),
                        document("notes.txt", "TXT", "the sales domain\n"),
                    ],
                },
            ),
            by_arn: true,
            imported_items: 3,
        },
        Cancellation {
            case: "an ontology import of two ontologies, cancelled by id",
            input: TaskInputConfiguration::importOntology(ImportOntologyTaskConfiguration {
                ontologies: vec![
                    OntologyReference {
                        ontology_id: "ont-sales".to_string(),
                        ontology_version: None,
                    },
                    OntologyReference {
                        ontology_id: "ont-returns".to_string(),
                        ontology_version: Some("1.0.0".to_string()),
                    },
                ],
            }),
            by_arn: false,
            imported_items: 2,
        },
    ]
}

/// A task that has not stopped is accepted for cancellation: the cancel answers 200
/// with the task itself, and the task settles on CANCELLED, keeping what it had
/// already created.
#[tokio::test]
async fn a_cancel_of_a_task_that_has_not_stopped_settles_on_cancelled() {
    let wire = Wire::new();
    let agent_context = active_agent_context(&wire, "the agent context every cancel runs in").await;

    for row in cancellations() {
        let case = row.case;
        let started = start_task(&wire, case, &agent_context, row.input.clone()).await;
        let addressed = if row.by_arn {
            expected_agent_context_arn(&agent_context)
        } else {
            agent_context.clone()
        };

        let cancelled: CancelTaskOutput = wire
            .served(
                case,
                "CancelTask",
                CANCEL_TASK_INPUT_SCHEMA,
                &CancelTaskInput {
                    agent_context_id: addressed.clone(),
                    task_id: started.id.clone(),
                },
                200,
            )
            .await;

        assert_eq!(
            cancelled.status, "CANCELLING",
            "case {case:?}: a cancel of a task that has not stopped moves it to CANCELLING, \
             got {:?}",
            cancelled.status
        );
        assert_eq!(
            cancelled.id, started.id,
            "case {case:?}: the cancel answers the task it was called on, got {:?}",
            cancelled.id
        );
        assert_eq!(
            cancelled.arn, started.arn,
            "case {case:?}: the cancel answers the task's own ARN, got {:?}",
            cancelled.arn
        );
        assert_eq!(
            cancelled.agent_context_id, agent_context,
            "case {case:?}: the task reports the agent context that holds it, got {:?}",
            cancelled.agent_context_id
        );
        assert_eq!(
            cancelled.r#type, started.r#type,
            "case {case:?}: the type is set by the inputConfiguration it was started with, \
             got {:?}",
            cancelled.r#type
        );
        assert_eq!(
            format!("{:?}", cancelled.input_configuration),
            format!("{:?}", started.input_configuration),
            "case {case:?}: the input summary survives the cancel, got {:?}",
            cancelled.input_configuration
        );
        assert!(
            cancelled.updated_at.as_secs_f64() >= started.created_at.as_secs_f64(),
            "case {case:?}: the status change moves updatedAt to the cancel, got {:?} against \
             {:?}",
            cancelled.updated_at,
            started.created_at
        );
        assert!(
            cancelled.status_reason_code.is_none(),
            "case {case:?}: statusReasonCode is present only when status is FAILED, got {:?}",
            cancelled.status_reason_code
        );

        // "Canceling a CANCELLING task returns it unchanged" — the cancel is
        // `@idempotent`, so a second call reports the same stopping task.
        let again: CancelTaskOutput = wire
            .served(
                case,
                "CancelTask",
                CANCEL_TASK_INPUT_SCHEMA,
                &CancelTaskInput {
                    agent_context_id: addressed.clone(),
                    task_id: started.id.clone(),
                },
                200,
            )
            .await;
        assert!(
            ACCEPTED_STATUSES.contains(&again.status.as_str()),
            "case {case:?}: a repeated cancel keeps the task in a cancelled status, got {:?}",
            again.status
        );

        // "The task moves to CANCELLING, and then to CANCELLED when it stops."
        let stopped = poll_until_terminal(&wire, case, &agent_context, &started.id).await;
        assert_eq!(
            stopped.status, "CANCELLED",
            "case {case:?}: the stop the cancel recorded must fall due, got {:?} ({:?})",
            stopped.status, stopped.status_message
        );
        // "AWS Context keeps the change sets that the task already created": a task
        // stopped before it ran created none, one stopped after it started reports
        // every one it wrote, and neither is more than the import asked for.
        let kept = change_set_ids(stopped.outputs.clone());
        assert!(
            kept.len() <= row.imported_items,
            "case {case:?}: a stopped task keeps only what it already created, got {kept:?} \
             for {} import(s)",
            row.imported_items
        );
        assert_eq!(
            stopped.statistics.clone().unwrap_or_default().number_of_change_sets_created,
            Some(i64::try_from(kept.len()).expect("a small count")),
            "case {case:?}: the counts report the change sets the task kept, got {:?}",
            stopped.statistics
        );

        // A cancel of a task that has already stopped CANCELLED "returns it
        // unchanged".
        let final_call: CancelTaskOutput = wire
            .served(
                case,
                "CancelTask",
                CANCEL_TASK_INPUT_SCHEMA,
                &CancelTaskInput {
                    agent_context_id: addressed,
                    task_id: started.id.clone(),
                },
                200,
            )
            .await;
        assert_eq!(
            (final_call.status.as_str(), final_call.updated_at.as_secs_f64()),
            (stopped.status.as_str(), stopped.updated_at.as_secs_f64()),
            "case {case:?}: a cancel of a CANCELLED task returns it unchanged, got {:?}",
            final_call.status
        );
    }
}

/// A cancel drops the work the cancelled task had NOT done yet, and only that task's:
/// "AWS Context keeps the change sets that the task already created", so the counts
/// and the outputs the stopped task reports are the ones it had when the cancel was
/// served, while a task nobody cancelled goes on to import every item it was started
/// with.
///
/// Nothing here depends on how fast the host runs: the cancel's own answer says what
/// the task had done at the instant it was served, whether or not the clock had
/// started it, and the assertion is that the stop adds nothing to it.
#[tokio::test]
async fn a_cancel_drops_the_remaining_work_of_that_task_only() {
    let wire = Wire::new();
    let agent_context =
        active_agent_context(&wire, "the agent context every task of this case runs in").await;

    for row in cancellations() {
        let case = row.case;
        // Two tasks started from the same import: one is cancelled, the other is left
        // for the clock to run.
        let cancelled_task = start_task(&wire, case, &agent_context, row.input.clone()).await;
        let left_running = start_task(&wire, case, &agent_context, row.input.clone()).await;

        let cancelled: CancelTaskOutput = wire
            .served(
                case,
                "CancelTask",
                CANCEL_TASK_INPUT_SCHEMA,
                &CancelTaskInput {
                    agent_context_id: agent_context.clone(),
                    task_id: cancelled_task.id.clone(),
                },
                200,
            )
            .await;
        let at_cancel = final_counts(cancelled.statistics.clone());

        let stopped = poll_until_terminal(&wire, case, &agent_context, &cancelled_task.id).await;
        assert_eq!(
            stopped.status, "CANCELLED",
            "case {case:?}: a cancelled task stops CANCELLED, got {:?} ({:?})",
            stopped.status, stopped.status_message
        );
        assert_eq!(
            final_counts(stopped.statistics.clone()),
            at_cancel,
            "case {case:?}: a stopped task reports the documents and change sets it had when \
             the cancel was served, expected {at_cancel:?}, got {:?}",
            stopped.statistics
        );
        let kept = change_set_ids(stopped.outputs.clone());
        assert_eq!(
            i64::try_from(kept.len()).expect("a small count"),
            at_cancel.1,
            "case {case:?}: outputs name exactly the change sets the task kept, expected {} \
             entr(y/ies), got {kept:?}",
            at_cancel.1
        );

        // The cancel is about ONE task: the other task of the same agent context is
        // neither stopped nor robbed of what it imports.
        let ran = poll_until_terminal(&wire, case, &agent_context, &left_running.id).await;
        assert_eq!(
            ran.status, "COMPLETED",
            "case {case:?}: a task nobody cancelled runs to COMPLETED, got {:?} ({:?})",
            ran.status, ran.status_message
        );
        assert_eq!(
            final_counts(ran.statistics.clone()).1,
            i64::try_from(row.imported_items).expect("a small count"),
            "case {case:?}: a task nobody cancelled imports every one of its {} item(s), got \
             {:?}",
            row.imported_items,
            ran.statistics
        );
        let others = change_set_ids(ran.outputs.clone());
        assert!(
            kept.iter().all(|id| !others.contains(id)),
            "case {case:?}: each task keeps the change sets it created itself, got {kept:?} \
             against {others:?}"
        );
    }
}

/// "Canceling a COMPLETED or FAILED task fails with ConflictException" — and the
/// refused cancel leaves the task exactly as it stood.
#[tokio::test]
async fn a_cancel_of_a_task_that_has_already_stopped_is_refused_and_changes_nothing() {
    let wire = Wire::new();

    // Both rows are tasks the clock has already carried into a status `TaskStatus`
    // calls final, one of each kind a cancel cannot move.
    let completed = {
        let case = "a task that ran to COMPLETED";
        let agent_context = active_agent_context(&wire, case).await;
        let started = start_task(
            &wire,
            case,
            &agent_context,
            TaskInputConfiguration::importVerifiedQueries(
                ImportVerifiedQueriesTaskConfiguration {
                    documents: vec![document("queries.sql", "SQL", "SELECT 1;\n")],
                },
            ),
        )
        .await;
        let finished = poll_until_terminal(&wire, case, &agent_context, &started.id).await;
        assert_eq!(
            finished.status, "COMPLETED",
            "case {case:?}: the task must reach COMPLETED first, got {:?}",
            finished.status
        );
        (case, agent_context, finished)
    };

    let failed = {
        let case = "a task that ended FAILED";
        let agent_context = active_agent_context(&wire, case).await;
        let started = start_task(
            &wire,
            case,
            &agent_context,
            TaskInputConfiguration::importDataDictionary(ImportDataDictionaryTaskConfiguration {
                documents: vec![document("entities.csv", "CSV", "id\n1\n")],
            }),
        )
        .await;
        // `AgentContextStatus.UPDATING`: the agent context is not ACTIVE again until
        // its own transition falls due, which is after the task's — so the task runs
        // while the agent context is unavailable and ends FAILED.
        let updating: UpdateAgentContextOutput = wire
            .served(
                case,
                "UpdateAgentContext",
                UPDATE_AGENT_CONTEXT_INPUT_SCHEMA,
                &UpdateAgentContextInput {
                    agent_context_id: agent_context.clone(),
                    description: Some("updated while a task was pending".to_string()),
                    ..Default::default()
                },
                200,
            )
            .await;
        assert_eq!(
            updating.status, "UPDATING",
            "case {case:?}: the update must leave the agent context unavailable, got {:?}",
            updating.status
        );
        let stopped = poll_until_terminal(&wire, case, &agent_context, &started.id).await;
        assert_eq!(
            stopped.status, "FAILED",
            "case {case:?}: the task must end FAILED first, got {:?}",
            stopped.status
        );
        (case, agent_context, stopped)
    };

    for (case, agent_context, task) in [completed, failed] {
        let (status, code, message) = wire
            .refused(
                case,
                "CancelTask",
                CANCEL_TASK_INPUT_SCHEMA,
                &CancelTaskInput {
                    agent_context_id: agent_context.clone(),
                    task_id: task.id.clone(),
                },
            )
            .await;
        assert_eq!(
            (status, code.as_str()),
            (409, "ConflictException"),
            "case {case:?}: a cancel of a stopped task is the modelled 409, got {status} \
             {code:?}"
        );
        assert_eq!(
            message,
            format!("Task {} is {} and cannot be cancelled.", task.id, task.status),
            "case {case:?}: expected the sentence naming the task and its status, got \
             {message:?}"
        );

        // The refusal is a no-op: the next read reports the task as it stood.
        let read = get_task(&wire, case, &agent_context, &task.id).await;
        assert_eq!(
            (read.status.as_str(), read.updated_at.as_secs_f64()),
            (task.status.as_str(), task.updated_at.as_secs_f64()),
            "case {case:?}: a refused cancel changes neither status nor updatedAt, got {:?}",
            read.status
        );
        assert_eq!(
            change_set_ids(read.outputs.clone()),
            change_set_ids(task.outputs.clone()),
            "case {case:?}: a refused cancel changes nothing the task created, got {:?}",
            read.outputs
        );
    }
}

/// A task is held under the agent context it imports into, so a cancel is refused for
/// any reference this account does not hold — exactly as a read of the task is, and
/// naming the task the request addressed whichever half of the reference missed.
#[tokio::test]
async fn a_cancel_of_a_reference_this_account_does_not_hold_is_refused() {
    let wire = Wire::new();
    let case = "the agent context that holds the task";
    let agent_context = active_agent_context(&wire, case).await;
    let other_context = active_agent_context(&wire, "another agent context").await;
    let started = start_task(
        &wire,
        case,
        &agent_context,
        TaskInputConfiguration::importVerifiedQueries(ImportVerifiedQueriesTaskConfiguration {
            documents: vec![document("queries.sql", "SQL", "SELECT 1;\n")],
        }),
    )
    .await;

    // Ids no resource of this account was ever minted under.
    let unknown_context = "ac-00000000000000000000000000000000";
    let unknown_task = "task-00000000000000000000000000000000";

    let rows: &[(&str, &str, &str, String)] = &[
        (
            "an unknown task under an agent context this account holds",
            &agent_context,
            unknown_task,
            format!("No task {unknown_task} in agent context {agent_context}."),
        ),
        (
            "a task cancelled under another agent context",
            &other_context,
            &started.id,
            format!("No task {} in agent context {other_context}.", started.id),
        ),
        (
            "an unknown agent context",
            unknown_context,
            &started.id,
            format!("No task {} in agent context {unknown_context}.", started.id),
        ),
    ];

    for (case, agent_context_id, task_id, expected) in rows {
        let (status, code, message) = wire
            .refused(
                case,
                "CancelTask",
                CANCEL_TASK_INPUT_SCHEMA,
                &CancelTaskInput {
                    agent_context_id: (*agent_context_id).to_string(),
                    task_id: (*task_id).to_string(),
                },
            )
            .await;
        assert_eq!(
            (status, code.as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: a reference this account does not hold is the modelled 404, got \
             {status} {code:?}"
        );
        assert_eq!(
            &message, expected,
            "case {case:?}: expected the sentence naming the reference, got {message:?}"
        );
    }

    // The task the refusals named is untouched: it is still the agent context's own
    // and still cancellable there.
    let read = get_task(&wire, "the task the refusals named", &agent_context, &started.id).await;
    assert_eq!(
        read.id, started.id,
        "case \"the task the refusals named\": the task is still held under its agent context, \
         got {:?}",
        read.id
    );
}

/// An agent context this account holds, created over the same wire and waited on
/// until its own creation has settled — the state every cancel case starts from.
async fn active_agent_context(wire: &Wire, case: &str) -> String {
    let connection = wire.create_connection(case, "cancel-source").await;
    let created: CreateAgentContextOutput = wire
        .served(
            case,
            "CreateAgentContext",
            CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
            &CreateAgentContextInput {
                connection_mappings: vec![mapping(&connection.id)],
                ..Default::default()
            },
            200,
        )
        .await;
    let started = Instant::now();
    while started.elapsed() < DEADLINE {
        if wire.get_agent_context(case, &created.id).await.status == "ACTIVE" {
            return created.id;
        }
        ::tokio::time::sleep(BETWEEN_LOOKS).await;
    }
    panic!("case {case:?}: the agent context never reached ACTIVE");
}

/// `StartTask` with one import, which must be accepted.
async fn start_task(
    wire: &Wire,
    case: &str,
    agent_context_id: &str,
    input_configuration: TaskInputConfiguration,
) -> StartTaskOutput {
    wire.served(
        case,
        "StartTask",
        START_TASK_INPUT_SCHEMA,
        &StartTaskInput {
            agent_context_id: agent_context_id.to_string(),
            client_token: None,
            description: None,
            input_configuration,
            access_control_config: None,
        },
        200,
    )
    .await
}

/// `GetTask` on one task, which must be served.
async fn get_task(wire: &Wire, case: &str, agent_context_id: &str, task_id: &str) -> GetTaskOutput {
    wire.served(
        case,
        "GetTask",
        GET_TASK_INPUT_SCHEMA,
        &GetTaskInput {
            agent_context_id: agent_context_id.to_string(),
            task_id: task_id.to_string(),
        },
        200,
    )
    .await
}

/// Read the task until its stored status is one `TaskStatus` calls final, or the
/// deadline passes. Returns the last read.
async fn poll_until_terminal(
    wire: &Wire,
    case: &str,
    agent_context_id: &str,
    task_id: &str,
) -> GetTaskOutput {
    let started = Instant::now();
    loop {
        let read = get_task(wire, case, agent_context_id, task_id).await;
        if ["COMPLETED", "FAILED", "CANCELLED"].contains(&read.status.as_str())
            || started.elapsed() >= DEADLINE
        {
            return read;
        }
        ::tokio::time::sleep(BETWEEN_LOOKS).await;
    }
}

/// One input document carrying `content`.
fn document(name: &str, content_type: &str, content: &str) -> InputDocument {
    InputDocument {
        name: name.to_string(),
        content_type: content_type.to_string(),
        content: content.as_bytes().to_vec(),
    }
}

/// The counts a task's work decides, as the documents it analysed and the change sets
/// it created: "The counts are final once the task is COMPLETED, FAILED, or
/// CANCELLED."
///
/// `numberOfChangeSetsAutoApproved` is left out on purpose: a change set the task had
/// already created goes on being applied after the task itself has stopped, so it is
/// not a count the cancel freezes.
fn final_counts(statistics: Option<TaskStatistics>) -> (i64, i64) {
    let statistics = statistics.unwrap_or_default();
    (
        statistics.number_of_documents_analyzed.unwrap_or_default(),
        statistics.number_of_change_sets_created.unwrap_or_default(),
    )
}

/// The change set each of a task's outputs names, in the order reported.
fn change_set_ids(outputs: Option<Vec<TaskOutput>>) -> Vec<String> {
    outputs
        .unwrap_or_default()
        .into_iter()
        .map(|output| match output {
            TaskOutput::changeSet(reference) => reference.change_set_id,
        })
        .collect()
}
