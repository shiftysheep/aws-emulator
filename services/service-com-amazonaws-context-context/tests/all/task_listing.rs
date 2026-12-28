// SPDX-License-Identifier: CC0-1.0

//! How `ListTasks` pages over the tasks one agent context holds.
//!
//! The rule, from the operation's own doc: "Lists an agent context's tasks, newest
//! first." So the listing projects the SAME stored tasks `GetTask` reports, reports
//! only the tasks of the agent context the request addressed, newest first, admits
//! only the tasks the `status` and `type` filters name, honours `maxResults` as an
//! upper bound, and a `nextToken` RESUMES where the previous page stopped — it never
//! restarts and never repeats an entry. A token the listing did not mint names no
//! position and is refused; an agent context this account does not hold is the
//! modelled 404.
//!
//! The rows differ along the page size, the stored count, the filter value and the
//! task type, which is what the rule generalises over.
//!
//! Every wait here is a poll for the CONDITION, not for a duration: the suite looks
//! again until the stored status has settled or a generous deadline passes, and
//! asserts nothing about how long it took.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use service_common::page_tokens::AUTHENTICATOR_BYTES;

use crate::context_wire::{expected_agent_context_arn, mapping, seconds, Wire};

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    CancelTaskInput, CancelTaskOutput, CreateAgentContextInput, CreateAgentContextOutput,
    GetTaskInput, GetTaskOutput, ImportDataDictionaryTaskConfiguration,
    ImportOntologyTaskConfiguration, ImportVerifiedQueriesTaskConfiguration, InputDocument,
    ListTasksInput, ListTasksOutput, OntologyReference, StartTaskInput, StartTaskOutput,
    TaskInputConfiguration, TaskSummary, CANCEL_TASK_INPUT_SCHEMA,
    CREATE_AGENT_CONTEXT_INPUT_SCHEMA, GET_TASK_INPUT_SCHEMA, LIST_TASKS_INPUT_SCHEMA,
    START_TASK_INPUT_SCHEMA,
};

/// How long a poll loop keeps looking before it calls a transition lost. Far above
/// the spans the service records, so a loaded or slow host still passes.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long a loop waits between looks.
const BETWEEN_LOOKS: Duration = Duration::from_millis(25);

/// The statuses `TaskStatus` calls final: "A task moves from PENDING to IN_PROGRESS,
/// and then to COMPLETED, FAILED, or CANCELLED."
const TERMINAL_STATUSES: &[&str] = &["COMPLETED", "FAILED", "CANCELLED"];

/// The page sizes the paging rows span: both published bounds of `maxResults`'
/// `@range(min: 1, max: 100)`, one value inside it, and the documented default
/// (absent — "Defaults to 20").
///
/// Source: `smithy_query(query="operation", operation="ListTasks")` — input member
/// `maxResults`, `range {min: 1, max: 100}`.
const PAGE_SIZES: &[Option<i32>] = &[Some(1), Some(2), Some(100), None];

/// Every value `TaskStatus` declares, so the status filter is asked for each one and
/// not only for the one the stored tasks happen to hold.
///
/// Source: `smithy_query(query="shape", shape="TaskStatus")`.
const TASK_STATUSES: &[&str] = &[
    "PENDING",
    "IN_PROGRESS",
    "COMPLETED",
    "FAILED",
    "CANCELLING",
    "CANCELLED",
];

/// Every value `TaskType` declares, each of which a stored task carries below.
///
/// Source: `smithy_query(query="shape", shape="TaskType")`.
const TASK_TYPES: &[&str] = &[
    "IMPORT_DATA_DICTIONARY",
    "IMPORT_VERIFIED_QUERIES",
    "IMPORT_ONTOLOGY",
];

/// How many tasks the paging rows walk. Small enough to keep the suite fast, more
/// than any single page size it asks for.
const STORED: usize = 4;

