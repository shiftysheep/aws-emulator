// SPDX-License-Identifier: CC0-1.0

//! The task an agent context imports with: what `StartTask` persists, and what
//! `GetTask` reports back as the clock moves it along.
//!
//! The rule, from `StartTask`'s own doc: "Starts a task that imports a data
//! dictionary, verified queries, or ontologies into an agent context. The task runs
//! asynchronously and records the changes it makes as change sets. GetTask returns
//! its status." So the start answers a stored task in the transient status
//! `TaskStatus` calls "hasn't started", the task's `type` is the
//! `inputConfiguration` member it was started with, and the change sets it records
//! are reported as its `outputs` and counted in its `statistics` once it finishes.
//!
//! Every wait here is a poll for the CONDITION, not for a duration: the suite looks
//! again until the stored status is terminal or a generous deadline passes, and
//! asserts nothing about how long it took.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use crate::context_wire::{expected_agent_context_arn, mapping, Wire, ACCOUNT, REGION};

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    AccessControlConfig, AccessControlEntry, CreateAgentContextInput, CreateAgentContextOutput,
    GetChangeSetInput, GetChangeSetOutput, GetTaskInput, GetTaskOutput,
    ImportDataDictionaryTaskConfiguration, ImportDataDictionaryTaskSummary,
    ImportOntologyTaskConfiguration, ImportOntologyTaskSummary,
    ImportVerifiedQueriesTaskConfiguration, ImportVerifiedQueriesTaskSummary, InputDocument,
    OntologyReference, OntologyReferenceSummary, StartTaskInput, StartTaskOutput, TaskDocument,
    TaskInputConfiguration, TaskInputConfigurationSummary, TaskOutput, UpdateAgentContextInput,
    UpdateAgentContextOutput, CREATE_AGENT_CONTEXT_INPUT_SCHEMA, GET_CHANGE_SET_INPUT_SCHEMA,
    GET_TASK_INPUT_SCHEMA, START_TASK_INPUT_SCHEMA, UPDATE_AGENT_CONTEXT_INPUT_SCHEMA,
};

/// How long a poll loop keeps looking before it calls a transition lost. Far above
/// the spans the service records, so a loaded or slow host still passes.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long a loop waits between looks.
const BETWEEN_LOOKS: Duration = Duration::from_millis(25);

/// The statuses `TaskStatus` calls final: "A task moves from PENDING to IN_PROGRESS,
/// and then to COMPLETED, FAILED, or CANCELLED."
const TERMINAL_STATUSES: &[&str] = &["COMPLETED", "FAILED", "CANCELLED"];

/// One row of the import table: a request, and what every read of the task it starts
/// must report.
struct Import {
    case: &'static str,
    description: Option<&'static str>,
    /// The description the task reports back — "An empty string is the same as none."
    reported_description: Option<&'static str>,
    input: TaskInputConfiguration,
    /// `type`, which "is set by the `inputConfiguration` member that the task was
    /// started with".
    expected_type: &'static str,
    /// `inputConfiguration`'s summary, where "Each document is returned as its name,
    /// size, and content type, not its content".
    expected_summary: TaskInputConfigurationSummary,
    /// How many documents the task analyses, which an ontology import has none of.
    expected_documents_analyzed: i64,
    /// How many change sets the import writes: one per thing it imports.
    expected_change_sets: usize,
    /// `generatedBy`, the activity the change sets it writes carry.
    expected_activity: &'static str,
}

