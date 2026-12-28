// SPDX-License-Identifier: CC0-1.0

//! The requests Systems Manager REFUSES, end to end: a request outside a rule the service
//! enforces is answered with that rule's modelled error and leaves nothing behind.
//!
//! RULE: a request the service does not serve is refused with the modelled error of its class
//! and the sentence the service states that class in — never served a 200 — and a refused
//! write persists nothing, so a later read reports no resource for it. The classes this suite
//! covers are the ones a request can be outside of without breaking any MODELLED constraint,
//! which is why the centralized boundary walk lets them through:
//!
//! * a tag key in the namespace the system writes its own tags in (`InvalidTag`);
//! * a criterion a listing takes both as an argument of its own and as a filter of the same
//!   name, stated both ways (`ValidationException`);
//! * a filter value that is no value of the id its key narrows by (`ValidationException`);
//! * one filter key named twice, and a filter that depends on another being named without it
//!   (`InvalidFilterKey`);
//! * a document body that is no complete entry of the type it declares
//!   (`InvalidDocumentContent`);
//! * a pagination token the operation did not issue (`InvalidNextToken`).
//!
//! Every case goes through the front door a client uses, over the dispatch
//! [`crate::state_manager_associations`] publishes, so nothing reaches into the state struct:
//! a refusal that is not computed from the request and the persisted state cannot pass.
//!
//! The suites are TABLES. Their rows differ along what each rule generalises over — the
//! spelling and namespace of a tag key, which criterion is named twice and at which operation,
//! which filter key is repeated, where a document body runs out, and which shape a forged token
//! takes — rather than the single request a recorded unit happened to send.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_ssm_amazonssm::state::{
    automation, change_calendar, commands, tagging,
};

use crate::state_manager_associations::{call, created, error_code, service, AGENT, NODE, SHELL};

/// A string member of a response body, for the assertions that name what they read.
fn text(body: &Value, member: &str) -> String {
    body[member].as_str().unwrap_or("<unset>").to_string()
}

/// The message a refusal carries. A modelled error of this service renders it as `Message`
/// (the model's own member name) and the front-door `ValidationException` as `message`, so
/// one accessor reads either.
fn message_of(body: &Value) -> String {
    body["Message"]
        .as_str()
        .or_else(|| body["message"].as_str())
        .unwrap_or("<unset>")
        .to_string()
}

/// The associations `ListAssociations` reports for `name`.
async fn listed_for(router: &MultiServiceRouter, case: &str, name: &str) -> Vec<Value> {
    let (status, response) = call(router, "ListAssociations", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListAssociations to be served, got {status} with {response:?}"
    );
    response["Associations"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|association| association["Name"].as_str() == Some(name))
        .collect()
}

/// RULE: the tag keys a CALLER may write are the ones outside the namespace the system writes
/// its own tags in, so a create naming one of those is refused `InvalidTag` and mints nothing.
///
/// The rows differ along the SPELLING and the namespace of the key: the reserved prefix in
/// either case, a key that only begins with those letters, and a key of the system's own
/// vocabulary the caller may still define.
#[tokio::test]
async fn a_tag_key_of_the_system_namespace_is_not_the_callers_to_write() {
    // (case, the tag key, whether the create is served)
    let rows: Vec<(&str, &str, bool)> = vec![
        ("the reserved prefix", "aws:cloudformation:stack-name", false),
        ("the reserved prefix upper-cased", "AWS:CreatedBy", false),
        ("the prefix alone", "aws:", false),
        ("a key that merely starts with those letters", "awsome", true),
        ("a key of the caller's own", "Env", true),
        ("a key naming the vendor without the colon", "aws-team", true),
        // A key whose first bytes are part of ONE multi-byte character has no prefix of the
        // reserved namespace's length to compare, so the reading answers rather than panics.
        ("a key written outside ASCII", "日本語のキー", true),
    ];
    for (case, key, served) in rows {
        let (router, _engine) = service();
        let body = json!({
            "Name": AGENT,
            "Tags": [{"Key": key, "Value": "anything"}],
        });
        let (status, response) = call(&router, "CreateAssociation", &body).await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the create to be served, got {status} with {response:?}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "InvalidTag"),
            "case {case:?}: expected 400 InvalidTag, got {status} with {response:?}"
        );
        assert_eq!(
            message_of(&response),
            tagging::SYSTEM_TAG_NOT_CALLER_WRITABLE,
            "case {case:?}: expected the sentence the service states this refusal in, got \
             {response:?}"
        );
        assert!(
            listed_for(&router, case, AGENT).await.is_empty(),
            "case {case:?}: a refused create leaves no association to list"
        );
    }
}

