// SPDX-License-Identifier: CC0-1.0

//! The TEXT Entity Resolution puts in a response `message`.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a
//! restJson1 request signed for the `entityresolution` signing name, through the
//! harness the sibling `schema_mapping_workflow_lifecycle` suite owns — so what is
//! asserted is the body an AWS SDK client would parse.
//!
//! The rule under test: each message this service returns — the @required `message`
//! member of a `Delete*` output, and the `message` of a `ResourceNotFoundException`
//! or `ConflictException` — is that OPERATION'S OWN text, naming the resource TYPE as
//! the API spells it (`SchemaMapping`, `MatchingWorkflow`, `IdNamespace`) and
//! substituting a name only where that operation's template includes one: the requested
//! `@httpLabel` for the `Delete*` not-found texts, the requested `jobId` for the ID
//! mapping job reader's, and the REFERENCING workflow read out of
//! the store for the in-use conflict, which is what tells a caller which workflow blocks
//! the delete. For a path whose text carries no name it is INVARIANT over the name, the
//! size and the shape of the resource; and the wording is per-operation, so
//! `GetMatchingWorkflow`'s not-found text, `DeleteMatchingWorkflow`'s and
//! `StartMatchingJob`'s are three different strings, and two `Delete*` success texts
//! need not even share their capitalization. The paths that address a workflow's JOBS
//! answer the sentence form for an absent workflow, invariant over the form of the
//! `workflowName` label and over the page the caller asked for.
//!
//! The second rule under test, over the `message` of the `ValidationException` (400) a
//! request is refused with before any handler runs: the clause inside the one validation
//! envelope states the member path and the value the REQUEST carried, and its
//! requirement half states the constraint as this service publishes it — a `@pattern`
//! requirement quotes the model's expression WITHOUT the `^`…`$` pair the model wrote
//! around it, and a `@length` requirement quotes the whole value the request sent,
//! however long, with none of the framework's own elision of it (a byte-bounded prefix
//! plus `... [<n> bytes]`) in the sentence.
//!
//! Each table row differs along what the rule generalises over: the resource name
//! (every character class the modelled `EntityName` pattern `^[a-zA-Z_0-9-]*$`
//! admits, at the modelled `length` minimum of 1 and maximum of 255) and the size of
//! the record the call touches (the modelled minimum of two mapped input fields
//! through a wide one, one input source through several). The recorded request is one
//! row of these.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::id_mapping_workflow_lifecycle::{
    create_id_mapping_workflow, get_id_mapping_workflow, list_id_mapping_jobs, rule_based,
    ATTRIBUTE_MATCHING_MODELS, ID_NAMESPACE_TYPES, RECORD_MATCHING_MODELS, RULE_DEFINITION_TYPES,
};
use crate::matching_job_lifecycle::start_matching_job;
use crate::schema_mapping_workflow_lifecycle::{
    assert_error_shape, expected_arn, glue_table_arn, role_arn, string_member, Emulator, Reply,
};

/// The message AWS returns for each path, as a literal here so this suite pins the
/// text independently of the constants the service crate declares.
const SCHEMA_MAPPING_DELETED: &str = "SchemaMapping Deleted.";
const SCHEMA_MAPPING_NOT_FOUND: &str = "SchemaMapping does not exist";
const SCHEMA_MAPPING_ALREADY_EXISTS: &str = "SchemaMapping already exists.";
const MATCHING_WORKFLOW_DELETED: &str = "MatchingWorkflow deleted.";
/// `DeleteIdMappingWorkflow`'s success text, as AWS words it: the resource type the API
/// uses with a LOWERCASE `deleted.`, the same form as [`MATCHING_WORKFLOW_DELETED`] and
/// [`ID_NAMESPACE_DELETED`] and NOT the casing of [`SCHEMA_MAPPING_DELETED`].
const ID_MAPPING_WORKFLOW_DELETED: &str = "IdMappingWorkflow deleted.";
const MATCHING_WORKFLOW_NOT_FOUND: &str = "MatchingWorkflow Not Found";
const MATCHING_WORKFLOW_ALREADY_EXISTS: &str = "MatchingWorkflow already exists.";
/// The not-found text the ID-namespace READERS answer, as the recorded corpus shows
/// it: a CONSTANT that names no namespace, in the same `<ResourceType> Not Found` form
/// as [`MATCHING_WORKFLOW_NOT_FOUND`]. The DELETE path is worded differently (see
/// [`delete_id_namespace_not_found`]).
const ID_NAMESPACE_NOT_FOUND: &str = "IdNamespace Not Found";
/// `DeleteIdNamespace`'s success text, as AWS words it — `deleted` lowercase, which is
/// not the casing of [`SCHEMA_MAPPING_DELETED`].
const ID_NAMESPACE_DELETED: &str = "IdNamespace deleted.";
/// `StartMatchingJob`'s not-found text, as AWS words it for the START path: a sentence
/// spelling the resource `Workflow`, which is NOT the reader's
/// [`MATCHING_WORKFLOW_NOT_FOUND`] for the very same missing workflow.
const START_MATCHING_JOB_WORKFLOW_NOT_FOUND: &str = "Workflow not found.";
/// `ListIdMappingJobs`'s not-found text, as AWS words it for the jobs collection of an
/// ID mapping workflow: the same sentence form the START paths answer, spelling the
/// resource `Workflow`, and NOT the workflow reader's
/// [`ID_MAPPING_WORKFLOW_NOT_FOUND`] for the very same missing workflow.
const LIST_ID_MAPPING_JOBS_WORKFLOW_NOT_FOUND: &str = "Workflow not found.";
/// `GetIdMappingWorkflow`'s own not-found text: the READER form, which names the
/// resource type the API spells for an ID mapping workflow.
const ID_MAPPING_WORKFLOW_NOT_FOUND: &str = "IdMappingWorkflow Not Found";