/// The table: every `TaskInputConfiguration` member the model declares, each with
/// more than one shape of input — the document content types are
/// `DocumentContentType`'s own values
/// (`smithy_query(query="shape",shape="DocumentContentType")`: CSV, JSON, YAML,
/// MARKDOWN, SQL, TXT), and an ontology is named both ways `OntologyIdentifier`
/// accepts.
fn imports() -> Vec<Import> {
    vec![
        Import {
            case: "a data dictionary of one CSV document",
            description: Some("the sales data dictionary"),
            reported_description: Some("the sales data dictionary"),
            input: TaskInputConfiguration::importDataDictionary(
                ImportDataDictionaryTaskConfiguration {
                    documents: vec![document("entities.csv", "CSV", "id,name\n1,orders\n")],
                },
            ),
            expected_type: "IMPORT_DATA_DICTIONARY",
            expected_summary: TaskInputConfigurationSummary::importDataDictionary(
                ImportDataDictionaryTaskSummary {
                    documents: vec![summary("entities.csv", "CSV", "id,name\n1,orders\n")],
                },
            ),
            expected_documents_analyzed: 1,
            expected_change_sets: 1,
            expected_activity: "IMPORT_DATA_DICTIONARY_TASK",
        },
        Import {
            case: "a data dictionary of three documents of different content types",
            description: None,
            reported_description: None,
            input: TaskInputConfiguration::importDataDictionary(
                ImportDataDictionaryTaskConfiguration {
                    documents: vec![
                        document("entities.csv", "CSV", "id\n1\n"),
                        document("glossary.json", "JSON", "{\"orders\":\"the orders table\"}"),
                        document("notes.md", "MARKDOWN", "# Notes\n\nA longer document body.\n"),
                    ],
                },
            ),
            expected_type: "IMPORT_DATA_DICTIONARY",
            expected_summary: TaskInputConfigurationSummary::importDataDictionary(
                ImportDataDictionaryTaskSummary {
                    documents: vec![
                        summary("entities.csv", "CSV", "id\n1\n"),
                        summary("glossary.json", "JSON", "{\"orders\":\"the orders table\"}"),
                        summary("notes.md", "MARKDOWN", "# Notes\n\nA longer document body.\n"),
                    ],
                },
            ),
            expected_documents_analyzed: 3,
            expected_change_sets: 3,
            expected_activity: "IMPORT_DATA_DICTIONARY_TASK",
        },
        Import {
            case: "verified queries as one SQL document, with an empty description",
            description: Some(""),
            reported_description: None,
            input: TaskInputConfiguration::importVerifiedQueries(
                ImportVerifiedQueriesTaskConfiguration {
                    documents: vec![document(
                        "top-orders.sql",
                        "SQL",
                        "select * from orders limit 10;",
                    )],
                },
            ),
            expected_type: "IMPORT_VERIFIED_QUERIES",
            expected_summary: TaskInputConfigurationSummary::importVerifiedQueries(
                ImportVerifiedQueriesTaskSummary {
                    documents: vec![summary(
                        "top-orders.sql",
                        "SQL",
                        "select * from orders limit 10;",
                    )],
                },
            ),
            expected_documents_analyzed: 1,
            expected_change_sets: 1,
            // `Activity.IMPORT_VERIFIED_QUERIES_TASK`: "An IMPORT_VERIFIED_QUERIES
            // task wrote the content."
            expected_activity: "IMPORT_VERIFIED_QUERIES_TASK",
        },
        Import {
            case: "verified queries as two documents",
            description: None,
            reported_description: None,
            input: TaskInputConfiguration::importVerifiedQueries(
                ImportVerifiedQueriesTaskConfiguration {
                    documents: vec![
                        document("a.sql", "SQL", "select 1;"),
                        document("b.txt", "TXT", "a verified query, in prose"),
                    ],
                },
            ),
            expected_type: "IMPORT_VERIFIED_QUERIES",
            expected_summary: TaskInputConfigurationSummary::importVerifiedQueries(
                ImportVerifiedQueriesTaskSummary {
                    documents: vec![
                        summary("a.sql", "SQL", "select 1;"),
                        summary("b.txt", "TXT", "a verified query, in prose"),
                    ],
                },
            ),
            expected_documents_analyzed: 2,
            expected_change_sets: 2,
            expected_activity: "IMPORT_VERIFIED_QUERIES_TASK",
        },
        Import {
            case: "an ontology import naming one ontology by id, with a version",
            description: None,
            reported_description: None,
            input: TaskInputConfiguration::importOntology(ImportOntologyTaskConfiguration {
                ontologies: vec![OntologyReference {
                    ontology_id: "ont-sales".to_string(),
                    ontology_version: Some("1.2.0".to_string()),
                }],
            }),
            expected_type: "IMPORT_ONTOLOGY",
            expected_summary: TaskInputConfigurationSummary::importOntology(
                ImportOntologyTaskSummary {
                    ontologies: vec![OntologyReferenceSummary {
                        ontology_arn: expected_ontology_arn("ont-sales"),
                        ontology_version: Some("1.2.0".to_string()),
                    }],
                },
            ),
            // "The number of input documents that the task has analyzed": an
            // ontology import carries no documents.
            expected_documents_analyzed: 0,
            expected_change_sets: 1,
            expected_activity: "IMPORT_ONTOLOGY_TASK",
        },
        Import {
            case: "an ontology import of two ontologies, one of them named by ARN",
            description: None,
            reported_description: None,
            input: TaskInputConfiguration::importOntology(ImportOntologyTaskConfiguration {
                ontologies: vec![
                    OntologyReference {
                        ontology_id: "ont-sales".to_string(),
                        ontology_version: None,
                    },
                    OntologyReference {
                        ontology_id: expected_ontology_arn("ont-support"),
                        ontology_version: None,
                    },
                ],
            }),
            expected_type: "IMPORT_ONTOLOGY",
            expected_summary: TaskInputConfigurationSummary::importOntology(
                ImportOntologyTaskSummary {
                    ontologies: vec![
                        OntologyReferenceSummary {
                            ontology_arn: expected_ontology_arn("ont-sales"),
                            ontology_version: None,
                        },
                        OntologyReferenceSummary {
                            ontology_arn: expected_ontology_arn("ont-support"),
                            ontology_version: None,
                        },
                    ],
                },
            ),
            expected_documents_analyzed: 0,
            expected_change_sets: 2,
            expected_activity: "IMPORT_ONTOLOGY_TASK",
        },
    ]
}