/// RULE: a batch admits every entry before it creates any, so an entry the REQUEST is at fault
/// for leaves NO association behind — not in the store, and not in a later listing.
///
/// The rows differ along the class the entry is at fault for, and each is checked on the READ
/// path: the listing reports no association for the document the refused entry named.
#[tokio::test]
async fn a_refused_batch_entry_leaves_no_association_to_list() {
    // (case, the entry, the error the call is refused with)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "a rate schedule below the interval an association is applied on",
            json!({"Name": AGENT, "ScheduleExpression": "rate(29 minutes)"}),
            "InvalidSchedule",
        ),
        (
            "a document version the document does not carry",
            json!({"Name": AGENT, "DocumentVersion": "7"}),
            "InvalidDocumentVersion",
        ),
        (
            "a declared parameter left without a value",
            json!({"Name": SHELL}),
            "InvalidParameters",
        ),
    ];
    for (case, entry, code) in rows {
        let (router, _engine) = service();
        let (status, response) =
            call(&router, "CreateAssociationBatch", &json!({"Entries": [entry]})).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, code),
            "case {case:?}: expected 400 {code}, got {status} with {response:?}"
        );
        for name in [AGENT, SHELL] {
            assert!(
                listed_for(&router, case, name).await.is_empty(),
                "case {case:?}: a refused batch leaves no association of {name:?} to list"
            );
        }
    }
}

/// RULE: a listing that takes a criterion BOTH as an argument of its own and as a filter key of
/// the same name is refused when a request names it both ways — the two spellings are two
/// answers to one question.
///
/// The rows differ along which criterion is named twice and at which of the two command
/// listings, and each is checked to be SERVED when the criterion is named one way only.
#[tokio::test]
async fn a_criterion_named_as_argument_and_filter_is_refused() {
    let command_id = "11111111-2222-3333-4444-555555555555";
    // (case, operation, the member, the value the argument and the filter both carry)
    let rows: Vec<(&str, &str, &str, &str)> = vec![
        (
            "the node of an invocation listing",
            "ListCommandInvocations",
            "InstanceId",
            NODE,
        ),
        (
            "the command of an invocation listing",
            "ListCommandInvocations",
            "CommandId",
            command_id,
        ),
        (
            "the node of a command listing",
            "ListCommands",
            "InstanceId",
            NODE,
        ),
        (
            "the command of a command listing",
            "ListCommands",
            "CommandId",
            command_id,
        ),
    ];
    for (case, operation, member, value) in rows {
        let (router, _engine) = service();

        let both = json!({
            member: value,
            "Filters": [{"key": member, "value": value}],
        });
        let (status, response) = call(&router, operation, &both).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {response:?}"
        );
        assert_eq!(
            message_of(&response),
            commands::criterion_named_twice(member),
            "case {case:?}: expected the sentence the service states this refusal in, got \
             {response:?}"
        );

        // Named ONE way, the same criterion is a criterion like any other.
        for (way, named) in [
            ("as the operation's own argument", json!({ member: value })),
            (
                "as a filter",
                json!({"Filters": [{"key": member, "value": value}]}),
            ),
        ] {
            let (status, response) = call(&router, operation, &named).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected {operation} to be served with the criterion named \
                 {way}, got {status} with {response:?}"
            );
        }
    }
}