/// A DELETE path's text is a template over the request: the `@httpLabel` the caller
/// asked for is substituted into it.
fn delete_matching_workflow_not_found(workflow_name: &str) -> String {
    format!("MatchingWorkflow {workflow_name} does not exist")
}

/// The same template for the ID-namespace delete.
fn delete_id_namespace_not_found(id_namespace_name: &str) -> String {
    format!("IdNamespace {id_namespace_name} does not exist")
}

/// The in-use conflict's text is a template over the STORE: the matching workflow whose
/// `inputSourceConfig` still names the schema mapping is substituted into it.
fn schema_mapping_in_use(workflow_name: &str) -> String {
    format!("SchemaMapping associated with Matching Workflow: {workflow_name}")
}

/// One resource name plus the size of the record it is used with: the two things the
/// rule says the message text does not depend on.
struct NameCase {
    case: &'static str,
    name: String,
    /// How many `mappedInputFields` the schema mapping carries (the modelled
    /// `SchemaInputAttributes` `length` is 2..60), and how many `inputSourceConfig`
    /// entries the workflow carries (modelled `length` 1..20).
    fields: usize,
    sources: usize,
}

/// The table: `EntityName` over letters, digits, `_` and `-`, at the modelled length
/// minimum of 1 and maximum of 255, each paired with a different record size.
fn name_cases() -> Vec<NameCase> {
    vec![
        NameCase {
            case: "a single-letter name at the modelled length minimum",
            name: "a".to_string(),
            fields: 2,
            sources: 1,
        },
        NameCase {
            case: "mixed case letters",
            name: "Customers".to_string(),
            fields: 5,
            sources: 2,
        },
        NameCase {
            case: "underscore, hyphen and digits together",
            name: "crm_people-1".to_string(),
            fields: 3,
            sources: 3,
        },
        NameCase {
            case: "a digits-only name",
            name: "0".to_string(),
            fields: 2,
            sources: 1,
        },
        NameCase {
            case: "every character class the modelled pattern admits",
            name: "UPPER_lower-123".to_string(),
            fields: 12,
            sources: 4,
        },
        NameCase {
            case: "a name at the modelled length maximum of 255",
            name: "n".repeat(255),
            fields: 60,
            sources: 1,
        },
    ]
}

/// A `CreateSchemaMapping` request for `name` with `fields` mapped input fields.
fn schema_request(name: &str, fields: usize) -> Value {
    let mapped: Vec<Value> = (0..fields)
        .map(|index| {
            if index == 0 {
                json!({ "fieldName": "id", "type": "UNIQUE_ID" })
            } else {
                json!({ "fieldName": format!("col_{index}"), "type": "STRING" })
            }
        })
        .collect();
    json!({ "schemaName": name, "mappedInputFields": Value::Array(mapped) })
}

/// A `CreateMatchingWorkflow` request for `name` whose `inputSourceConfig` references
/// `schemas` (`InputSource$schemaName` is a workflow's reference to a schema mapping).
fn workflow_request(name: &str, schemas: &[String]) -> Value {
    let sources: Vec<Value> = schemas
        .iter()
        .map(|schema| {
            json!({
                "inputSourceARN": glue_table_arn("customers"),
                "schemaName": schema,
            })
        })
        .collect();
    json!({
        "workflowName": name,
        "inputSourceConfig": Value::Array(sources),
        "outputSourceConfig": [{
            "outputS3Path": "s3://er-output/messages",
            "output": [{ "name": "id" }],
        }],
        "resolutionTechniques": { "resolutionType": "ML_MATCHING" },
        "roleArn": role_arn(),
    })
}

/// The schema mappings a workflow of `case` references, created first so the
/// workflow's `inputSourceConfig` points at records that exist.
async fn create_referenced_schemas(emulator: &Emulator, case: &NameCase) -> Vec<String> {
    let mut created = Vec::new();
    for index in 0..case.sources {
        let schema = format!("{}-src{index}", &case.name[..case.name.len().min(200)]);
        let reply = emulator
            .create_schema_mapping(&schema_request(&schema, case.fields))
            .await;
        assert_eq!(
            reply.status, 200,
            "case {:?}: the referenced schema mapping {schema:?} must be created, got {reply:?}",
            case.case
        );
        created.push(schema);
    }
    created
}

/// Assert `reply` is the modelled client failure `code` with `status` and carries
/// exactly `message`. The status/code half is the harness's shared assertion.
fn assert_error(case: &str, reply: &Reply, status: u16, code: &str, message: &str) {
    assert_error_shape(case, reply, status, code);
    assert_eq!(
        string_member(&reply.body, "message"),
        message,
        "case {case:?}: expected the message {message:?}, got {:?}",
        reply.body
    );
}

/// The paging query strings the jobs listing is asked with. `maxResults` is modelled
/// `range 1..25`, so the two bounds and "no bound at all" are the forms a caller sends;
/// a `nextToken` is among them too, because the workflow the path names is resolved
/// before any pagination state is interpreted, so a token changes none of this text.
const JOBS_LISTING_QUERIES: &[&str] = &[
    "",
    "?maxResults=1",
    "?maxResults=25",
    "?nextToken=AbCdEf0123456789",
];

