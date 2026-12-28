// SPDX-License-Identifier: CC0-1.0

//! What a State Manager association WRITE says when it refuses: the wording the three writes
//! of an association — `CreateAssociation`, an entry of `CreateAssociationBatch` and
//! `UpdateAssociation` — answer each class of refusal with.
//!
//! Every case goes through the front door a client uses: the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` through the multi-service router, so nothing here
//! reaches into the state struct.
//!
//! The rules under test, each asserted over a table whose rows differ along what the rule
//! generalises over — which document, which parameter, which schedule form, which document
//! type, and which of the three writes carries it:
//!
//! * a refusal of the parameter values a write carries NAMES the parameter at fault and says
//!   which of the document's two rules about it was broken: a declared parameter left without
//!   a value, or a value supplied for a parameter the document declares none of. A value the
//!   declaration itself does not admit is the error class's own fixed sentence, which no
//!   recording of this service words otherwise;
//! * a refusal of a schedule expression is worded for the FORM the expression claimed: a cron
//!   expression that states no instants names the expression, a rate expression shorter than
//!   the interval an association is applied on names the expression and the minimum, one of the
//!   other two forms whose body states no schedule is the error class's own sentence, and a
//!   value claiming NO form the service reads at all is the sentence naming the three forms
//!   there are;
//! * `TargetMaps` are Automation's own targeting, so a write naming them for a document that
//!   is no Automation runbook is refused for the document rather than for the member beside
//!   them — and an update may not move an association onto a document of another type at all.
//!
//! One wording per class, whichever write answered it: the same reading backs all three
//! (`state::association_create`, `state::commands`, `state::associations`).

use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::state::{associations, commands};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, error_code, error_message, router};

/// A command document Systems Manager publishes whose every parameter carries a default
/// (`state::PUBLISHED_DOCUMENTS`).
const AGENT: &str = "AWS-UpdateSSMAgent";

/// A command document that declares `commands` with no default, so a write naming it has to
/// supply a value for that parameter (same catalogue).
const SHELL: &str = "AWS-RunShellScript";

/// A command document whose `Operation` parameter enumerates the values it admits, so a value
/// outside that enumeration is the THIRD reading of a document's parameters (same catalogue).
const PATCH: &str = "AWS-RunPatchBaseline";

/// An Automation runbook Systems Manager publishes, which declares `BucketName` with no
/// default (same catalogue).
const RUNBOOK: &str = "AWS-EnableS3BucketEncryption";

/// The parameter that runbook requires.
const RUNBOOK_PARAMETER: &str = "BucketName";

/// A target map, which binds a runbook parameter to the resource it names.
fn target_map() -> Value {
    json!([{ RUNBOOK_PARAMETER: ["a-bucket"] }])
}

/// The parameters that runbook is applied with.
fn runbook_parameters() -> Value {
    json!({ RUNBOOK_PARAMETER: ["a-bucket"] })
}

/// A create that must be served, answering with the association it persisted.
async fn created(router: &MultiServiceRouter, case: &str, body: &Value) -> Value {
    let (status, parsed) = call(router, "CreateAssociation", body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the create to be served, got {status} with {parsed}"
    );
    parsed["AssociationDescription"].clone()
}

/// The id of an association created with `body`.
async fn association_id(router: &MultiServiceRouter, case: &str, body: &Value) -> String {
    created(router, case, body).await["AssociationId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a create mints an association id"))
        .to_string()
}

/// Assert `response` is a 400 of `code` carrying `expected`.
fn assert_refused(case: &str, status: u16, response: &Value, code: &str, expected: &str) {
    assert_eq!(
        (status, error_code(response).as_str()),
        (400, code),
        "case {case:?}: expected 400 {code}, got {status} with {response}"
    );
    let message = error_message(response);
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
}