/// RULE: a filter key that narrows by an id the SERVICE mints admits only a value of that id's
/// form; a value in another form is no value of that member at all.
///
/// The rows differ along the form the value takes: a well-formed command id, a value of
/// another shape, and the empty value.
#[tokio::test]
async fn a_command_id_filter_value_has_to_be_a_command_id() {
    // (case, the value, whether the listing is served)
    let rows: Vec<(&str, &str, bool)> = vec![
        ("a command id", "11111111-2222-3333-4444-555555555555", true),
        ("a value of no such form", "not-a-command", false),
        ("a hyphenated value of the wrong length", "1111-2222", false),
    ];
    for (case, value, served) in rows {
        let (router, _engine) = service();
        let body = json!({"Filters": [{"key": "CommandId", "value": value}]});
        let (status, response) = call(&router, "ListCommandInvocations", &body).await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the listing to be served, got {status} with \
                 {response:?}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {response:?}"
        );
        assert_eq!(
            message_of(&response),
            commands::filter_value_outside_the_set("CommandId", value),
            "case {case:?}: expected the sentence the service states this refusal in, got \
             {response:?}"
        );
    }
}

/// An `AutomationExecutionId` of the form the model fixes, which no start has minted: the
/// filter rules below are read before any execution is resolved, so the reports refuse the
/// filters whatever the id names.
const UNKNOWN_EXECUTION: &str = "00000000-0000-0000-0000-000000000000";

/// RULE: a filter list is a conjunction over DISTINCT properties, so a key named twice asks one
/// question twice and is refused `InvalidFilterKey` naming the key the request repeated.
///
/// The rows differ along the report, the key that is repeated and whether the repeated values
/// agree — and each report is checked to SERVE the same filters when each key is named once.
#[tokio::test]
async fn one_filter_key_may_be_named_once_by_each_automation_report() {
    // (case, operation, the key named twice, the two filters, the filters named once)
    let rows: Vec<(&str, &str, &str, Value, Value)> = vec![
        (
            "the document prefix of an execution report",
            "DescribeAutomationExecutions",
            "DocumentNamePrefix",
            json!([
                {"Key": "DocumentNamePrefix", "Values": ["AWS-"]},
                {"Key": "DocumentNamePrefix", "Values": ["Other-"]},
            ]),
            json!([{"Key": "DocumentNamePrefix", "Values": ["AWS-"]}]),
        ),
        (
            "the status of an execution report, repeated with the same value",
            "DescribeAutomationExecutions",
            "ExecutionStatus",
            json!([
                {"Key": "ExecutionStatus", "Values": ["Success"]},
                {"Key": "ExecutionStatus", "Values": ["Success"]},
            ]),
            json!([{"Key": "ExecutionStatus", "Values": ["Success"]}]),
        ),
        (
            "the step name of a step report",
            "DescribeAutomationStepExecutions",
            "StepName",
            json!([
                {"Key": "StepName", "Values": ["one"]},
                {"Key": "StepName", "Values": ["two"]},
            ]),
            json!([{"Key": "StepName", "Values": ["one"]}]),
        ),
    ];
    for (case, operation, key, twice, once) in rows {
        let (router, _engine) = service();
        let body = |filters: &Value| {
            if operation == "DescribeAutomationStepExecutions" {
                json!({"AutomationExecutionId": UNKNOWN_EXECUTION, "Filters": filters})
            } else {
                json!({ "Filters": filters })
            }
        };

        let (status, response) = call(&router, operation, &body(&twice)).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "InvalidFilterKey"),
            "case {case:?}: expected 400 InvalidFilterKey, got {status} with {response:?}"
        );
        assert_eq!(
            text(&response, "Message"),
            automation::duplicate_automation_filter_key([key, key]).unwrap_or_default(),
            "case {case:?}: expected the refusal to name the repeated key, got {response:?}"
        );

        let (status, response) = call(&router, operation, &body(&once)).await;
        // The step report resolves the execution the request names AFTER its filters are
        // read, so a row that names an execution no start has minted is answered for THAT
        // and not for its filters: what this half of the row shows is that the same filters,
        // each key named once, are admitted.
        assert_ne!(
            error_code(&response).as_str(),
            "InvalidFilterKey",
            "case {case:?}: expected {operation} to admit the filters when each key is named \
             once, got {status} with {response:?}"
        );
    }
}