/// A `CreateIdMappingWorkflow` request for `name` over `sources` ID namespaces, so the
/// workflow it creates references no schema mapping of its own.
fn id_mapping_workflow_request(name: &str, sources: usize) -> Value {
    let input_sources: Vec<Value> = (0..sources)
        .map(|index| {
            json!({
                "inputSourceARN": expected_arn("idnamespace", &format!("ns_{index}")),
                "type": ID_NAMESPACE_TYPES[index % ID_NAMESPACE_TYPES.len()],
            })
        })
        .collect();
    json!({
        "workflowName": name,
        "inputSourceConfig": Value::Array(input_sources),
        "idMappingTechniques": rule_based(
            RULE_DEFINITION_TYPES[0],
            ATTRIBUTE_MATCHING_MODELS[0],
            RECORD_MATCHING_MODELS[0],
            Some(json!([{ "ruleName": "by email", "matchingKeys": ["email"] }])),
        ),
        "roleArn": role_arn(),
    })
}

#[tokio::test]
async fn list_id_mapping_jobs_answers_its_own_not_found_text_not_the_readers() {
    let emulator = Emulator::new();
    let mut listing_texts = BTreeSet::new();

    for case in name_cases() {
        let label = case.case;
        // Either form of the `workflowName` @httpLabel addresses the same workflow
        // (`EntityNameOrIdMappingWorkflowArn`), so a name and the ARN of a workflow this
        // account does not hold both name nothing.
        let labels = [
            case.name.clone(),
            expected_arn("idmappingworkflow", &case.name).replace('/', "%2F"),
        ];
        for addressed in &labels {
            for query in JOBS_LISTING_QUERIES {
                let refused = list_id_mapping_jobs(&emulator, addressed, query).await;
                assert_error(
                    label,
                    &refused,
                    404,
                    "ResourceNotFoundException",
                    LIST_ID_MAPPING_JOBS_WORKFLOW_NOT_FOUND,
                );
                let message = string_member(&refused.body, "message");
                assert!(
                    !message.contains(case.name.as_str()),
                    "case {label:?} {query:?}: the jobs listing's not-found text must not be \
                     composed from the requested name, got {message:?}"
                );
                listing_texts.insert(message);
            }
        }

        // The READER of the same missing workflow answers a DIFFERENT string, so no one
        // constant can serve both paths.
        let read = get_id_mapping_workflow(&emulator, &case.name).await;
        assert_error(
            label,
            &read,
            404,
            "ResourceNotFoundException",
            ID_MAPPING_WORKFLOW_NOT_FOUND,
        );
        assert_ne!(
            string_member(&read.body, "message"),
            LIST_ID_MAPPING_JOBS_WORKFLOW_NOT_FOUND,
            "case {label:?}: ListIdMappingJobs and GetIdMappingWorkflow must not answer the \
             same not-found text"
        );
    }

    assert_eq!(
        listing_texts.len(),
        1,
        "ListIdMappingJobs' not-found message must not depend on the workflow it was asked \
         for, on the form of the label, or on the page it was asked for, saw {listing_texts:?}"
    );
}

#[tokio::test]
async fn a_workflow_with_no_runs_lists_an_empty_page_not_the_not_found_text() {
    let emulator = Emulator::new();
    let mut listing_texts = BTreeSet::new();

    for case in name_cases() {
        let label = case.case;
        let request = id_mapping_workflow_request(&case.name, case.sources);
        let created = create_id_mapping_workflow(&emulator, &request).await;
        assert_eq!(
            created.status, 200,
            "case {label:?}: expected HTTP 200 from CreateIdMappingWorkflow, got {created:?}"
        );

        // A workflow that exists but was never run is an EMPTY page, not a refusal: the
        // 404 is about the workflow, never about the number of jobs it holds.
        for query in JOBS_LISTING_QUERIES {
            let listed = list_id_mapping_jobs(&emulator, &case.name, query).await;
            assert_eq!(
                (listed.status, listed.body["jobs"].as_array().map(Vec::len)),
                (200, Some(0)),
                "case {label:?} {query:?}: a workflow with no runs lists an empty page, \
                 got {listed:?}"
            );
        }

        // And once the workflow is gone the listing is refused with the operation's own
        // text again, whatever page was asked for.
        let deleted = emulator
            .call("DELETE", &format!("/idmappingworkflows/{}", case.name), None)
            .await;
        assert_eq!(
            deleted.status, 200,
            "case {label:?}: expected HTTP 200 from DeleteIdMappingWorkflow, got {deleted:?}"
        );
        for query in JOBS_LISTING_QUERIES {
            let refused = list_id_mapping_jobs(&emulator, &case.name, query).await;
            assert_error(
                label,
                &refused,
                404,
                "ResourceNotFoundException",
                LIST_ID_MAPPING_JOBS_WORKFLOW_NOT_FOUND,
            );
            listing_texts.insert(string_member(&refused.body, "message"));
        }
    }

    assert_eq!(
        listing_texts.len(),
        1,
        "the refusal after a delete must be the same one text, saw {listing_texts:?}"
    );
}

#[tokio::test]
async fn delete_schema_mapping_answers_the_services_constant_success_message() {
    let emulator = Emulator::new();
    let mut seen = BTreeSet::new();

    for case in name_cases() {
        let label = case.case;
        let created = emulator
            .create_schema_mapping(&schema_request(&case.name, case.fields))
            .await;
        assert_eq!(
            created.status, 200,
            "case {label:?}: expected HTTP 200 from CreateSchemaMapping, got {created:?}"
        );

        let deleted = emulator.delete_schema_mapping(&case.name).await;
        assert_eq!(
            deleted.status, 200,
            "case {label:?}: expected HTTP 200 from DeleteSchemaMapping, got {deleted:?}"
        );
        let message = string_member(&deleted.body, "message");
        assert_eq!(
            message, SCHEMA_MAPPING_DELETED,
            "case {label:?}: expected the success message {SCHEMA_MAPPING_DELETED:?}, got {:?}",
            deleted.body
        );
        seen.insert(message);

        // The round trip: the record really is gone, and the reader answers with its
        // OWN not-found text.
        let read = emulator.get_schema_mapping(&case.name).await;
        assert_error(
            label,
            &read,
            404,
            "ResourceNotFoundException",
            SCHEMA_MAPPING_NOT_FOUND,
        );
    }

    assert_eq!(
        seen.len(),
        1,
        "the success message must not depend on the record that was deleted, saw {seen:?}"
    );
}