#[tokio::test]
async fn an_agent_context_with_no_task_lists_none_and_hands_back_no_token() {
    let wire = Wire::new();
    let case = "an agent context that has started no task";
    let agent_context = active_agent_context(&wire, case).await;
    let page = list_tasks(&wire, case, &agent_context, None, None, None, None).await;
    assert_eq!(
        (page.items.len(), page.next_token),
        (0, None),
        "case {case:?}: the required items member is present and empty, with no further page"
    );
}

#[tokio::test]
async fn every_page_size_walks_the_agent_contexts_tasks_exactly_once() {
    let wire = Wire::new();
    let agent_context = active_agent_context(&wire, "the agent context the tasks are started in")
        .await;
    // A task of ANOTHER agent context, which no page of the listing above may carry:
    // a task is held under the agent context it imports into.
    let other_context = active_agent_context(&wire, "another agent context").await;
    let elsewhere = start_task(
        &wire,
        "a task of another agent context",
        &other_context,
        data_dictionary_import(),
    )
    .await;

    let mut stored = BTreeSet::new();
    for index in 0..STORED {
        let started = start_task(
            &wire,
            "stored",
            &agent_context,
            TaskInputConfiguration::importDataDictionary(ImportDataDictionaryTaskConfiguration {
                documents: vec![document(&format!("entities-{index}.csv"), "CSV", "id\n1\n")],
            }),
        )
        .await;
        stored.insert(started.id);
    }

    for page_size in PAGE_SIZES {
        let case = format!("maxResults {page_size:?}");
        let mut seen = Vec::new();
        let mut token = None;
        // A bound on the loop so a token that failed to advance cannot spin: every
        // page carries at least one entry here, so the walk cannot need more pages
        // than there are tasks.
        for _ in 0..=STORED {
            let page = list_tasks(
                &wire,
                &case,
                &agent_context,
                None,
                None,
                *page_size,
                token.clone(),
            )
            .await;
            if let Some(limit) = page_size {
                assert!(
                    i32::try_from(page.items.len()).unwrap_or(i32::MAX) <= *limit,
                    "case {case:?}: a page must hold at most maxResults entries, got {}",
                    page.items.len()
                );
            }
            for item in &page.items {
                assert_eq!(
                    item.agent_context_id, agent_context,
                    "case {case:?}: the listing reports only the addressed agent context's tasks, \
                     got {:?}",
                    item.agent_context_id
                );
                assert_eq!(
                    item.arn,
                    expected_task_arn(&agent_context, &item.id),
                    "case {case:?}: a summary carries the stored ARN"
                );
                seen.push(item.id.clone());
            }
            token = page.next_token;
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            token, None,
            "case {case:?}: the walk must end with no further token"
        );
        let unique: BTreeSet<String> = seen.iter().cloned().collect();
        assert_eq!(
            (seen.len(), unique.clone()),
            (STORED, stored.clone()),
            "case {case:?}: the walk must report every stored task exactly once, got {seen:?}"
        );
        assert!(
            !unique.contains(&elsewhere.id),
            "case {case:?}: another agent context's task must never be listed, got {unique:?}"
        );
    }
}

#[tokio::test]
async fn the_listing_reports_the_newest_task_first() {
    // "Lists an agent context's tasks, newest first": the expected order is the
    // reverse of the order the tasks were started in.
    let wire = Wire::new();
    let agent_context = active_agent_context(&wire, "the agent context the tasks are started in")
        .await;

    let mut ids = Vec::new();
    for index in 0..3 {
        let started = start_task(
            &wire,
            "started in order",
            &agent_context,
            TaskInputConfiguration::importDataDictionary(ImportDataDictionaryTaskConfiguration {
                documents: vec![document(&format!("ordered-{index}.csv"), "CSV", "id\n1\n")],
            }),
        )
        .await;
        ids.push(started.id);
    }

    let case = "started in order";
    let page = list_tasks(&wire, case, &agent_context, None, None, None, None).await;
    let listed: Vec<String> = page.items.iter().map(|item| item.id.clone()).collect();
    let mut newest_first = ids.clone();
    newest_first.reverse();
    assert_eq!(
        listed, newest_first,
        "case {case:?}: the newest task comes first"
    );
}