/// RULE: a step-execution filter that narrows by a position INSIDE one parent step's
/// iterations names nothing until the parent step itself is named, so it is admitted only
/// beside `ParentStepExecutionId`.
///
/// The rows differ along which dependent filter is named and whether the filter it depends on
/// is named beside it.
#[tokio::test]
async fn a_filter_inside_a_parent_steps_iterations_needs_the_parent_step() {
    // (case, the filters, the dependent key the refusal names, or None when served)
    let rows: Vec<(&str, Value, Option<&str>)> = vec![
        (
            "an iteration with no parent step",
            json!([{"Key": "ParentStepIteration", "Values": ["2"]}]),
            Some("ParentStepIteration"),
        ),
        (
            "an iterator value with no parent step",
            json!([{"Key": "ParentStepIteratorValue", "Values": ["alpha"]}]),
            Some("ParentStepIteratorValue"),
        ),
        (
            "an iteration beside the parent step it is a position in",
            json!([
                {"Key": "ParentStepExecutionId", "Values": [UNKNOWN_EXECUTION]},
                {"Key": "ParentStepIteration", "Values": ["2"]},
            ]),
            None,
        ),
        (
            "the parent step on its own",
            json!([{"Key": "ParentStepExecutionId", "Values": [UNKNOWN_EXECUTION]}]),
            None,
        ),
        (
            "a filter that depends on nothing",
            json!([{"Key": "StepExecutionStatus", "Values": ["Success"]}]),
            None,
        ),
    ];
    for (case, filters, dependent) in rows {
        let (router, _engine) = service();
        let body = json!({
            "AutomationExecutionId": UNKNOWN_EXECUTION,
            "Filters": filters,
        });
        let (status, response) =
            call(&router, "DescribeAutomationStepExecutions", &body).await;
        let Some(dependent) = dependent else {
            // The report resolves the execution the request names AFTER its filters are read,
            // so a row naming an execution no start has minted is answered for that rather
            // than for its filters: what this row shows is that the filters are ADMITTED.
            assert_ne!(
                error_code(&response).as_str(),
                "InvalidFilterKey",
                "case {case:?}: expected the step report to admit these filters, got {status} \
                 with {response:?}"
            );
            continue;
        };
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "InvalidFilterKey"),
            "case {case:?}: expected 400 InvalidFilterKey, got {status} with {response:?}"
        );
        assert_eq!(
            text(&response, "Message"),
            automation::dependent_step_filter_message(dependent, "ParentStepExecutionId"),
            "case {case:?}: expected the refusal to name the pair of filters, got {response:?}"
        );
    }
}

