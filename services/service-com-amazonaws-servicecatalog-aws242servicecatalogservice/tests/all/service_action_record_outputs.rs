// SPDX-License-Identifier: CC0-1.0

//! What the record of an EXECUTION of a self-service action reports about the run itself.
//!
//! RULE under test: **the record of an execution of a self-service action reports one
//! `RecordOutput` per output the automation it ran declares at DOCUMENT level, keyed by the
//! `<step>.<output>` name the runbook declares it by and carrying the values that run
//! produced — and the record reaches a terminal status only once the service that runs that
//! automation has answered that it ended, however long it takes.**
//!
//! Why it matters: `RecordOutputs` is how a client learns the RESULT of a self-service
//! action. A client that executes an action, polls `DescribeRecord` to a terminal status and
//! then reads its own value back by the key the runbook declares it under cannot tell "the
//! automation produced nothing" from "the result was dropped", and a workflow that chains
//! that value into a later step breaks on a record the service nonetheless reports as
//! complete.
//!
//! The rows differ along what the rule generalises over: how many outputs the runbook
//! declares at document level (none, one, several), which steps produce them, and how many
//! values one output holds. Every value asserted on is read back from the service that
//! produced it — Systems Manager's own report of the automation — so nothing here is
//! asserted against a constant the emulator could have invented.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_portfolio, create_product, emulator_with_automation_services,
    first_provisioning_artifact_id, seed_launch_path, ssm,
};

/// How long a poll keeps looking for a condition the emulator's clock owes before it gives
/// up. Far longer than any span this emulator settles on, so a loaded or slow host cannot
/// fail a case a fast one passes: every loop below waits for the CONDITION, never for a
/// fixed time.
const POLL_DEADLINE: std::time::Duration = std::time::Duration::from_secs(90);

/// How long a poll waits between two looks.
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(50);

/// `ProvisionedProductStatus`'s stable value, "ready to perform any operation"
/// (`smithy_query query="shape" shape="ProvisionedProductStatus"`: AVAILABLE, UNDER_CHANGE,
/// TAINTED, ERROR, PLAN_IN_PROGRESS).
const AVAILABLE: &str = "AVAILABLE";

/// `RecordStatus`'s terminal value for an operation that completed
/// (`smithy_query query="shape" shape="RecordStatus"`: CREATED, IN_PROGRESS,
/// IN_PROGRESS_IN_ERROR, SUCCEEDED, FAILED).
const SUCCEEDED: &str = "SUCCEEDED";

/// `RecordStatus`'s non-terminal first value: "the request was created but the operation has
/// not started".
const CREATED: &str = "CREATED";

/// The `OutputKey` the record of an execution reports the action it ran under, and the one it
/// reports the automation that run started under — Service Catalog's own two entries, which
/// the runbook's outputs are reported BETWEEN.
const PROVISIONED_PRODUCT_ACTION_ID: &str = "ProvisionedProductActionId";
const AUTOMATION_EXECUTION_ID: &str = "AutomationExecutionID";

/// The `AutomationExecutionStatus` values an automation has ENDED at, of the ones Systems
/// Manager documents for a run: the statuses it goes no further from.
const ENDED_AUTOMATION_STATUSES: &[&str] = &[
    "Success",
    "CompletedWithSuccess",
    "Failed",
    "CompletedWithFailure",
    "TimedOut",
    "Cancelled",
    "Rejected",
    "Exited",
];

/// The parameter the runbooks below read back through an API call of their own, and the value
/// the test stores in it: the output a step reports is the value the call really answered, so
/// the value is this suite's own rather than anything the runbook spells.
const PROBE_PARAMETER: &str = "/service-catalog/probe";
const PROBE_VALUE: &str = "stored-by-the-runbook";

/// Two parameter names nothing stores, which `GetParameters` answers as its
/// `InvalidParameters` — a list, so the output selected over it holds SEVERAL values.
const ABSENT_PARAMETERS: [&str; 2] = [
    "/service-catalog/absent-one",
    "/service-catalog/absent-two",
];

/// One row of the table: a runbook, what it declares at document level, and the outputs its
/// run must produce.
struct OutputsCase {
    case: &'static str,
    /// The runbook's `mainSteps`.
    steps: Value,
    /// The runbook's document-level `outputs`, each one step's output as `<step>.<output>`.
    declared: &'static [&'static str],
    /// The `OutputValue` the record must report for each declared output, keyed by the
    /// runbook's own `<step>.<output>` name: the values the run produced, stated as the list
    /// an automation output is.
    expected: Vec<(&'static str, String)>,
}