/// Every import the model declares starts a PENDING task that the clock moves to
/// COMPLETED, with one change set recorded per thing it imported.
#[tokio::test]
async fn an_import_starts_a_pending_task_that_completes_with_a_change_set_per_import() {
    let wire = Wire::new();
    let agent_context = active_agent_context(&wire, "the agent context every import runs in").await;
    let table = imports();

    // The tasks are independent, so they are all started before any is waited on.
    let mut started = Vec::new();
    for import in &table {
        let case = import.case;
        let answer: StartTaskOutput = wire
            .served(
                case,
                "StartTask",
                START_TASK_INPUT_SCHEMA,
                &StartTaskInput {
                    agent_context_id: agent_context.clone(),
                    client_token: None,
                    description: import.description.map(str::to_string),
                    input_configuration: import.input.clone(),
                    access_control_config: None,
                },
                200,
            )
            .await;

        assert!(
            answer.id.starts_with("task-"),
            "case {case:?}: the task is reported by its own id, got {:?}",
            answer.id
        );
        assert_eq!(
            answer.arn,
            expected_task_arn(&agent_context, &answer.id),
            "case {case:?}: the task's ARN names the agent context that holds it, got {:?}",
            answer.arn
        );
        assert_eq!(
            answer.agent_context_id, agent_context,
            "case {case:?}: the task reports the agent context it imports into, got {:?}",
            answer.agent_context_id
        );
        assert_eq!(
            answer.r#type, import.expected_type,
            "case {case:?}: the type is set by the inputConfiguration member, got {:?}",
            answer.r#type
        );
        assert_eq!(
            answer.status, "PENDING",
            "case {case:?}: a task that has not started reads PENDING, got {:?}",
            answer.status
        );
        assert_eq!(
            answer.description.as_deref(),
            import.reported_description,
            "case {case:?}: expected the stored description {:?}, got {:?}",
            import.reported_description,
            answer.description
        );
        assert_eq!(
            answer.created_at.as_secs_f64(),
            answer.updated_at.as_secs_f64(),
            "case {case:?}: updatedAt is equal to createdAt until the task first changes"
        );
        assert!(
            answer.outputs.is_none(),
            "case {case:?}: outputs are set when the task finishes, got {:?}",
            answer.outputs
        );
        assert_eq!(
            counts(answer.statistics.clone()),
            (0, 0, 0),
            "case {case:?}: nothing is analysed or written before the task runs, got {:?}",
            answer.statistics
        );
        assert_eq!(
            format!("{:?}", answer.input_configuration),
            format!("{:?}", import.expected_summary),
            "case {case:?}: expected the summary {:?}, got {:?}",
            import.expected_summary,
            answer.input_configuration
        );

        // A caller reading straight after the start still sees the transient status.
        let read = get_task(&wire, case, &agent_context, &answer.id).await;
        assert_eq!(
            read.status, "PENDING",
            "case {case:?}: the read taken straight away reports the stored transient status, \
             got {:?}",
            read.status
        );
        assert_eq!(
            read.id, answer.id,
            "case {case:?}: the read answers the task the start created, got {:?}",
            read.id
        );

        started.push((import, answer));
    }

    let mut every_change_set: BTreeSet<String> = BTreeSet::new();
    for (import, answer) in started {
        let case = import.case;
        let finished = poll_until_terminal(&wire, case, &agent_context, &answer.id).await;
        assert_eq!(
            finished.status, "COMPLETED",
            "case {case:?}: the transition the start recorded must fall due, got {:?} ({:?})",
            finished.status, finished.status_message
        );
        assert!(
            finished.status_reason_code.is_none(),
            "case {case:?}: statusReasonCode is present only when status is FAILED, got {:?}",
            finished.status_reason_code
        );
        assert!(
            finished.updated_at.as_secs_f64() > finished.created_at.as_secs_f64(),
            "case {case:?}: the status change moves updatedAt past createdAt, got {:?} and {:?}",
            finished.updated_at,
            finished.created_at
        );
        assert_eq!(
            format!("{:?}", finished.input_configuration),
            format!("{:?}", import.expected_summary),
            "case {case:?}: the input summary survives the task's run, got {:?}",
            finished.input_configuration
        );

        let written = change_set_ids(case, finished.outputs.clone());
        assert_eq!(
            written.len(),
            import.expected_change_sets,
            "case {case:?}: expected {} change set(s) in the outputs, got {written:?}",
            import.expected_change_sets
        );
        for id in &written {
            assert!(
                id.starts_with("cs-"),
                "case {case:?}: a change set is reported by its own id, got {id:?}"
            );
            assert!(
                every_change_set.insert(id.clone()),
                "case {case:?}: every change set is written once, got {id:?} twice"
            );
            // The change set the task reports is one this account really holds: the
            // agent context it wrote to answers for it.
            let change_set = get_change_set(&wire, case, &agent_context, id).await;
            assert_eq!(
                change_set.status, "PUBLISHED",
                "case {case:?}: a finished task's change set has been applied, got {:?}",
                change_set.status
            );
            assert_eq!(
                change_set.agent_context_id, agent_context,
                "case {case:?}: the change set reports the agent context it wrote to, got {:?}",
                change_set.agent_context_id
            );
            assert_eq!(
                change_set.generated_by.as_deref(),
                Some(import.expected_activity),
                "case {case:?}: expected the activity {:?}, got {:?}",
                import.expected_activity,
                change_set.generated_by
            );
            assert_eq!(
                change_set.access_control.as_deref(),
                Some("NO_ACL"),
                "case {case:?}: content every reader of the agent context can see is NO_ACL, \
                 got {:?}",
                change_set.access_control
            );
            // "The number increases by one on each edit and each status change": the
            // change set was created at version 1 and applied once.
            assert_eq!(
                change_set.change_set_version, 2,
                "case {case:?}: expected the version to move with the status, got {}",
                change_set.change_set_version
            );
        }
        let created = i64::try_from(import.expected_change_sets).expect("a small count");
        assert_eq!(
            counts(finished.statistics.clone()),
            (import.expected_documents_analyzed, created, created),
            "case {case:?}: expected the final counts, got {:?}",
            finished.statistics
        );
    }
}