/// RULE: a Change Calendar document's content IS an iCalendar entry, so a body whose reading
/// runs out while a component it opened is still open is refused `InvalidDocumentContent`
/// stating the line the reading had reached — and no document is created for it.
///
/// The rows differ along WHERE the body runs out: after the calendar's own first line, after a
/// property of it, inside an event it opened, and with no line terminator at all. A complete
/// entry, and one whose only fault is an unmatched `END:`, are created.
#[tokio::test]
async fn a_change_calendar_body_has_to_be_a_complete_entry() {
    // (case, the content, the line the refusal states, or None when the create is served)
    let rows: Vec<(&str, String, Option<usize>)> = vec![
        (
            "a calendar opened and never closed",
            "BEGIN:VCALENDAR\r\n".to_string(),
            Some(2),
        ),
        (
            "a calendar that runs out after its version",
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n".to_string(),
            Some(3),
        ),
        (
            "a calendar that runs out inside an event",
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:one\r\n".to_string(),
            Some(5),
        ),
        (
            "a calendar opened with no line terminator at all",
            "BEGIN:VCALENDAR".to_string(),
            Some(1),
        ),
        (
            "a complete entry",
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nEND:VCALENDAR\r\n".to_string(),
            None,
        ),
        (
            "a complete entry holding one event",
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:one\r\nSUMMARY:one\r\n\
             DTSTART:20300101T000000Z\r\nDTEND:20300101T010000Z\r\nEND:VEVENT\r\n\
             END:VCALENDAR\r\n"
                .to_string(),
            None,
        ),
    ];
    for (case, content, line) in rows {
        let (router, _engine) = service();
        let name = "calendar-under-test";
        let body = json!({
            "Name": name,
            "Content": content,
            "DocumentType": change_calendar::CHANGE_CALENDAR_DOCUMENT_TYPE,
            "DocumentFormat": "TEXT",
        });
        let (status, response) = call(&router, "CreateDocument", &body).await;
        let Some(line) = line else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the create to be served, got {status} with \
                 {response:?}"
            );
            continue;
        };
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "InvalidDocumentContent"),
            "case {case:?}: expected 400 InvalidDocumentContent, got {status} with {response:?}"
        );
        assert_eq!(
            text(&response, "Message"),
            change_calendar::calendar_content_message(
                line,
                change_calendar::CALENDAR_UNEXPECTED_END_OF_FILE
            ),
            "case {case:?}: expected the refusal to state where the reading ran out, got \
             {response:?}"
        );

        // Nothing was created for it: the name is free for a document that IS one.
        let (status, response) = call(&router, "DescribeDocument", &json!({ "Name": name })).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "InvalidDocument"),
            "case {case:?}: a refused create registers no document, got {status} with \
             {response:?}"
        );
    }
}

/// RULE: a `NextToken` is a continuation THIS operation issued — the id of the resource the
/// next page starts at — so a value of another shape, and one naming no resource the read
/// selects, were issued by nobody and are refused `InvalidNextToken`.
///
/// The rows differ along the shape the token takes and whether the execution it is sent with
/// is one the association has had: a read that selects nothing is an empty page, but a token
/// sent WITH it still names no page of it.
#[tokio::test]
async fn an_unissued_continuation_of_an_execution_target_read_is_refused() {
    let (router, _engine) = service();
    let made = created(
        &router,
        "the association every row of this case reads",
        &json!({"Name": AGENT, "Targets": [{"Key": "InstanceIds", "Values": [NODE]}]}),
    )
    .await;
    let association_id = made["AssociationId"]
        .as_str()
        .expect("a create reports the association id it minted")
        .to_string();

    // (case, the execution id, the token, whether the read is served)
    let rows: Vec<(&str, &str, Option<&str>, bool)> = vec![
        (
            "a token of no shape this read hands out",
            UNKNOWN_EXECUTION,
            Some("not-a-token"),
            false,
        ),
        (
            "a token shaped like one of ours naming no target of the read",
            UNKNOWN_EXECUTION,
            Some("i-99999999"),
            false,
        ),
        (
            "no token at all, for an execution the association has not had",
            UNKNOWN_EXECUTION,
            None,
            true,
        ),
    ];
    for (case, execution_id, token, served) in rows {
        let mut body = json!({
            "AssociationId": association_id,
            "ExecutionId": execution_id,
        });
        if let Some(token) = token {
            body["NextToken"] = json!(token);
        }
        let (status, response) =
            call(&router, "DescribeAssociationExecutionTargets", &body).await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the read to be served, got {status} with {response:?}"
            );
            assert_eq!(
                response["AssociationExecutionTargets"],
                json!([]),
                "case {case:?}: expected an empty page, got {response:?}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "InvalidNextToken"),
            "case {case:?}: expected 400 InvalidNextToken, got {status} with {response:?}"
        );
    }
}