#[tokio::test]
async fn the_type_filter_admits_only_the_tasks_of_the_type_it_names() {
    // "Specify a type to list only the tasks of that type." The store holds one task
    // of every `TaskType` the model declares, so each filter value is asked of a
    // collection that holds tasks of the other types too.
    let wire = Wire::new();
    let agent_context = active_agent_context(&wire, "the agent context every import runs in").await;

    let mut by_type = Vec::new();
    for task_type in TASK_TYPES {
        let started = start_task(&wire, task_type, &agent_context, import_of(task_type)).await;
        by_type.push(((*task_type).to_string(), started.id));
    }

    for (task_type, expected) in &by_type {
        let case = format!("type {task_type}");
        let page = list_tasks(
            &wire,
            &case,
            &agent_context,
            None,
            Some(task_type.clone()),
            None,
            None,
        )
        .await;
        let listed: Vec<(String, String)> = page
            .items
            .iter()
            .map(|item| (item.id.clone(), item.r#type.clone()))
            .collect();
        assert_eq!(
            listed,
            vec![(expected.clone(), task_type.clone())],
            "case {case:?}: only the tasks of the named type are listed"
        );
    }

    // And with no filter, every one of them is listed: the rule above admits a subset
    // rather than hiding the rest of the collection.
    let case = "no type filter";
    let page = list_tasks(&wire, case, &agent_context, None, None, None, None).await;
    let listed: BTreeSet<String> = page.items.iter().map(|item| item.id.clone()).collect();
    let all: BTreeSet<String> = by_type.iter().map(|(_, id)| id.clone()).collect();
    assert_eq!(
        listed, all,
        "case {case:?}: an omitted filter admits every task"
    );
}

#[tokio::test]
async fn the_status_filter_admits_only_the_tasks_in_the_status_it_names() {
    // "Specify a status to list only the tasks with that status." The store is driven
    // to hold tasks in two different terminal statuses, and the filter is asked for
    // every value `TaskStatus` declares — including the four no stored task holds.
    let wire = Wire::new();
    let agent_context = active_agent_context(&wire, "the agent context every task runs in").await;

    let mut completing = Vec::new();
    for index in 0..2 {
        let started = start_task(
            &wire,
            "a task left to finish",
            &agent_context,
            TaskInputConfiguration::importDataDictionary(ImportDataDictionaryTaskConfiguration {
                documents: vec![document(&format!("finishing-{index}.csv"), "CSV", "id\n1\n")],
            }),
        )
        .await;
        completing.push(started.id);
    }
    let cancelled = start_task(
        &wire,
        "a task that is cancelled",
        &agent_context,
        data_dictionary_import(),
    )
    .await;
    let _: CancelTaskOutput = wire
        .served(
            "a task that is cancelled",
            "CancelTask",
            CANCEL_TASK_INPUT_SCHEMA,
            &CancelTaskInput {
                agent_context_id: agent_context.clone(),
                task_id: cancelled.id.clone(),
            },
            200,
        )
        .await;

    // Every task has stopped before the filters are asked, so the statuses the rows
    // expect cannot change under them.
    let mut expected: Vec<(String, String)> = Vec::new();
    for id in completing.iter().chain(std::iter::once(&cancelled.id)) {
        let settled = poll_until_terminal(&wire, "every task stopped", &agent_context, id).await;
        expected.push((id.clone(), settled.status));
    }

    for status in TASK_STATUSES {
        let case = format!("status {status}");
        let page = list_tasks(
            &wire,
            &case,
            &agent_context,
            Some((*status).to_string()),
            None,
            None,
            None,
        )
        .await;
        let listed: BTreeSet<String> = page.items.iter().map(|item| item.id.clone()).collect();
        let wanted: BTreeSet<String> = expected
            .iter()
            .filter(|(_, stored)| stored == status)
            .map(|(id, _)| id.clone())
            .collect();
        assert_eq!(
            listed, wanted,
            "case {case:?}: only the tasks in the named status are listed, over {expected:?}"
        );
        for item in &page.items {
            assert_eq!(
                item.status, *status,
                "case {case:?}: a listed task carries the status the filter named, got {:?}",
                item.status
            );
        }
    }

    // Both filters at once admit only what satisfies both.
    let combined: &[(&str, &str, Vec<String>)] = &[
        (
            "status COMPLETED and type IMPORT_DATA_DICTIONARY",
            "IMPORT_DATA_DICTIONARY",
            expected
                .iter()
                .filter(|(_, status)| status == "COMPLETED")
                .map(|(id, _)| id.clone())
                .collect(),
        ),
        (
            "status COMPLETED and type IMPORT_ONTOLOGY",
            "IMPORT_ONTOLOGY",
            Vec::new(),
        ),
    ];
    for (case, task_type, wanted) in combined {
        let page = list_tasks(
            &wire,
            case,
            &agent_context,
            Some("COMPLETED".to_string()),
            Some((*task_type).to_string()),
            None,
            None,
        )
        .await;
        let listed: BTreeSet<String> = page.items.iter().map(|item| item.id.clone()).collect();
        assert_eq!(
            listed,
            wanted.iter().cloned().collect::<BTreeSet<String>>(),
            "case {case:?}: only a task satisfying both filters is listed, over {expected:?}"
        );
    }
}

#[tokio::test]
async fn a_summary_reports_what_a_read_of_the_whole_task_reports() {
    // `TaskSummary` is `GetTask`'s report "without its input configuration and
    // outputs", so every member the two share must agree. The tasks are read once
    // they have stopped, so neither read can catch a transition the other missed.
    let wire = Wire::new();
    let agent_context = active_agent_context(&wire, "the agent context every import runs in").await;

    let mut started = Vec::new();
    for task_type in TASK_TYPES {
        let task = start_task(&wire, task_type, &agent_context, import_of(task_type)).await;
        started.push(task.id);
    }
    for id in &started {
        let _ = poll_until_terminal(&wire, "every task stopped", &agent_context, id).await;
    }

    let case = "every stored task";
    let page = list_tasks(&wire, case, &agent_context, None, None, None, None).await;
    assert_eq!(
        page.items.len(),
        started.len(),
        "case {case:?}: every started task is listed, got {:?}",
        page.items
    );
    for item in &page.items {
        let read = get_task(&wire, case, &agent_context, &item.id).await;
        assert_eq!(
            summary_members(item),
            (
                read.id.clone(),
                read.arn.clone(),
                read.agent_context_id.clone(),
                read.r#type.clone(),
                read.status.clone(),
                read.description.clone(),
                seconds(read.created_at),
                seconds(read.updated_at),
                read.status_reason_code.clone(),
                read.status_message.clone(),
            ),
            "case {case:?}: the summary of {:?} must report what GetTask reports",
            item.id
        );
        assert_eq!(
            item.statistics
                .as_ref()
                .map(|counts| (
                    counts.number_of_documents_analyzed,
                    counts.number_of_change_sets_created,
                    counts.number_of_change_sets_auto_approved
                )),
            read.statistics.as_ref().map(|counts| (
                counts.number_of_documents_analyzed,
                counts.number_of_change_sets_created,
                counts.number_of_change_sets_auto_approved
            )),
            "case {case:?}: the summary of {:?} must report the same counts",
            item.id
        );
    }
}

#[tokio::test]
async fn a_listing_of_an_agent_context_this_account_does_not_hold_is_refused() {
    // A task is held under the agent context it imports into, so a listing addressed
    // to an agent context this account does not hold is the modelled 404 — the same
    // sentence every other read of one answers with.
    let wire = Wire::new();
    // An id no agent context of this account was ever minted under, in both forms
    // `AgentContextIdentifier` accepts.
    let unknown = "ac-00000000000000000000000000000000";
    let rows: &[(&str, String)] = &[
        ("an unknown agent context by id", unknown.to_string()),
        (
            "an unknown agent context by ARN",
            expected_agent_context_arn(unknown),
        ),
    ];

    for (case, identifier) in rows {
        let (status, code, message) = wire
            .refused(
                case,
                "ListTasks",
                LIST_TASKS_INPUT_SCHEMA,
                &ListTasksInput {
                    agent_context_id: identifier.clone(),
                    ..Default::default()
                },
            )
            .await;
        assert_eq!(
            (status, code, message),
            (
                404,
                "ResourceNotFoundException".to_string(),
                format!("Agent context not found: {}", expected_agent_context_arn(unknown))
            ),
            "case {case:?}: the listing names the agent context the request addressed"
        );
    }
}

#[tokio::test]
async fn a_token_this_listing_did_not_mint_is_refused() {
    // The rows span the forms a token a caller did not get from this listing can
    // take: text that is not the encoding at all, a value at the member's published
    // maximum length, a well-formed base64 value too short to carry an
    // authenticator, and — the case only the authenticator can refuse — a value with
    // exactly the SHAPE of a minted token, carrying a cursor this listing really
    // issues behind an authenticator the caller made up.
    let shaped = |authenticator: u8, cursor: &str| {
        let mut bytes = vec![authenticator; AUTHENTICATOR_BYTES];
        bytes.extend_from_slice(cursor.as_bytes());
        ::aws_smithy_types::base64::encode(bytes)
    };
    let rows: &[(&str, String)] = &[
        ("not a token at all", "next-page".to_string()),
        ("the longest token", "a".repeat(4096)),
        (
            "base64 too short to carry an authenticator",
            ::aws_smithy_types::base64::encode([0_u8; 8]),
        ),
        (
            "a minted token's shape over a real cursor",
            shaped(0, "tasks:0:1"),
        ),
        (
            "the same cursor behind another authenticator",
            shaped(0xff, "tasks:0:1"),
        ),
        (
            "another collection's cursor",
            shaped(0, "agent-contexts:0:1"),
        ),
    ];

    let wire = Wire::new();
    let agent_context = active_agent_context(&wire, "the agent context the tasks are started in")
        .await;
    // Something IS stored, so a token that was honoured would be served a page: the
    // refusal cannot be mistaken for an agent context with no task.
    for index in 0..2 {
        let _ = start_task(
            &wire,
            "stored",
            &agent_context,
            TaskInputConfiguration::importDataDictionary(ImportDataDictionaryTaskConfiguration {
                documents: vec![document(&format!("forged-{index}.csv"), "CSV", "id\n1\n")],
            }),
        )
        .await;
    }

    for (case, token) in rows {
        let (status, code, message) = wire
            .refused(
                case,
                "ListTasks",
                LIST_TASKS_INPUT_SCHEMA,
                &ListTasksInput {
                    agent_context_id: agent_context.clone(),
                    next_token: Some(token.clone()),
                    ..Default::default()
                },
            )
            .await;
        assert_eq!(
            (status, code, message),
            (
                400,
                "ValidationException".to_string(),
                "The nextToken value is not a pagination cursor this operation issued.".to_string()
            ),
            "case {case:?}: a token the listing did not mint names no position to resume from"
        );
    }

    // And the token the listing DID mint is honoured, so the rule above refuses the
    // forged values rather than every value.
    let case = "the minted token";
    let first = list_tasks(&wire, case, &agent_context, None, None, Some(1), None).await;
    let minted = first
        .next_token
        .clone()
        .unwrap_or_else(|| panic!("case {case:?}: a further page must be offered"));
    let second = list_tasks(
        &wire,
        case,
        &agent_context,
        None,
        None,
        Some(1),
        Some(minted),
    )
    .await;
    assert_eq!(
        second.items.len(),
        1,
        "case {case:?}: the token this listing issued must resume the walk, got {:?}",
        second.items
    );
    assert_ne!(
        second.items.first().map(|item| item.id.clone()),
        first.items.first().map(|item| item.id.clone()),
        "case {case:?}: the second page must not repeat the first page's entry"
    );
}

/// One `ListTasks` page, which must be served.
async fn list_tasks(
    wire: &Wire,
    case: &str,
    agent_context_id: &str,
    status: Option<String>,
    task_type: Option<String>,
    max_results: Option<i32>,
    next_token: Option<String>,
) -> ListTasksOutput {
    wire.served(
        case,
        "ListTasks",
        LIST_TASKS_INPUT_SCHEMA,
        &ListTasksInput {
            agent_context_id: agent_context_id.to_string(),
            status,
            r#type: task_type,
            max_results,
            next_token,
        },
        200,
    )
    .await
}

/// The members a `TaskSummary` shares with a read of the whole task, in the order the
/// round-trip row compares them.
#[allow(clippy::type_complexity)]
fn summary_members(
    item: &TaskSummary,
) -> (
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    f64,
    f64,
    Option<String>,
    Option<String>,
) {
    (
        item.id.clone(),
        item.arn.clone(),
        item.agent_context_id.clone(),
        item.r#type.clone(),
        item.status.clone(),
        item.description.clone(),
        seconds(item.created_at),
        seconds(item.updated_at),
        item.status_reason_code.clone(),
        item.status_message.clone(),
    )
}

/// `StartTask` on one agent context, which must be served.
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

/// Read the task until its stored status is one `TaskStatus` calls final. Returns
/// that read, and fails the case when the deadline passes without one — so a row
/// whose expectation is a terminal status cannot be satisfied by a task that never
/// settled.
async fn poll_until_terminal(
    wire: &Wire,
    case: &str,
    agent_context_id: &str,
    task_id: &str,
) -> GetTaskOutput {
    let started = Instant::now();
    while started.elapsed() < DEADLINE {
        let read = get_task(wire, case, agent_context_id, task_id).await;
        if TERMINAL_STATUSES.contains(&read.status.as_str()) {
            return read;
        }
        ::tokio::time::sleep(BETWEEN_LOOKS).await;
    }
    panic!("case {case:?}: task {task_id} never reached a terminal status");
}

/// An agent context this account holds, created over the same wire and waited on
/// until its own creation has settled — the state every task case starts from.
async fn active_agent_context(wire: &Wire, case: &str) -> String {
    let connection = wire.create_connection(case, "task-source").await;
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

/// The import that starts a task of `task_type`: the `TaskInputConfiguration` member
/// the type "is set by".
fn import_of(task_type: &str) -> TaskInputConfiguration {
    match task_type {
        "IMPORT_VERIFIED_QUERIES" => TaskInputConfiguration::importVerifiedQueries(
            ImportVerifiedQueriesTaskConfiguration {
                documents: vec![document("queries.sql", "SQL", "SELECT 1;\n")],
            },
        ),
        "IMPORT_ONTOLOGY" => {
            TaskInputConfiguration::importOntology(ImportOntologyTaskConfiguration {
                ontologies: vec![OntologyReference {
                    ontology_id: "ont-sales".to_string(),
                    ontology_version: None,
                }],
            })
        }
        _ => data_dictionary_import(),
    }
}

/// The smallest data-dictionary import: one document.
fn data_dictionary_import() -> TaskInputConfiguration {
    TaskInputConfiguration::importDataDictionary(ImportDataDictionaryTaskConfiguration {
        documents: vec![document("entities.csv", "CSV", "id\n1\n")],
    })
}

/// One input document carrying `content`.
fn document(name: &str, content_type: &str, content: &str) -> InputDocument {
    InputDocument {
        name: name.to_string(),
        content_type: content_type.to_string(),
        content: content.as_bytes().to_vec(),
    }
}

/// The ARN a task of this account carries — `TaskArn`'s pattern,
/// `…:agent-context/<agentContextId>/task/<taskId>`.
fn expected_task_arn(agent_context_id: &str, task_id: &str) -> String {
    format!(
        "{}/task/{task_id}",
        expected_agent_context_arn(agent_context_id)
    )
}