#[tokio::test]
async fn delete_matching_workflow_answers_the_services_constant_success_message() {
    let emulator = Emulator::new();
    let mut seen = BTreeSet::new();

    for case in name_cases() {
        let label = case.case;
        let schemas = create_referenced_schemas(&emulator, &case).await;
        let created = emulator
            .create_matching_workflow(&workflow_request(&case.name, &schemas))
            .await;
        assert_eq!(
            created.status, 200,
            "case {label:?}: expected HTTP 200 from CreateMatchingWorkflow, got {created:?}"
        );

        let deleted = emulator.delete_matching_workflow(&case.name).await;
        assert_eq!(
            deleted.status, 200,
            "case {label:?}: expected HTTP 200 from DeleteMatchingWorkflow, got {deleted:?}"
        );
        let message = string_member(&deleted.body, "message");
        assert_eq!(
            message, MATCHING_WORKFLOW_DELETED,
            "case {label:?}: expected the success message {MATCHING_WORKFLOW_DELETED:?}, \
             got {:?}",
            deleted.body
        );
        seen.insert(message);

        let read = emulator.get_matching_workflow(&case.name).await;
        assert_error(
            label,
            &read,
            404,
            "ResourceNotFoundException",
            MATCHING_WORKFLOW_NOT_FOUND,
        );
    }

    assert_eq!(
        seen.len(),
        1,
        "the success message must not depend on the workflow that was deleted, saw {seen:?}"
    );
}

#[tokio::test]
async fn a_reader_answers_its_own_constant_not_found_message() {
    let emulator = Emulator::new();
    let mut schema_texts = BTreeSet::new();
    let mut workflow_texts = BTreeSet::new();

    for case in name_cases() {
        let label = case.case;

        let schema = emulator.get_schema_mapping(&case.name).await;
        assert_error(
            label,
            &schema,
            404,
            "ResourceNotFoundException",
            SCHEMA_MAPPING_NOT_FOUND,
        );
        schema_texts.insert(string_member(&schema.body, "message"));

        let workflow = emulator.get_matching_workflow(&case.name).await;
        assert_error(
            label,
            &workflow,
            404,
            "ResourceNotFoundException",
            MATCHING_WORKFLOW_NOT_FOUND,
        );
        workflow_texts.insert(string_member(&workflow.body, "message"));
    }

    for (operation, texts) in [
        ("GetSchemaMapping", &schema_texts),
        ("GetMatchingWorkflow", &workflow_texts),
    ] {
        assert_eq!(
            texts.len(),
            1,
            "{operation}: the not-found message must not name the resource that was \
             asked for, saw {texts:?}"
        );
    }
}

#[tokio::test]
async fn start_matching_job_answers_its_own_not_found_text_not_the_readers() {
    let emulator = Emulator::new();
    let mut start_texts = BTreeSet::new();

    for case in name_cases() {
        let label = case.case;

        // A workflow that was never created at all.
        let never_created = start_matching_job(&emulator, &case.name).await;
        assert_error(
            label,
            &never_created,
            404,
            "ResourceNotFoundException",
            START_MATCHING_JOB_WORKFLOW_NOT_FOUND,
        );
        start_texts.insert(string_member(&never_created.body, "message"));

        // And the same name after a workflow under it was created and DELETED: the
        // store no longer holds it, so the start is refused the same way.
        let schemas = create_referenced_schemas(&emulator, &case).await;
        let created = emulator
            .create_matching_workflow(&workflow_request(&case.name, &schemas))
            .await;
        assert_eq!(
            created.status, 200,
            "case {label:?}: expected HTTP 200 from CreateMatchingWorkflow, got {created:?}"
        );
        let deleted = emulator.delete_matching_workflow(&case.name).await;
        assert_eq!(
            deleted.status, 200,
            "case {label:?}: expected HTTP 200 from DeleteMatchingWorkflow, got {deleted:?}"
        );
        let after_delete = start_matching_job(&emulator, &case.name).await;
        assert_error(
            label,
            &after_delete,
            404,
            "ResourceNotFoundException",
            START_MATCHING_JOB_WORKFLOW_NOT_FOUND,
        );
        let start_message = string_member(&after_delete.body, "message");
        start_texts.insert(start_message.clone());

        // The text carries nothing of the request, and the READER of the same missing
        // workflow answers a DIFFERENT string, so no one constant can serve both paths.
        assert!(
            !start_message.contains(case.name.as_str()),
            "case {label:?}: the start path's not-found text must not be composed from the \
             requested name, got {start_message:?}"
        );
        let read = emulator.get_matching_workflow(&case.name).await;
        assert_error(
            label,
            &read,
            404,
            "ResourceNotFoundException",
            MATCHING_WORKFLOW_NOT_FOUND,
        );
        assert_ne!(
            string_member(&read.body, "message"),
            start_message,
            "case {label:?}: StartMatchingJob and GetMatchingWorkflow must not answer the \
             same not-found text"
        );
    }

    assert_eq!(
        start_texts.len(),
        1,
        "StartMatchingJob's not-found message must not depend on the workflow it was \
         asked for, nor on whether that workflow ever existed, saw {start_texts:?}"
    );
}