/// The rows: a runbook declaring no output at all, one declaring a single output of one
/// value, and one declaring several outputs — across two steps, one of them holding a list of
/// values.
fn cases() -> Vec<OutputsCase> {
    vec![
        OutputsCase {
            case: "a runbook that declares no output at all",
            steps: json!([{
                "name": "touch",
                "action": "aws:executeAwsApi",
                "inputs": {
                    "Service": "ssm",
                    "Api": "PutParameter",
                    "Name": "/service-catalog/touched",
                    "Value": "touched-by-the-runbook",
                    "Type": "String",
                },
            }]),
            declared: &[],
            expected: Vec::new(),
        },
        OutputsCase {
            case: "a runbook declaring one output of one value",
            steps: json!([{
                "name": "readBack",
                "action": "aws:executeAwsApi",
                "inputs": {"Service": "ssm", "Api": "GetParameter", "Name": PROBE_PARAMETER},
                "outputs": [
                    {"Name": "Stored", "Selector": "$.Parameter.Value", "Type": "String"}
                ],
            }]),
            declared: &["readBack.Stored"],
            expected: vec![("readBack.Stored", format!("['{PROBE_VALUE}']"))],
        },
        OutputsCase {
            case: "a runbook declaring several outputs, one of them a list of values",
            steps: json!([
                {
                    "name": "readBack",
                    "action": "aws:executeAwsApi",
                    "inputs": {"Service": "ssm", "Api": "GetParameter", "Name": PROBE_PARAMETER},
                    "outputs": [
                        {"Name": "Stored", "Selector": "$.Parameter.Value", "Type": "String"},
                        {"Name": "Named", "Selector": "$.Parameter.Name", "Type": "String"},
                    ],
                },
                {
                    "name": "lookUp",
                    "action": "aws:executeAwsApi",
                    "inputs": {
                        "Service": "ssm",
                        "Api": "GetParameters",
                        "Names": ABSENT_PARAMETERS,
                    },
                    "outputs": [
                        {
                            "Name": "Unknown",
                            "Selector": "$.InvalidParameters",
                            "Type": "StringList",
                        }
                    ],
                    "isEnd": true,
                },
            ]),
            declared: &["readBack.Stored", "readBack.Named", "lookUp.Unknown"],
            expected: vec![
                (
                    "lookUp.Unknown",
                    format!("['{}', '{}']", ABSENT_PARAMETERS[0], ABSENT_PARAMETERS[1]),
                ),
                ("readBack.Named", format!("['{PROBE_PARAMETER}']")),
                ("readBack.Stored", format!("['{PROBE_VALUE}']")),
            ],
        },
    ]
}