/// How a batch answers its one entry: `(code, message)` — the modelled error of the refusal
/// where the entry is a fault of the REQUEST, which the batch answers in whole, and the
/// `Fault`/`Message` of the reported entry where it is a property of what the store HOLDS.
async fn batched_failure(router: &MultiServiceRouter, case: &str, entry: &Value) -> (String, String) {
    let (status, parsed) = call(
        router,
        "CreateAssociationBatch",
        &json!({ "Entries": [entry] }),
    )
    .await;
    if status == 400 {
        return (error_code(&parsed), error_message(&parsed));
    }
    assert_eq!(
        status, 200,
        "case {case:?}: a batch is served or refused 400, got {status} with {parsed}"
    );
    let failed = &parsed["Failed"][0];
    (
        failed["Fault"].as_str().unwrap_or_default().to_string(),
        failed["Message"].as_str().unwrap_or_default().to_string(),
    )
}

/// RULE: the parameter refusal of an association write names the parameter at fault, and says
/// which of the document's rules about it was broken.
#[tokio::test]
async fn an_association_write_names_the_parameter_at_fault() {
    let router = router();
    let held = association_id(&router, "the association to update", &json!({"Name": AGENT})).await;

    // (case, operation, request, the sentence the refusal carries): a declared parameter left
    // without a value and a parameter the document declares none of, over three documents —
    // a command document, a command document with an enumerated parameter and an Automation
    // runbook — through the single create and the update.
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a command document's required parameter left out",
            "CreateAssociation",
            json!({"Name": SHELL}),
            commands::parameter_requires_a_value("commands"),
        ),
        (
            "a runbook's required parameter left out",
            "CreateAssociation",
            json!({"Name": RUNBOOK}),
            commands::parameter_requires_a_value(RUNBOOK_PARAMETER),
        ),
        (
            "a parameter the document declares none of",
            "CreateAssociation",
            json!({"Name": AGENT, "Parameters": {"colour": ["blue"]}}),
            commands::parameter_is_not_defined("colour"),
        ),
        (
            "an undeclared parameter beside the declared one",
            "CreateAssociation",
            json!({
                "Name": SHELL,
                "Parameters": {"commands": ["echo hi"], "line": ["one"]},
            }),
            commands::parameter_is_not_defined("line"),
        ),
        (
            "a value the parameter's own enumeration does not admit",
            "CreateAssociation",
            json!({"Name": PATCH, "Parameters": {"Operation": ["Reboot"]}}),
            commands::INVALID_PARAMETERS.to_string(),
        ),
        (
            "an update that leaves a required parameter without a value",
            "UpdateAssociation",
            json!({"AssociationId": held, "Name": SHELL, "Parameters": {}}),
            commands::parameter_requires_a_value("commands"),
        ),
        (
            "an update supplying a parameter the document declares none of",
            "UpdateAssociation",
            json!({"AssociationId": held, "Parameters": {"colour": ["blue"]}}),
            commands::parameter_is_not_defined("colour"),
        ),
    ];

    for (case, operation, body, expected) in rows {
        let (status, parsed) = call(&router, operation, &body).await;
        assert_refused(case, status, &parsed, "InvalidParameters", &expected);
    }

    // The BATCH answers the same sentence for the entry it could not create, because the
    // reading behind it is the single create's — and an entry the REQUEST is at fault for
    // refuses the whole call with that reading's modelled error.
    for (case, entry, expected) in [
        (
            "a batch entry leaving a required parameter without a value",
            json!({"Name": SHELL}),
            commands::parameter_requires_a_value("commands"),
        ),
        (
            "a batch entry supplying an undeclared parameter",
            json!({"Name": AGENT, "Parameters": {"colour": ["blue"]}}),
            commands::parameter_is_not_defined("colour"),
        ),
    ] {
        let (code, message) = batched_failure(&router, case, &entry).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            ("InvalidParameters", expected.as_str()),
            "case {case:?}: expected the call refused with {expected:?}"
        );
    }
}