#[tokio::test]
async fn delete_matching_workflow_not_found_substitutes_the_requested_name() {
    let emulator = Emulator::new();

    for case in name_cases() {
        let label = case.case;
        let expected = delete_matching_workflow_not_found(&case.name);

        let refused = emulator.delete_matching_workflow(&case.name).await;
        assert_error(
            label,
            &refused,
            404,
            "ResourceNotFoundException",
            &expected,
        );

        // The two workflow not-found paths are worded differently, so one shared
        // string cannot serve both.
        let read = emulator.get_matching_workflow(&case.name).await;
        assert_ne!(
            string_member(&read.body, "message"),
            expected,
            "case {label:?}: GetMatchingWorkflow and DeleteMatchingWorkflow must not \
             answer the same not-found text"
        );
    }
}

#[tokio::test]
async fn every_id_namespace_reader_answers_the_same_constant_not_found_text() {
    let emulator = Emulator::new();
    let mut texts = BTreeSet::new();
    // The whole configuration `UpdateIdNamespace` models is optional, so an empty body
    // is a legitimate update and the 404 below is about the namespace, not the body.
    let update = json!({});

    for case in name_cases() {
        let label = case.case;

        // The two READ paths that address an ID namespace by its name: both are
        // lookups of the SAME resource by the SAME key, and the recorded text names no
        // namespace, so neither composes its message from the request. The DELETE path
        // does name it, which is asserted below.
        for (operation, reply) in [
            ("GetIdNamespace", emulator.get_id_namespace(&case.name).await),
            (
                "UpdateIdNamespace",
                emulator.update_id_namespace(&case.name, &update).await,
            ),
        ] {
            assert_error(
                label,
                &reply,
                404,
                "ResourceNotFoundException",
                ID_NAMESPACE_NOT_FOUND,
            );
            texts.insert((operation, string_member(&reply.body, "message")));
        }

        // The delete of the same absent name names it, so it is NOT in the invariant
        // set above.
        let deleted = emulator.delete_id_namespace(&case.name).await;
        assert_error(
            label,
            &deleted,
            404,
            "ResourceNotFoundException",
            &delete_id_namespace_not_found(&case.name),
        );
    }

    assert_eq!(
        texts.len(),
        2,
        "each ID-namespace reader must answer ONE text, invariant over the name it was \
         asked for, saw {texts:?}"
    );
}

#[tokio::test]
async fn delete_id_namespace_answers_the_operations_constant_success_message() {
    let emulator = Emulator::new();
    let mut seen = BTreeSet::new();

    for case in name_cases() {
        let label = case.case;
        // The record's SIZE is what the rule says the text does not depend on, so each
        // row carries as many `inputSourceConfig` entries as its workflow would.
        let sources: Vec<Value> = (0..case.sources)
            .map(|index| json!({ "inputSourceARN": glue_table_arn(&format!("t{index}")) }))
            .collect();
        let created = emulator
            .create_id_namespace(&json!({
                "idNamespaceName": case.name,
                "type": "SOURCE",
                "inputSourceConfig": Value::Array(sources),
            }))
            .await;
        assert_eq!(
            created.status, 200,
            "case {label:?}: expected HTTP 200 from CreateIdNamespace, got {created:?}"
        );

        let deleted = emulator.delete_id_namespace(&case.name).await;
        assert_eq!(
            deleted.status, 200,
            "case {label:?}: expected HTTP 200 from DeleteIdNamespace, got {deleted:?}"
        );
        let message = string_member(&deleted.body, "message");
        assert_eq!(
            message, ID_NAMESPACE_DELETED,
            "case {label:?}: expected the success message {ID_NAMESPACE_DELETED:?}, got {:?}",
            deleted.body
        );
        seen.insert(message);
    }

    assert_eq!(
        seen.len(),
        1,
        "the success message must not depend on the namespace that was deleted, saw {seen:?}"
    );
}

#[tokio::test]
async fn a_duplicate_create_answers_the_operations_constant_conflict_message() {
    let emulator = Emulator::new();
    let mut schema_texts = BTreeSet::new();
    let mut workflow_texts = BTreeSet::new();

    for case in name_cases() {
        let label = case.case;
        let request = schema_request(&case.name, case.fields);
        let created = emulator.create_schema_mapping(&request).await;
        assert_eq!(
            created.status, 200,
            "case {label:?}: expected HTTP 200 from CreateSchemaMapping, got {created:?}"
        );
        let duplicate = emulator.create_schema_mapping(&request).await;
        assert_error(
            label,
            &duplicate,
            400,
            "ConflictException",
            SCHEMA_MAPPING_ALREADY_EXISTS,
        );
        schema_texts.insert(string_member(&duplicate.body, "message"));

        let schemas = create_referenced_schemas(&emulator, &case).await;
        let workflow = workflow_request(&case.name, &schemas);
        let created = emulator.create_matching_workflow(&workflow).await;
        assert_eq!(
            created.status, 200,
            "case {label:?}: expected HTTP 200 from CreateMatchingWorkflow, got {created:?}"
        );
        let duplicate = emulator.create_matching_workflow(&workflow).await;
        assert_error(
            label,
            &duplicate,
            400,
            "ConflictException",
            MATCHING_WORKFLOW_ALREADY_EXISTS,
        );
        workflow_texts.insert(string_member(&duplicate.body, "message"));
    }

    for (operation, texts) in [
        ("CreateSchemaMapping", &schema_texts),
        ("CreateMatchingWorkflow", &workflow_texts),
    ] {
        assert_eq!(
            texts.len(),
            1,
            "{operation}: the already-exists message must not name the resource, \
             saw {texts:?}"
        );
    }
}