/// RULE: every document-level output of the automation a self-service action ran is reported
/// as its own `RecordOutput`, under the runbook's own key and with the values that run
/// produced, beside the action and the automation the record already reports.
#[tokio::test]
async fn an_executions_record_reports_every_output_the_automation_produced() {
    for (index, case) in cases().into_iter().enumerate() {
        let router = emulator_with_automation_services();
        let document = format!("ServiceCatalog-ReadBack-{index}");
        given_the_probe(&router, case.case).await;
        create_runbook(&router, case.case, &document, &case.steps, case.declared).await;
        let launched = launch(&router, &format!("outputs-{index}")).await;
        let action_id = create_service_action(&router, case.case, &document, index).await;
        associate(&router, case.case, &launched, &action_id).await;

        let (status, executed) = call(
            &router,
            "ExecuteProvisionedProductServiceAction",
            &json!({
                "ProvisionedProductId": launched.provisioned_product_id,
                "ServiceActionId": action_id,
                "ExecuteToken": format!("execute-outputs-{index}"),
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: executing the action: expected 200, got {status} with {executed}",
            case.case
        );
        let record_id = executed["RecordDetail"]["RecordId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: no RecordId in {executed}", case.case))
            .to_string();

        // The record completes when the AUTOMATION does, so it is polled to its terminal
        // status rather than waited out: every look that finds it terminal is checked
        // against the automation's own report, which is read FIRST — an automation Systems
        // Manager has not reported ended cannot have a completed record, however long this
        // service's own span was.
        let settled = record_settles_to(&router, case.case, &record_id, &document).await;

        // What the automation produced, as the service that RAN it reports it: the record's
        // own entries are checked against these rather than against anything this suite
        // spells, so a record that invented an output could not pass.
        let started = automation_execution_ids(&router, case.case, &document).await;
        assert_eq!(
            started.len(),
            1,
            "case {:?}: expected the one automation the execution started, got {started:?}",
            case.case
        );
        let automation = automation_execution(&router, case.case, &started[0]).await;
        let produced = automation["Outputs"]
            .as_object()
            .unwrap_or_else(|| panic!("case {:?}: no Outputs map in {automation}", case.case));
        assert_eq!(
            produced.len(),
            case.declared.len(),
            "case {:?}: expected one automation output per declared output, got {automation}",
            case.case
        );

        // The record reports the resource-less execution's three parts in Service Catalog's
        // own order: the action it ran, then every output the automation produced, then the
        // automation itself.
        let mut expected: Vec<(String, String)> = vec![(
            PROVISIONED_PRODUCT_ACTION_ID.to_string(),
            action_id.clone(),
        )];
        for (key, value) in &case.expected {
            // The value this suite expects is the one Systems Manager reports for that same
            // key, stated as the list an automation output is.
            assert_eq!(
                produced.get(*key).map(stated_values).as_deref(),
                Some(value.as_str()),
                "case {:?}: expected the automation to report {key} as {value}, got {automation}",
                case.case
            );
            expected.push(((*key).to_string(), value.clone()));
        }
        expected.push((AUTOMATION_EXECUTION_ID.to_string(), started[0].clone()));

        let reported = record_outputs(case.case, &settled);
        assert_eq!(
            reported, expected,
            "case {:?}: expected the record to report every output the automation produced \
             under the runbook's own key, got {settled}",
            case.case
        );
    }
}

/// The `(OutputKey, OutputValue)` pairs one `DescribeRecord` body reports, in the order it
/// reports them.
fn record_outputs(case: &str, described: &Value) -> Vec<(String, String)> {
    described["RecordOutputs"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no RecordOutputs list in {described}"))
        .iter()
        .map(|output| {
            let key = output["OutputKey"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: an output has no key: {output}"));
            let value = output["OutputValue"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: output {key} has no value: {output}"));
            (key.to_string(), value.to_string())
        })
        .collect()
}

/// One automation output as a record states it: the list of values that output holds, each
/// quoted — the form Service Catalog states an automation's output list in.
fn stated_values(values: &Value) -> String {
    let stated: Vec<String> = values
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .map(|value| format!("'{}'", value.as_str().unwrap_or_default()))
        .collect();
    format!("[{}]", stated.join(", "))
}

/// Look at one record until it reports a terminal status, and answer the whole
/// `DescribeRecord` body reported then.
///
/// Every look reads the AUTOMATION first: a record the service reports as completed must be
/// one whose automation Systems Manager has already reported ended, so a status read after
/// that is checked against it.
async fn record_settles_to(
    router: &MultiServiceRouter,
    case: &str,
    record_id: &str,
    document: &str,
) -> Value {
    let started = std::time::Instant::now();
    loop {
        let ended = automation_ended(router, case, document).await;
        let (status, described) = call(router, "DescribeRecord", &json!({"Id": record_id})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeRecord({record_id}): expected 200, got {status} with \
             {described}"
        );
        let detail = described["RecordDetail"].clone();
        let reported = detail["Status"].as_str().unwrap_or_default();
        if reported != CREATED {
            assert!(
                ended,
                "case {case:?}: the record reports {reported} while Systems Manager has not \
                 reported the automation ended: {detail}"
            );
            assert_eq!(
                reported, SUCCEEDED,
                "case {case:?}: expected the execution of an automation that ran to complete, \
                 got {described}"
            );
            return described;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: expected record {record_id} to complete, last reported {detail}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Whether Systems Manager reports the automation of `document` as ENDED — `false` while it
/// has started none, which is what a look before the start sees.
async fn automation_ended(router: &MultiServiceRouter, case: &str, document: &str) -> bool {
    let ids = automation_execution_ids(router, case, document).await;
    let Some(id) = ids.first() else {
        return false;
    };
    let execution = automation_execution(router, case, id).await;
    let status = execution["AutomationExecutionStatus"]
        .as_str()
        .unwrap_or_default();
    ENDED_AUTOMATION_STATUSES.contains(&status)
}

/// Systems Manager's own report of one automation execution.
async fn automation_execution(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let (status, read) = ssm(
        router,
        "GetAutomationExecution",
        &json!({"AutomationExecutionId": id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetAutomationExecution({id}): expected 200, got {status} with {read}"
    );
    read["AutomationExecution"].clone()
}

/// The ids of the automation executions Systems Manager holds for `document`.
async fn automation_execution_ids(
    router: &MultiServiceRouter,
    case: &str,
    document: &str,
) -> Vec<String> {
    let (status, described) = ssm(router, "DescribeAutomationExecutions", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeAutomationExecutions: expected 200, got {status} with {described}"
    );
    described["AutomationExecutionMetadataList"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no execution list in {described}"))
        .iter()
        .filter(|execution| execution["DocumentName"].as_str() == Some(document))
        .map(|execution| {
            execution["AutomationExecutionId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: an execution has no id: {execution}"))
                .to_string()
        })
        .collect()
}

/// Store the parameter the runbooks read back, through Systems Manager's own front door.
async fn given_the_probe(router: &MultiServiceRouter, case: &str) {
    let (status, put) = ssm(
        router,
        "PutParameter",
        &json!({"Name": PROBE_PARAMETER, "Value": PROBE_VALUE, "Type": "String"}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the parameter the runbook reads must be stored first, got {status} with \
         {put}"
    );
}

/// Create one Automation runbook of `steps` declaring `declared` at document level, as an
/// administrator stages the document a self-service action names.
async fn create_runbook(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    steps: &Value,
    declared: &[&str],
) {
    let content = json!({
        "schemaVersion": "0.3",
        "description": "Reads one value back.",
        "mainSteps": steps,
        "outputs": declared,
    });
    let (status, created) = ssm(
        router,
        "CreateDocument",
        &json!({
            "Name": name,
            "DocumentType": "Automation",
            "Content": content.to_string(),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the runbook {name} must be created first, got {status} with {created}"
    );
}

/// One seeded, launched provisioned product: the product and version it was provisioned from
/// and its own id.
struct Launched {
    product_id: String,
    provisioning_artifact_id: String,
    provisioned_product_id: String,
}

/// Provision one product through its own portfolio and wait for the launch to settle, so the
/// action is executed on a provisioned product in a status that allows actions.
async fn launch(router: &MultiServiceRouter, name: &str) -> Launched {
    let portfolio_id =
        create_portfolio(router, &format!("{name}-portfolio"), "acme", &[], name).await;
    let product_id = create_product(router, &format!("{name}-product"), name).await;
    seed_launch_path(router, &product_id, &portfolio_id).await;
    let provisioning_artifact_id = first_provisioning_artifact_id(router, &product_id).await;
    let (status, provisioned) = call(
        router,
        "ProvisionProduct",
        &json!({
            "ProductId": product_id,
            "ProvisioningArtifactId": provisioning_artifact_id,
            "ProvisionedProductName": format!("{name}-stack"),
            "ProvisionToken": format!("{name}-provision"),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "provisioning {name}: expected 200, got {status} with {provisioned}"
    );
    let provisioned_product_id = provisioned["RecordDetail"]["ProvisionedProductId"]
        .as_str()
        .unwrap_or_else(|| panic!("provisioning {name}: no ProvisionedProductId in {provisioned}"))
        .to_string();
    provisioned_product_settles(router, name, &provisioned_product_id).await;
    Launched {
        product_id,
        provisioning_artifact_id,
        provisioned_product_id,
    }
}

/// Look at the provisioned product until its launch has settled.
async fn provisioned_product_settles(
    router: &MultiServiceRouter,
    case: &str,
    provisioned_product_id: &str,
) {
    let started = std::time::Instant::now();
    loop {
        let (status, described) = call(
            router,
            "DescribeProvisionedProduct",
            &json!({"Id": provisioned_product_id}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeProvisionedProduct: expected 200, got {status} with \
             {described}"
        );
        let detail = described["ProvisionedProductDetail"].clone();
        if detail["Status"].as_str() == Some(AVAILABLE) {
            return;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: expected the provisioned product to reach {AVAILABLE}, last reported \
             {detail}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Create one `SSM_AUTOMATION` self-service action naming `document` and answer the id the
/// service minted.
async fn create_service_action(
    router: &MultiServiceRouter,
    case: &str,
    document: &str,
    index: usize,
) -> String {
    let (status, created) = call(
        router,
        "CreateServiceAction",
        &json!({
            "Name": format!("read-back-{index}"),
            "DefinitionType": "SSM_AUTOMATION",
            "Definition": {"Name": document, "Version": "1"},
            "IdempotencyToken": format!("action-{index}"),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateServiceAction: expected 200, got {status} with {created}"
    );
    created["ServiceActionDetail"]["ServiceActionSummary"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no Id in {created}"))
        .to_string()
}

/// Associate the action with the version the provisioned product was provisioned from, which
/// is what makes it available on that provisioned product.
async fn associate(
    router: &MultiServiceRouter,
    case: &str,
    launched: &Launched,
    service_action_id: &str,
) {
    let (status, body) = call(
        router,
        "AssociateServiceActionWithProvisioningArtifact",
        &json!({
            "ProductId": launched.product_id,
            "ProvisioningArtifactId": launched.provisioning_artifact_id,
            "ServiceActionId": service_action_id,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: associating the action: expected 200, got {status} with {body}"
    );
}