/// RULE: a schedule refusal is worded for the FORM the expression claimed, and a rate reaches
/// the interval State Manager applies an association on.
#[tokio::test]
async fn an_association_schedule_refusal_is_worded_for_the_form_the_expression_claimed() {
    let router = router();
    let held = association_id(
        &router,
        "the association to reschedule",
        &json!({"Name": AGENT}),
    )
    .await;

    // (case, expression, the sentence the refusal carries, or `None` for a schedule the
    // writes are served on): the cron form stating no instants, the rate form under the
    // documented minimum and at it, and values claiming a form the service reads nothing in.
    let minimum = associations::MIN_ASSOCIATION_RATE_MINUTES;
    let rows: Vec<(&str, String, Option<String>)> = vec![
        (
            "a cron expression naming a day nothing is named",
            "cron(0 4 ? * FUNDAY *)".to_string(),
            Some(associations::invalid_cron_schedule_message(
                "cron(0 4 ? * FUNDAY *)",
            )),
        ),
        (
            "a cron expression of five fields",
            "cron(0 2 ? * SUN)".to_string(),
            Some(associations::invalid_cron_schedule_message("cron(0 2 ? * SUN)")),
        ),
        (
            "a cron expression with no field at all",
            "cron()".to_string(),
            Some(associations::invalid_cron_schedule_message("cron()")),
        ),
        (
            "a rate one minute short of the minimum",
            format!("rate({} minutes)", minimum - 1),
            Some(associations::rate_below_minimum_message(&format!(
                "rate({} minutes)",
                minimum - 1
            ))),
        ),
        (
            "the shortest rate an expression can name",
            "rate(1 minute)".to_string(),
            Some(associations::rate_below_minimum_message("rate(1 minute)")),
        ),
        (
            "a rate AT the minimum, which is served",
            format!("rate({minimum} minutes)"),
            None,
        ),
        (
            "a rate in hours, past the minimum",
            "rate(2 hours)".to_string(),
            None,
        ),
        (
            "a rate whose unit nothing measures",
            "rate(2 fortnights)".to_string(),
            Some(associations::INVALID_SCHEDULE.to_string()),
        ),
        (
            "an expression claiming no form at all",
            "every 30 minutes".to_string(),
            Some(associations::UNSUPPORTED_SCHEDULE_FORM.to_string()),
        ),
        (
            "a cron body with no cron(...) around it",
            "0 2 ? * SUN *".to_string(),
            Some(associations::UNSUPPORTED_SCHEDULE_FORM.to_string()),
        ),
        (
            "a form keyword with no parentheses",
            "rate 30 minutes".to_string(),
            Some(associations::UNSUPPORTED_SCHEDULE_FORM.to_string()),
        ),
        (
            "a form keyword this service names nothing",
            "every(30 minutes)".to_string(),
            Some(associations::UNSUPPORTED_SCHEDULE_FORM.to_string()),
        ),
        (
            "an instant that is no instant",
            "at(the first of July)".to_string(),
            Some(associations::INVALID_SCHEDULE.to_string()),
        ),
        (
            "a cron expression the service reads",
            "cron(0 2 ? * SUN *)".to_string(),
            None,
        ),
    ];

    for (case, expression, refusal) in rows {
        // Both writes of an association hold the expression to the one rule, so each row is
        // sent through the create and through the update.
        let writes: Vec<(&str, &str, Value)> = vec![
            (
                "create",
                "CreateAssociation",
                json!({"Name": AGENT, "ScheduleExpression": expression}),
            ),
            (
                "update",
                "UpdateAssociation",
                json!({"AssociationId": held, "ScheduleExpression": expression}),
            ),
        ];
        for (write, operation, body) in writes {
            let case = format!("{case} ({write})");
            let (status, parsed) = call(&router, operation, &body).await;
            match &refusal {
                Some(expected) => {
                    assert_refused(&case, status, &parsed, "InvalidSchedule", expected);
                }
                None => assert_eq!(
                    status, 200,
                    "case {case:?} ({expression}): expected the schedule to be served, got \
                     {status} with {parsed}"
                ),
            }
        }
    }
}