/// A task is held under the agent context it imports into, so a read is refused for
/// any reference this account does not hold — an unknown agent context, an unknown
/// task, or a task read under another agent context — and every one of those refusals
/// names the task the request addressed.
#[tokio::test]
async fn a_task_read_is_refused_for_a_reference_this_account_does_not_hold() {
    let wire = Wire::new();
    let case = "a task this account holds";
    let agent_context = active_agent_context(&wire, case).await;
    let other_context = active_agent_context(&wire, "another agent context").await;
    let task: StartTaskOutput = wire
        .served(
            case,
            "StartTask",
            START_TASK_INPUT_SCHEMA,
            &smallest_import(&agent_context),
            200,
        )
        .await;

    // An id no agent context of this account was ever minted under.
    let unknown_context = "ac-00000000000000000000000000000000";
    let unknown_task = "task-00000000000000000000000000000000";

    let rows: &[(&str, &str, &str, String)] = &[
        (
            "an unknown agent context",
            unknown_context,
            &task.id,
            format!("No task {} in agent context {unknown_context}.", task.id),
        ),
        (
            "an unknown task under an agent context this account holds",
            &agent_context,
            unknown_task,
            format!("No task {unknown_task} in agent context {agent_context}."),
        ),
        (
            "a task read under another agent context",
            &other_context,
            &task.id,
            format!("No task {} in agent context {other_context}.", task.id),
        ),
    ];

    for (case, agent_context_id, task_id, expected) in rows {
        let (status, code, message) = wire
            .refused(
                case,
                "GetTask",
                GET_TASK_INPUT_SCHEMA,
                &GetTaskInput {
                    agent_context_id: (*agent_context_id).to_string(),
                    task_id: (*task_id).to_string(),
                },
            )
            .await;
        assert_eq!(
            status, 404,
            "case {case:?}: a reference this account does not hold is a 404, got {status}"
        );
        assert_eq!(
            code, "ResourceNotFoundException",
            "case {case:?}: expected the modelled code, got {code:?}"
        );
        assert_eq!(
            message, *expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // The same reference refuses the start of a task, which addresses the agent
    // context it would import into.
    let (status, code, message) = wire
        .refused(
            "a start naming an unknown agent context",
            "StartTask",
            START_TASK_INPUT_SCHEMA,
            &smallest_import(unknown_context),
        )
        .await;
    assert_eq!(
        (status, code.as_str()),
        (404, "ResourceNotFoundException"),
        "case \"a start naming an unknown agent context\": expected the modelled 404, got \
         {status} {code:?}"
    );
    assert_eq!(
        message,
        format!(
            "Agent context not found: {}",
            expected_agent_context_arn(unknown_context)
        ),
        "case \"a start naming an unknown agent context\": expected the one sentence, got \
         {message:?}"
    );
}

/// A change set is held under the agent context it wrote to, so a read of one is
/// refused for any reference this account does not hold — and the refusal names the
/// change set the request addressed, whichever half of the reference missed.
#[tokio::test]
async fn a_change_set_read_is_refused_for_a_reference_this_account_does_not_hold() {
    let wire = Wire::new();
    let case = "an agent context this account holds";
    let agent_context = active_agent_context(&wire, case).await;

    // An id no change set of this account was ever minted under.
    let unknown_change_set = "cs-00000000000000000000000000000000";
    let unknown_context = "ac-00000000000000000000000000000000";

    let rows: &[(&str, &str, String)] = &[
        (
            "an unknown change set under an agent context this account holds",
            &agent_context,
            format!("ChangeSet not found: {unknown_change_set}"),
        ),
        (
            "an unknown agent context",
            unknown_context,
            format!("ChangeSet not found: {unknown_change_set}"),
        ),
    ];

    for (case, agent_context_id, expected) in rows {
        let (status, code, message) = wire
            .refused(
                case,
                "GetChangeSet",
                GET_CHANGE_SET_INPUT_SCHEMA,
                &GetChangeSetInput {
                    agent_context_id: (*agent_context_id).to_string(),
                    change_set_id: unknown_change_set.to_string(),
                },
            )
            .await;
        assert_eq!(
            (status, code.as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected the modelled 404, got {status} {code:?}"
        );
        assert_eq!(
            message, *expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// A request that addresses a resource HELD UNDER an agent context — a change set, a
/// task — is refused about that resource, named by the id the request carried,
/// whichever half of the reference this account does not hold. The parent lookup
/// decides whether the addressed resource is reachable; it never substitutes a
/// refusal about the parent.
///
/// The rows differ along the resource KIND (change set, task), the OPERATION that
/// resolves it, which half of the reference misses (the addressed resource, its
/// parent, or both — including a resource this account holds, addressed under
/// another agent context) and the FORM the parent identifier was sent in, both of
/// which `AgentContextIdentifier`'s pattern accepts.
#[tokio::test]
async fn a_not_found_names_the_resource_the_request_addressed_not_its_parent() {
    let wire = Wire::new();
    let case = "the agent context that holds them";
    let agent_context = active_agent_context(&wire, case).await;
    let other_context = active_agent_context(&wire, "another agent context").await;
    let started: StartTaskOutput = wire
        .served(
            case,
            "StartTask",
            START_TASK_INPUT_SCHEMA,
            &smallest_import(&agent_context),
            200,
        )
        .await;
    let finished = poll_until_terminal(&wire, case, &agent_context, &started.id).await;
    let held_change_set = change_set_ids(case, finished.outputs.clone())
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: the finished task wrote one change set"));

    // The reference this account DOES hold still reads back, so the rows below assert
    // a refusal about a resource that is genuinely unreachable, not a broken read.
    let served = get_change_set(&wire, case, &agent_context, &held_change_set).await;
    assert_eq!(
        served.id, held_change_set,
        "case {case:?}: the change set the task wrote reads back, got {:?}",
        served.id
    );

    // Ids no resource of this account was ever minted under.
    let unknown_context = "ac-00000000000000000000000000000000";
    let unknown_change_set = "cs-00000000000000000000000000000000";
    let unknown_task = "task-00000000000000000000000000000000";

    let change_set_rows: &[(&str, String, &str)] = &[
        (
            "an unknown change set under an agent context this account holds",
            agent_context.clone(),
            unknown_change_set,
        ),
        (
            "an unknown change set under that agent context's ARN form",
            expected_agent_context_arn(&agent_context),
            unknown_change_set,
        ),
        (
            "an unknown change set under an agent context this account does not hold",
            unknown_context.to_string(),
            unknown_change_set,
        ),
        (
            "an unknown change set under the ARN form of an agent context this account does \
             not hold",
            expected_agent_context_arn(unknown_context),
            unknown_change_set,
        ),
        (
            "a change set this account holds, addressed under an agent context it does not hold",
            unknown_context.to_string(),
            &held_change_set,
        ),
        (
            "a change set this account holds, addressed under another agent context",
            other_context.clone(),
            &held_change_set,
        ),
    ];

    for (case, agent_context_id, change_set_id) in change_set_rows {
        let (status, code, message) = wire
            .refused(
                case,
                "GetChangeSet",
                GET_CHANGE_SET_INPUT_SCHEMA,
                &GetChangeSetInput {
                    agent_context_id: agent_context_id.clone(),
                    change_set_id: (*change_set_id).to_string(),
                },
            )
            .await;
        let expected = format!("ChangeSet not found: {change_set_id}");
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (404, "ResourceNotFoundException", expected.as_str()),
            "case {case:?}: expected the modelled 404 stating {expected:?}, got \
             ({status}, {code:?}, {message:?})"
        );
    }

    // The same rule for the other resource an agent context holds. A task's sentence
    // names the pair that addresses it, so each row also states the agent context the
    // sentence reports — the id the identifier carries, in either form.
    let task_rows: &[(&str, String, &str, &str)] = &[
        (
            "an unknown task under an agent context this account holds",
            agent_context.clone(),
            unknown_task,
            &agent_context,
        ),
        (
            "an unknown task under that agent context's ARN form",
            expected_agent_context_arn(&agent_context),
            unknown_task,
            &agent_context,
        ),
        (
            "an unknown task under an agent context this account does not hold",
            unknown_context.to_string(),
            unknown_task,
            unknown_context,
        ),
        (
            "a task this account holds, addressed under an agent context it does not hold",
            unknown_context.to_string(),
            &started.id,
            unknown_context,
        ),
        (
            "a task this account holds, addressed under the ARN form of an agent context it \
             does not hold",
            expected_agent_context_arn(unknown_context),
            &started.id,
            unknown_context,
        ),
        (
            "a task this account holds, addressed under another agent context",
            other_context.clone(),
            &started.id,
            &other_context,
        ),
    ];

    for (case, agent_context_id, task_id, named_context) in task_rows {
        let (status, code, message) = wire
            .refused(
                case,
                "GetTask",
                GET_TASK_INPUT_SCHEMA,
                &GetTaskInput {
                    agent_context_id: agent_context_id.clone(),
                    task_id: (*task_id).to_string(),
                },
            )
            .await;
        let expected = format!("No task {task_id} in agent context {named_context}.");
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (404, "ResourceNotFoundException", expected.as_str()),
            "case {case:?}: expected the modelled 404 stating {expected:?}, got \
             ({status}, {code:?}, {message:?})"
        );
    }
}

/// `accessControlConfig` "supports only one entry: ALLOW with principalId *, so that
/// every reader of the agent context can see it. If you omit it or send no entries,
/// AWS Context uses that entry. If you name any other principal, include a DENY
/// entry, or send more than one entry, the request fails with ValidationException,
/// and no task is started."
#[tokio::test]
async fn an_access_control_config_other_than_allow_everyone_is_refused() {
    let wire = Wire::new();
    let agent_context = active_agent_context(&wire, "the agent context the entries are sent to")
        .await;

    let refused: &[(&str, AccessControlConfig)] = &[
        (
            "a DENY entry",
            AccessControlConfig {
                access_control_list: Some(vec![entry("DENY", "*")]),
            },
        ),
        (
            "an ALLOW entry naming another principal",
            AccessControlConfig {
                access_control_list: Some(vec![entry("ALLOW", "user-1")]),
            },
        ),
        (
            "more than one entry",
            AccessControlConfig {
                access_control_list: Some(vec![entry("ALLOW", "*"), entry("ALLOW", "*")]),
            },
        ),
        (
            "the supported entry beside a DENY one",
            AccessControlConfig {
                access_control_list: Some(vec![entry("ALLOW", "*"), entry("DENY", "user-1")]),
            },
        ),
    ];

    for (case, config) in refused {
        let (status, code, message) = wire
            .refused(
                case,
                "StartTask",
                START_TASK_INPUT_SCHEMA,
                &StartTaskInput {
                    access_control_config: Some(config.clone()),
                    ..smallest_import(&agent_context)
                },
            )
            .await;
        assert_eq!(
            (status, code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: an unsupported entry is refused as invalid, got {status} {code:?}"
        );
        assert_eq!(
            message, "accessControlConfig supports only one entry: ALLOW with principalId *.",
            "case {case:?}: expected the member's own rule, got {message:?}"
        );
    }

    let served: &[(&str, Option<AccessControlConfig>)] = &[
        ("an omitted accessControlConfig", None),
        (
            "no entries",
            Some(AccessControlConfig {
                access_control_list: Some(Vec::new()),
            }),
        ),
        (
            "the one supported entry",
            Some(AccessControlConfig {
                access_control_list: Some(vec![entry("ALLOW", "*")]),
            }),
        ),
    ];

    for (case, config) in served {
        let answer: StartTaskOutput = wire
            .served(
                case,
                "StartTask",
                START_TASK_INPUT_SCHEMA,
                &StartTaskInput {
                    access_control_config: config.clone(),
                    ..smallest_import(&agent_context)
                },
                200,
            )
            .await;
        assert_eq!(
            answer.status, "PENDING",
            "case {case:?}: the supported entry starts a task, got {:?}",
            answer.status
        );
    }
}

/// `clientToken`: "A unique, case-sensitive identifier that you provide to ensure
/// that the request completes no more than one time … If you reuse a token on the
/// same agent context with different parameters, the request fails with
/// ValidationException."
#[tokio::test]
async fn a_reused_client_token_replays_the_task_it_started() {
    let wire = Wire::new();
    let case = "a retried start";
    let agent_context = active_agent_context(&wire, case).await;
    let token = "a-client-token";
    let request = StartTaskInput {
        client_token: Some(token.to_string()),
        description: Some("the first request".to_string()),
        ..smallest_import(&agent_context)
    };

    let first: StartTaskOutput = wire
        .served(case, "StartTask", START_TASK_INPUT_SCHEMA, &request, 200)
        .await;
    let replayed: StartTaskOutput = wire
        .served(case, "StartTask", START_TASK_INPUT_SCHEMA, &request, 200)
        .await;
    assert_eq!(
        replayed.id, first.id,
        "case {case:?}: the retry answers the task the first request created, got {:?}",
        replayed.id
    );
    assert_eq!(
        replayed.created_at.as_secs_f64(),
        first.created_at.as_secs_f64(),
        "case {case:?}: the replayed task is the stored one, not a second start"
    );

    let case = "the same token carrying different parameters";
    let (status, code, message) = wire
        .refused(
            case,
            "StartTask",
            START_TASK_INPUT_SCHEMA,
            &StartTaskInput {
                description: Some("another request".to_string()),
                ..request.clone()
            },
        )
        .await;
    assert_eq!(
        (status, code.as_str()),
        (400, "ValidationException"),
        "case {case:?}: a token reused for a different request is refused, got {status} {code:?}"
    );
    assert_eq!(
        message,
        "Invalid value for `clientToken`: the clientToken was already used with a different \
         request. Reuse a token only to retry an identical request; send a new token to start a \
         different task.",
        "case {case:?}: expected the sentence stating the rule, got {message:?}"
    );

    let case = "another token carrying the same parameters";
    let second: StartTaskOutput = wire
        .served(
            case,
            "StartTask",
            START_TASK_INPUT_SCHEMA,
            &StartTaskInput {
                client_token: Some("another-client-token".to_string()),
                ..request.clone()
            },
            200,
        )
        .await;
    assert_ne!(
        second.id, first.id,
        "case {case:?}: a token this account has not seen starts its own task"
    );

    // "The token is scoped to your account and the agent context": the same token on
    // another agent context is one that scope has not seen.
    let case = "the same token on another agent context";
    let other_context = active_agent_context(&wire, case).await;
    let elsewhere: StartTaskOutput = wire
        .served(
            case,
            "StartTask",
            START_TASK_INPUT_SCHEMA,
            &StartTaskInput {
                agent_context_id: other_context.clone(),
                ..request
            },
            200,
        )
        .await;
    assert_ne!(
        elsewhere.id, first.id,
        "case {case:?}: the token is scoped to one agent context, got the other's task"
    );
    assert_eq!(
        elsewhere.agent_context_id, other_context,
        "case {case:?}: the task is started on the agent context the request named, got {:?}",
        elsewhere.agent_context_id
    );
}

/// `TaskStatusReasonCode.GRAPH_NOT_ACTIVE`: "The agent context was deleted, or was
/// not yet available, while the task ran." A task whose agent context is not ACTIVE
/// at the instant it starts running ends FAILED, and writes nothing.
#[tokio::test]
async fn a_task_whose_agent_context_is_not_available_when_it_runs_fails() {
    let wire = Wire::new();
    let case = "a task started just before its agent context is updated";
    let agent_context = active_agent_context(&wire, case).await;

    let started: StartTaskOutput = wire
        .served(
            case,
            "StartTask",
            START_TASK_INPUT_SCHEMA,
            &smallest_import(&agent_context),
            200,
        )
        .await;
    // `AgentContextStatus.UPDATING`: the agent context is not ACTIVE again until its
    // own transition falls due, which is after the task's — so the task starts
    // running while the agent context is unavailable.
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

    let failed = poll_until_terminal(&wire, case, &agent_context, &started.id).await;
    assert_eq!(
        failed.status, "FAILED",
        "case {case:?}: a task that cannot reach its agent context fails, got {:?}",
        failed.status
    );
    assert_eq!(
        failed.status_reason_code.as_deref(),
        Some("GRAPH_NOT_ACTIVE"),
        "case {case:?}: expected the modelled reason code, got {:?}",
        failed.status_reason_code
    );
    assert_eq!(
        failed.status_message,
        Some(format!(
            "Agent context {agent_context} was deleted, or was not yet available, while the \
             task ran."
        )),
        "case {case:?}: expected the reason the task failed, got {:?}",
        failed.status_message
    );
    assert!(
        failed.outputs.is_none(),
        "case {case:?}: a task that never ran wrote nothing, got {:?}",
        failed.outputs
    );
    assert_eq!(
        counts(failed.statistics.clone()),
        (0, 0, 0),
        "case {case:?}: a task that never ran analysed and wrote nothing, got {:?}",
        failed.statistics
    );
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

/// `GetChangeSet` on one change set, which must be served.
async fn get_change_set(
    wire: &Wire,
    case: &str,
    agent_context_id: &str,
    change_set_id: &str,
) -> GetChangeSetOutput {
    wire.served(
        case,
        "GetChangeSet",
        GET_CHANGE_SET_INPUT_SCHEMA,
        &GetChangeSetInput {
            agent_context_id: agent_context_id.to_string(),
            change_set_id: change_set_id.to_string(),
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
        if TERMINAL_STATUSES.contains(&read.status.as_str()) || started.elapsed() >= DEADLINE {
            return read;
        }
        ::tokio::time::sleep(BETWEEN_LOOKS).await;
    }
}

/// The smallest well-formed `StartTask` request: one document, and nothing beyond the
/// two `@required` members.
fn smallest_import(agent_context_id: &str) -> StartTaskInput {
    StartTaskInput {
        agent_context_id: agent_context_id.to_string(),
        client_token: None,
        description: None,
        input_configuration: TaskInputConfiguration::importDataDictionary(
            ImportDataDictionaryTaskConfiguration {
                documents: vec![document("entities.csv", "CSV", "id\n1\n")],
            },
        ),
        access_control_config: None,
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

/// The same document as a read reports it: its name, size and content type.
fn summary(name: &str, content_type: &str, content: &str) -> TaskDocument {
    TaskDocument {
        name: name.to_string(),
        size_bytes: i64::try_from(content.len()).expect("a small document"),
        content_type: content_type.to_string(),
    }
}

/// One `accessControlConfig` entry.
fn entry(access: &str, principal_id: &str) -> AccessControlEntry {
    AccessControlEntry {
        access: access.to_string(),
        principal_id: principal_id.to_string(),
        principal_type: None,
    }
}

/// A task's three statistics, as a tuple so one assertion covers them all.
fn counts(statistics: Option<context::ops::types::TaskStatistics>) -> (i64, i64, i64) {
    let statistics = statistics.unwrap_or_default();
    (
        statistics.number_of_documents_analyzed.unwrap_or_default(),
        statistics.number_of_change_sets_created.unwrap_or_default(),
        statistics
            .number_of_change_sets_auto_approved
            .unwrap_or_default(),
    )
}

/// The change set each of a task's outputs names, in the order reported.
fn change_set_ids(case: &str, outputs: Option<Vec<TaskOutput>>) -> Vec<String> {
    outputs
        .unwrap_or_else(|| panic!("case {case:?}: a finished task reports its outputs"))
        .into_iter()
        .map(|output| match output {
            TaskOutput::changeSet(reference) => reference.change_set_id,
        })
        .collect()
}

/// The ARN a task of this account carries.
fn expected_task_arn(agent_context_id: &str, task_id: &str) -> String {
    format!("arn:aws:context:{REGION}:{ACCOUNT}:agent-context/{agent_context_id}/task/{task_id}")
}

/// The ARN an ontology of this account carries.
fn expected_ontology_arn(ontology_id: &str) -> String {
    format!("arn:aws:context:{REGION}:{ACCOUNT}:ontology/{ontology_id}")
}