#[tokio::test]
async fn deleting_a_referenced_schema_mapping_names_the_referencing_workflow() {
    let emulator = Emulator::new();

    for case in name_cases() {
        let label = case.case;
        let schemas = create_referenced_schemas(&emulator, &case).await;
        let created = emulator
            .create_matching_workflow(&workflow_request(&case.name, &schemas))
            .await;
        assert_eq!(
            created.status, 200,
            "case {label:?}: expected HTTP 200 from CreateMatchingWorkflow, got {created:?}"
        );

        for schema in &schemas {
            let refused = emulator.delete_schema_mapping(schema).await;
            assert_eq!(
                refused.status, 400,
                "case {label:?}: deleting the referenced schema mapping {schema:?} must be \
                 refused, got {refused:?}"
            );
            assert_eq!(
                refused.error_code.as_deref(),
                Some("ConflictException"),
                "case {label:?}: expected ConflictException, got {:?}",
                refused.error_code
            );
            let message = string_member(&refused.body, "message");
            assert_eq!(
                message,
                schema_mapping_in_use(&case.name),
                "case {label:?}: the conflict message must name the workflow that references \
                 {schema:?}, got {message:?}"
            );
            assert!(
                !message.contains(schema.as_str()),
                "case {label:?}: the conflict message must not be composed from the \
                 requested name, got {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn delete_id_mapping_workflow_answers_the_operations_constant_success_message() {
    let emulator = Emulator::new();
    let mut seen = BTreeSet::new();

    for case in name_cases() {
        let label = case.case;
        let created =
            create_id_mapping_workflow(&emulator, &id_mapping_workflow_request(&case.name, case.sources))
                .await;
        assert_eq!(
            created.status, 200,
            "case {label:?}: expected HTTP 200 from CreateIdMappingWorkflow, got {created:?}"
        );

        let deleted = emulator
            .call("DELETE", &format!("/idmappingworkflows/{}", case.name), None)
            .await;
        assert_eq!(
            deleted.status, 200,
            "case {label:?}: expected HTTP 200 from DeleteIdMappingWorkflow, got {deleted:?}"
        );
        let message = string_member(&deleted.body, "message");
        assert_eq!(
            message, ID_MAPPING_WORKFLOW_DELETED,
            "case {label:?}: expected the success message {ID_MAPPING_WORKFLOW_DELETED:?}, \
             got {:?}",
            deleted.body
        );
        seen.insert(message);

        // ROUND TRIP: the record really is gone, and the reader answers with its OWN
        // not-found text.
        let read = get_id_mapping_workflow(&emulator, &case.name).await;
        assert_error(
            label,
            &read,
            404,
            "ResourceNotFoundException",
            ID_MAPPING_WORKFLOW_NOT_FOUND,
        );
    }

    assert_eq!(
        seen.len(),
        1,
        "the success message must not depend on the workflow that was deleted, saw {seen:?}"
    );
}

/// The ID mapping job ids each row of the job-reader test asks for: 32 lowercase hex
/// characters, which is what `JobId` admits
/// (`smithy_query(query="shape",shape="JobId")`), and none of them a job this emulator
/// ever minted. They differ along the characters the id is built from, because the
/// template substitutes the id verbatim.
const ABSENT_JOB_IDS: &[&str] = &[
    "0123456789abcdef0123456789abcdef",
    "00000000000000000000000000000000",
    "ffffffffffffffffffffffffffffffff",
    "a3f5c8d9e0b1a2c3d4e5f60718293a4b",
];

/// The text `GetIdMappingJob` answers for a well-formed `jobId` that names no job: a
/// template over the request, with the id substituted verbatim.
fn get_id_mapping_job_not_found(job_id: &str) -> String {
    format!("ID Mapping job ID: {job_id} not found")
}

#[tokio::test]
async fn get_id_mapping_job_names_the_job_that_was_asked_for() {
    let emulator = Emulator::new();
    let mut texts = BTreeSet::new();

    for case in name_cases() {
        let label = case.case;
        let created = create_id_mapping_workflow(
            &emulator,
            &id_mapping_workflow_request(&case.name, case.sources),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {label:?}: expected HTTP 200 from CreateIdMappingWorkflow, got {created:?}"
        );

        for job_id in ABSENT_JOB_IDS {
            let expected = get_id_mapping_job_not_found(job_id);
            let read = emulator
                .call(
                    "GET",
                    &format!("/idmappingworkflows/{}/jobs/{job_id}", case.name),
                    None,
                )
                .await;
            assert_error(label, &read, 404, "ResourceNotFoundException", &expected);
            let message = string_member(&read.body, "message");
            assert!(
                message.contains(job_id),
                "case {label:?}: the refusal must name the job id {job_id:?} that was asked \
                 for, got {message:?}"
            );
            texts.insert(message);
        }

        // The READER of a missing WORKFLOW answers a different string, so no one text
        // can serve both conditions.
        let workflow = get_id_mapping_workflow(&emulator, "never-created-workflow").await;
        assert_ne!(
            string_member(&workflow.body, "message"),
            get_id_mapping_job_not_found(ABSENT_JOB_IDS[0]),
            "case {label:?}: a missing job and a missing workflow must not read alike"
        );

        // And the JOB reader addresses the job: asked on a workflow that does not exist
        // either, it still reports the job id that was asked for.
        let on_absent_workflow = emulator
            .call(
                "GET",
                &format!(
                    "/idmappingworkflows/never-created-workflow/jobs/{}",
                    ABSENT_JOB_IDS[0]
                ),
                None,
            )
            .await;
        assert_error(
            label,
            &on_absent_workflow,
            404,
            "ResourceNotFoundException",
            &get_id_mapping_job_not_found(ABSENT_JOB_IDS[0]),
        );
    }

    // One text per job id, whatever workflow it was asked on: the id is the only
    // variable part.
    assert_eq!(
        texts.len(),
        ABSENT_JOB_IDS.len(),
        "the job reader's refusal must name the job id and nothing else of the request, \
         saw {texts:?}"
    );
}

/// One request refused for a `@pattern`: where to send it, the value that breaks the
/// expression, the member path the clause names, the expression the MODEL declares and
/// the one the refusal quotes.
struct PatternCase {
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    member_path: &'static str,
    value: &'static str,
    /// The `@pattern` as the model declares it, from `smithy_query`.
    declared: &'static str,
    /// The expression this service quotes: the declared one without its `^`…`$` pair.
    quoted: &'static str,
}

/// A `CreateMatchingWorkflow` body whose ONE output source sends matched output to
/// Customer Profiles, with `objectTypeArn` set to `object_type_arn`. `domainArn` is
/// `@required` and well formed, so the only clause is the one under test.
fn profiles_integration_workflow(name: &str, object_type_arn: &str) -> Value {
    json!({
        "workflowName": name,
        "inputSourceConfig": [
            { "inputSourceARN": glue_table_arn("customers"), "schemaName": name },
        ],
        "outputSourceConfig": [{
            "output": [{ "name": "id" }],
            "customerProfilesIntegrationConfig": {
                "domainArn": "arn:aws:profile:us-east-1:111111111111:domains/crm",
                "objectTypeArn": object_type_arn,
            },
        }],
        "resolutionTechniques": { "resolutionType": "ML_MATCHING" },
        "roleArn": role_arn(),
    })
}

/// A `CreateSchemaMapping` body with the two mapped input fields the model's minimum
/// asks for, so a row's only clause is the one under test.
fn schema_mapping_body(name: &str) -> Value {
    json!({
        "schemaName": name,
        "mappedInputFields": [
            { "fieldName": "id", "type": "UNIQUE_ID" },
            { "fieldName": "email", "type": "EMAIL_ADDRESS", "matchKey": "email" },
        ],
    })
}

/// The table: five `@pattern`ed members, spanning the operation, the kind of binding
/// (an `@httpLabel` on the path, a member of the body, a member of a structure inside a
/// LIST), the depth of the member and the shape of the expression (a character class, an
/// ARN grammar with groups, an expression carrying an escape). Two of them are the
/// recorded requests (`GetIdMappingJob.jobId` and
/// `GetProviderService.providerServiceName`); a third is the recorded
/// `CreateMatchingWorkflow` output-source ARN.
fn pattern_cases() -> Vec<PatternCase> {
    vec![
        PatternCase {
            case: "GetIdMappingJob jobId, an @httpLabel of a character class",
            method: "GET",
            path: "/idmappingworkflows/jobs-pattern/jobs/0123456789ABCDEF0123456789ABCDEF"
                .to_string(),
            body: None,
            member_path: "jobId",
            value: "0123456789ABCDEF0123456789ABCDEF",
            declared: "^[a-f0-9]{32}$",
            quoted: "[a-f0-9]{32}",
        },
        PatternCase {
            case: "GetProviderService providerServiceName, an @httpLabel of an ARN grammar",
            method: "GET",
            path: "/providerservices/aws/not-a-provider-service-arn".to_string(),
            body: None,
            member_path: "providerServiceName",
            value: "not-a-provider-service-arn",
            declared: "^arn:(aws|aws-us-gov|aws-cn):(entityresolution):([a-z]{2}-[a-z]{1,10}-[0-9])::providerservice/([a-zA-Z0-9_-]{1,255})/([a-zA-Z0-9_-]{1,255})$",
            quoted: "arn:(aws|aws-us-gov|aws-cn):(entityresolution):([a-z]{2}-[a-z]{1,10}-[0-9])::providerservice/([a-zA-Z0-9_-]{1,255})/([a-zA-Z0-9_-]{1,255})",
        },
        PatternCase {
            case: "CreateMatchingWorkflow objectTypeArn, inside a structure inside a list",
            method: "POST",
            path: "/matchingworkflows".to_string(),
            body: Some(profiles_integration_workflow(
                "wf-profiles",
                "arn:aws:profile:us-east-1:111111111111:domains/crm/profiles",
            )),
            member_path:
                "outputSourceConfig.1.member.customerProfilesIntegrationConfig.objectTypeArn",
            value: "arn:aws:profile:us-east-1:111111111111:domains/crm/profiles",
            declared: "^arn:(aws|aws-us-gov|aws-cn):profile:[a-z]{2}-[a-z]{1,10}-[0-9]:[0-9]{12}:(domains/[a-zA-Z_0-9-]{1,255}/object-types/[a-zA-Z_0-9-]{1,255})$",
            quoted: "arn:(aws|aws-us-gov|aws-cn):profile:[a-z]{2}-[a-z]{1,10}-[0-9]:[0-9]{12}:(domains/[a-zA-Z_0-9-]{1,255}/object-types/[a-zA-Z_0-9-]{1,255})",
        },
        PatternCase {
            case: "CreateSchemaMapping schemaName, a top-level member of the body",
            method: "POST",
            path: "/schemas".to_string(),
            body: Some(schema_mapping_body("people mapping")),
            member_path: "schemaName",
            value: "people mapping",
            declared: "^[a-zA-Z_0-9-]*$",
            quoted: "[a-zA-Z_0-9-]*",
        },
        PatternCase {
            case: "CreateIdNamespace roleArn, an expression carrying an escape",
            method: "POST",
            path: "/idnamespaces".to_string(),
            body: Some(json!({
                "idNamespaceName": "ns-role-pattern",
                "type": "SOURCE",
                "roleArn": "arn:aws:iam::111111111111:user/not-a-role",
            })),
            member_path: "roleArn",
            value: "arn:aws:iam::111111111111:user/not-a-role",
            declared: r"^arn:aws:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$",
            quoted: r"arn:aws:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+",
        },
    ]
}

/// The whole message the rule says a `@pattern` refusal of `value` at `member_path`
/// carries, with `quoted` as the expression it states.
fn expected_pattern_message(value: &str, member_path: &str, quoted: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member_path}' failed to satisfy \
         constraint: Member must satisfy regular expression pattern: {quoted}"
    )
}

#[tokio::test]
async fn a_pattern_refusal_quotes_the_expression_without_the_models_anchors() {
    let emulator = Emulator::new();

    for case in pattern_cases() {
        let label = case.case;
        // The expression quoted is the DECLARED one with its pair of anchors removed and
        // nothing else: stated as two literals here, and pinned against each other so a
        // row cannot quietly quote some other expression.
        assert_eq!(
            case.declared,
            format!("^{}$", case.quoted),
            "case {label:?}: the quoted expression must be the model's with the `^`…`$` \
             pair dropped"
        );

        let refused = emulator
            .call(case.method, &case.path, case.body.as_ref())
            .await;
        assert_error_shape(label, &refused, 400, "ValidationException");
        let message = string_member(&refused.body, "message");
        assert_eq!(
            message,
            expected_pattern_message(case.value, case.member_path, case.quoted),
            "case {label:?}: got {message:?}"
        );
        assert!(
            !message.contains("pattern: ^") && !message.ends_with('$'),
            "case {label:?}: the quoted expression must carry neither anchor of the \
             model's pair, got {message:?}"
        );
    }
}

/// One request refused for a `@length` maximum: where to send it, how long the value it
/// carries is, the member path the clause names and the maximum the model declares.
struct LengthCase {
    case: &'static str,
    method: &'static str,
    /// The value the request carries, built from `length` characters.
    length: usize,
    member_path: &'static str,
    /// The `@length` maximum the member's target declares, from `smithy_query`.
    max: usize,
}

/// The table: two bounded members, each asked with a value at the framework's own echo
/// ceiling (256 bytes), one past it, and far past it — the sizes at which the framework's
/// walk starts eliding the value out of the clause — plus the recorded 1,025-character
/// pagination token. `nextToken` is bound to the QUERY STRING and `description` to the
/// body, so one rule covers both bindings.
fn length_cases() -> Vec<LengthCase> {
    vec![
        LengthCase {
            case: "CreateSchemaMapping description at the framework's echo ceiling",
            method: "POST",
            length: 256,
            member_path: "description",
            max: 255,
        },
        LengthCase {
            case: "CreateSchemaMapping description one character past that ceiling",
            method: "POST",
            length: 257,
            member_path: "description",
            max: 255,
        },
        LengthCase {
            case: "CreateSchemaMapping description far past it",
            method: "POST",
            length: 2048,
            member_path: "description",
            max: 255,
        },
        LengthCase {
            case: "ListIdMappingJobs nextToken one character past its modelled maximum",
            method: "GET",
            length: 1025,
            member_path: "nextToken",
            max: 1024,
        },
        LengthCase {
            case: "ListIdMappingJobs nextToken far past its modelled maximum",
            method: "GET",
            length: 4096,
            member_path: "nextToken",
            max: 1024,
        },
    ]
}

/// The value one length row carries: `length` characters every one of the two members
/// admits — `NextToken`'s own `@pattern` is `^[a-zA-Z_0-9-=+/]*$`, so the row's only
/// clause is the `@length` one under test — with its position written into it so a
/// prefix of it is never mistaken for the whole.
fn long_value(length: usize) -> String {
    let alphabet = b"abcdefghijklmnopqrstuvwxyz0123456789";
    (0..length)
        .map(|index| char::from(alphabet[index % alphabet.len()]))
        .collect()
}

#[tokio::test]
async fn a_length_refusal_quotes_the_whole_value_the_request_carried() {
    let emulator = Emulator::new();

    for case in length_cases() {
        let label = case.case;
        let value = long_value(case.length);
        let refused = match case.member_path {
            "nextToken" => {
                emulator
                    .call(
                        case.method,
                        &format!("/idmappingworkflows/paging/jobs?nextToken={value}"),
                        None,
                    )
                    .await
            }
            _ => {
                let mut body = schema_mapping_body("length-clause");
                body["description"] = json!(value);
                emulator.call(case.method, "/schemas", Some(&body)).await
            }
        };

        assert_error_shape(label, &refused, 400, "ValidationException");
        let message = string_member(&refused.body, "message");
        assert_eq!(
            message,
            format!(
                "1 validation error detected: Value '{value}' at '{}' failed to satisfy \
                 constraint: Member must have length less than or equal to {}",
                case.member_path, case.max
            ),
            "case {label:?}: got {message:?}"
        );
        assert!(
            message.contains(&value),
            "case {label:?}: the clause must quote the whole value the request carried \
             ({} characters), got {message:?}",
            case.length
        );
        assert!(
            !message.contains("bytes]") && !message.contains("..."),
            "case {label:?}: the clause must carry none of the framework's elision of the \
             value, got {message:?}"
        );
    }
}