/// RULE: `TargetMaps` belong to an Automation runbook, and an update cannot change the TYPE
/// of document an association applies.
#[tokio::test]
async fn target_maps_and_the_document_type_are_refused_for_the_document_they_name() {
    let router = router();
    let command = association_id(
        &router,
        "a command association",
        &json!({"Name": AGENT, "Targets": [{"Key": "InstanceIds", "Values": ["i-0abc1234"]}]}),
    )
    .await;
    let runbook = association_id(
        &router,
        "a runbook association",
        &json!({"Name": RUNBOOK, "Parameters": runbook_parameters()}),
    )
    .await;

    // (case, operation, request, code, message)
    let rows: Vec<(&str, &str, Value, &str, String)> = vec![
        (
            "a create naming maps for a command document",
            "CreateAssociation",
            json!({"Name": AGENT, "TargetMaps": target_map()}),
            "InvalidParameters",
            associations::TARGET_MAPS_ONLY_IN_AUTOMATION.to_string(),
        ),
        (
            "a create naming maps for a command document that also needs parameters",
            "CreateAssociation",
            json!({"Name": SHELL, "TargetMaps": target_map()}),
            "InvalidParameters",
            associations::TARGET_MAPS_ONLY_IN_AUTOMATION.to_string(),
        ),
        (
            "a create naming maps beside criteria, for a command document",
            "CreateAssociation",
            json!({
                "Name": AGENT,
                "Targets": [{"Key": "InstanceIds", "Values": ["i-0abc1234"]}],
                "TargetMaps": target_map(),
            }),
            "InvalidParameters",
            associations::TARGET_MAPS_ONLY_IN_AUTOMATION.to_string(),
        ),
        (
            "an update naming maps for the command document it applies",
            "UpdateAssociation",
            json!({"AssociationId": command, "TargetMaps": target_map()}),
            "InvalidParameters",
            associations::TARGET_MAPS_ONLY_IN_AUTOMATION.to_string(),
        ),
        (
            "an update moving a command association onto a runbook",
            "UpdateAssociation",
            json!({
                "AssociationId": command,
                "Name": RUNBOOK,
                "Parameters": runbook_parameters(),
            }),
            "InvalidDocument",
            associations::document_type_change_message("Command", "Automation"),
        ),
        (
            "an update moving a runbook association onto a command document",
            "UpdateAssociation",
            json!({"AssociationId": runbook, "Name": AGENT}),
            "InvalidDocument",
            associations::document_type_change_message("Automation", "Command"),
        ),
        (
            "a runbook association naming criteria beside its maps",
            "CreateAssociation",
            json!({
                "Name": RUNBOOK,
                "Parameters": runbook_parameters(),
                "Targets": [{"Key": "InstanceIds", "Values": ["i-0abc1234"]}],
                "TargetMaps": target_map(),
            }),
            "InvalidTargetMaps",
            associations::TARGETS_AND_TARGET_MAPS.to_string(),
        ),
    ];

    for (case, operation, body, code, expected) in rows {
        let (status, parsed) = call(&router, operation, &body).await;
        assert_refused(case, status, &parsed, code, &expected);
    }

    // The same gate through a batch entry, and the runbook the maps DO belong to is served.
    let (code, message) = batched_failure(
        &router,
        "a batch entry naming maps for a command document",
        &json!({"Name": AGENT, "TargetMaps": target_map()}),
    )
    .await;
    assert_eq!(
        (code.as_str(), message.as_str()),
        (
            "InvalidParameters",
            associations::TARGET_MAPS_ONLY_IN_AUTOMATION
        ),
        "a batch entry states the same gate as the single create"
    );
    let applied = created(
        &router,
        "a runbook applied through a target map",
        &json!({
            "Name": RUNBOOK,
            "Parameters": runbook_parameters(),
            "TargetMaps": target_map(),
        }),
    )
    .await;
    assert_eq!(
        applied["Name"].as_str(),
        Some(RUNBOOK),
        "the runbook a target map names is applied, got {applied}"
    );
}
