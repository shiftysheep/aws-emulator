// SPDX-License-Identifier: CC0-1.0

//! Which MODELLED ERROR a refusal of this service carries, end to end over the front door.
//!
//! RULE under test: a refusal carries the modelled error of the FAULT the request committed,
//! and that error's own sentence over the value the request carried — so a client branching on
//! the code learns which input to correct:
//!
//! * a filter key that names no attribute of the type the read filters is a fault in the
//!   filter's NAME (`InvalidFilter`, "the filter name isn't valid", naming the attribute), not
//!   a generic request-shape fault;
//! * a filter VALUE whose type is not the one its key's attribute is compared as is a fault in
//!   the filter too (`InvalidFilter`, naming the attribute and the value);
//! * a data TYPE NAME the service does not publish is a type-name fault
//!   (`InvalidTypeNameException`, naming the submitted name and the rules a type name has to
//!   satisfy) where the request declares the GROUP an aggregation counts over, not an
//!   aggregator fault;
//! * a filter key that spells a published key FORM and fills its variable part with nothing
//!   (`tag:` naming no tag key) is a fault in the value that form takes, so it is the
//!   operation's own modelled filter-value error;
//! * a `name:label` selector whose label breaks the parameter-label grammar is an input fault
//!   (`ValidationException`, naming the offending label), not a version the parameter does not
//!   carry;
//! * a target whose KEY or VALUE is not one an automation resolves targets by is a fault in
//!   the execution's PARAMETERS (`InvalidAutomationExecutionParametersException`), while
//!   well-formed targets that resolve to nothing refuse nothing at all.
//!
//! Every case goes through the wire a client uses — `POST /` with `X-Amz-Target:
//! AmazonSSM.<Operation>` over `awsJson1_1`, on the router this crate's suites share — and
//! every resource a case needs is created through this service's own operations (or, for a
//! managed node, through the one registration seam the sibling node suites use), so no row
//! can pass on an echoed request.
//!
//! The tables span what the rule generalises over: WHICH operation answers (three compliance
//! reads, two managed-node describes, the OpsData summary, the patch-state read, the parameter
//! read, the automation start), WHICH member carried the offending value, and WHICH way the
//! value is wrong.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::compliance_items::register;
use crate::parameter_store::{call, error_code, error_message, router_with_engine, REGION};

/// A node id the modelled `InstanceId` pattern admits, registered where a row needs a node
/// that exists.
const REGISTERED_NODE: &str = "i-0123456789abcdef0";

/// A node id of the same form the Region holds no managed node for.
const UNREGISTERED_NODE: &str = "i-0fedcba987654321f";

/// The runbook every automation row starts, by the name it is created under.
const RUNBOOK: &str = "Refusal-Identity-Runbook";

/// How the service states a filter key naming an attribute no type of the read defines,
/// written out here independently of the service.
fn undefined_attribute(key: &str) -> String {
    format!("Attribute name '{key}' is not defined for the given type")
}

/// How the service states a type name that names no OpsData type: the submitted name and the
/// rules a type name has to satisfy, written out here independently of the service.
fn invalid_type_name(type_name: &str) -> String {
    format!(
        "Resource type name [{type_name}] is invalid. Type name is case sensitive, such as \
         AWS:OPsITeM is invalid;  Type name must start with either 'AWS:' or 'Custom:';  \
         Custom inventory type name must satisfy regular expression pattern: \
         ^(Custom:)([a-zA-Z0-9]{{3,93}})$"
    )
}

/// How the service states a patch-state filter value whose type is not the one its count is
/// compared as, written out here independently of the service.
fn filter_value_of_wrong_type(key: &str, value: &str) -> String {
    format!("Inventory filter with attribute {key} has input data ({value}) with an incorrect type.")
}

/// How the service states a label that breaks the label grammar, written out here
/// independently of the service: the label the request carried, then the grammar.
fn invalid_label_format(label: &str) -> String {
    format!(
        "Invalid label format {label}. A label name can't be prefixed with numbers, \"ssm\", \
         or \"aws\" (case-insensitive). You can specify letters, numbers, and the following \
         symbols: period (.), dash (-), or underscore (_)."
    )
}

/// RULE: each refusal carries the modelled error of the fault class it belongs to, and that
/// error's sentence over the value the request carried.
///
/// The rows differ along the operation that answers, the member that carried the offending
/// value, and the way it is wrong.
#[tokio::test]
async fn a_refusal_carries_the_modelled_error_of_the_fault_it_reports() {
    let (router, _engine) = router_with_engine();

    // (case, operation, request, the modelled error, the sentence it carries)
    let rows: Vec<(&str, &str, Value, &str, String)> = vec![
        // A compliance filter key naming no member of a compliance item: the filter-NAME
        // fault, from each of the three reads that take such a filter.
        (
            "a compliance item read filtering on an attribute no type defines",
            "ListComplianceItems",
            json!({ "Filters": [{ "Key": "Colour", "Values": ["blue"] }] }),
            "InvalidFilter",
            undefined_attribute("Colour"),
        ),
        (
            "a compliance roll-up filtering on an attribute no type defines",
            "ListComplianceSummaries",
            json!({ "Filters": [{ "Key": "Colour", "Values": ["blue"] }] }),
            "InvalidFilter",
            undefined_attribute("Colour"),
        ),
        (
            "a per-resource roll-up filtering on an attribute no type defines",
            "ListResourceComplianceSummaries",
            json!({ "Filters": [{ "Key": "ResourceColour", "Values": ["blue"] }] }),
            "InvalidFilter",
            undefined_attribute("ResourceColour"),
        ),
        // The patch-state read: the KEY is a request-shape fault and the VALUE's TYPE is a
        // fault in the filter, so the two faults answer differently.
        (
            "a patch-state filter comparing a count with something that is no integer",
            "DescribeInstancePatchStatesForPatchGroup",
            json!({
                "PatchGroup": "production",
                "Filters": [{ "Key": "MissingCount", "Type": "Equal", "Values": ["several"] }],
            }),
            "InvalidFilter",
            filter_value_of_wrong_type("MissingCount", "several"),
        ),
        (
            "a patch-state filter on a count this read does not know",
            "DescribeInstancePatchStatesForPatchGroup",
            json!({
                "PatchGroup": "production",
                "Filters": [{ "Key": "MissedCount", "Type": "Equal", "Values": ["1"] }],
            }),
            "ValidationException",
            "Unknown Filter Key: MissedCount".to_string(),
        ),
        // The OpsData summary: a type name outside the published list, where the request
        // declares the GROUP an aggregation counts over. A type name the request asks for the
        // DATA of — a result attribute, or the type part of a filter key — selects the nothing
        // that type reported instead
        // (`a_summary_asking_for_the_data_of_an_unpublished_type_reports_no_entities`).
        (
            "an OpsData summary counting over a type name nothing publishes",
            "GetOpsSummary",
            json!({ "Aggregators": [{
                "AggregatorType": "count",
                "TypeName": "AWS:NoSuchOpsDataType",
                "AttributeName": "Status",
            }] }),
            "InvalidTypeNameException",
            invalid_type_name("AWS:NoSuchOpsDataType"),
        ),
        // The managed-node describes: the `tag:` form naming no tag key, each answering
        // through its own modelled filter-value error.
        (
            "a node describe filtering on the tag form with no tag key",
            "DescribeInstanceInformation",
            json!({ "Filters": [{ "Key": "tag:", "Values": ["dev"] }] }),
            "InvalidInstanceInformationFilterValue",
            "tag: filter Key is invalid.".to_string(),
        ),
        (
            "a node property describe filtering on the tag form with no tag key",
            "DescribeInstanceProperties",
            json!({ "FiltersWithOperator": [{ "Key": "tag:", "Values": ["dev"] }] }),
            "InvalidInstancePropertyFilterValue",
            "tag: filter Key is invalid.".to_string(),
        ),
        (
            "a node describe filtering on a key outside the published vocabulary",
            "DescribeInstanceInformation",
            json!({ "Filters": [{ "Key": "PlatformName", "Values": ["Amazon Linux"] }] }),
            "ValidationException",
            "PlatformName filter Key is invalid.".to_string(),
        ),
    ];

    for (case, operation, body, expected_code, expected_message) in rows {
        let (status, answered) = call(&router, operation, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 from {operation}, got {status} with {answered}"
        );
        assert_eq!(
            error_code(&answered),
            expected_code,
            "case {case:?}: expected {expected_code}, got {answered}"
        );
        assert_eq!(
            error_message(&answered),
            expected_message,
            "case {case:?}: expected {expected_message:?}, got {answered}"
        );
    }
}

/// RULE, the parameter half: a `name:label` selector is held to the label grammar before a
/// version is resolved, so a label the grammar does not admit is the input fault
/// `ValidationException` naming it, while a label the grammar admits that no version carries
/// is still the version miss.
///
/// The rows span what the grammar generalises over: the reserved prefixes (either case), a
/// leading number, and characters outside the admitted set — beside the two controls, a label
/// that IS admitted and a version selector, which no label grammar applies to.
#[tokio::test]
async fn a_label_selector_is_held_to_the_label_grammar_before_a_version_is_resolved() {
    let (router, _engine) = router_with_engine();
    let name = "/refusal/identity/parameter";
    let (status, written) = call(
        &router,
        "PutParameter",
        &json!({ "Name": name, "Type": "String", "Value": "a-value" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the parameter every row reads must be written, got {status} with {written}"
    );

    // (case, the selector, the modelled error the read answers with)
    let rows: Vec<(&str, &str, &str)> = vec![
        ("the reserved aws prefix", "awsrelease", "ValidationException"),
        ("the reserved aws prefix in another case", "AWSRelease", "ValidationException"),
        ("the reserved ssm prefix", "ssmrelease", "ValidationException"),
        ("the reserved ssm prefix in another case", "SSMRelease", "ValidationException"),
        ("a label beginning with a number", "1release", "ValidationException"),
        ("a character outside the admitted set", "release!", "ValidationException"),
        ("a slash, which the set does not admit", "release/1", "ValidationException"),
        // The controls: a label the grammar admits that nothing carries is the version miss,
        // and an all-number selector names a VERSION rather than a label.
        ("a label the grammar admits", "release.1-a_b", "ParameterVersionNotFound"),
        ("a version the parameter does not hold", "99", "ParameterVersionNotFound"),
    ];

    for (case, selector, expected_code) in rows {
        let (status, answered) = call(
            &router,
            "GetParameter",
            &json!({ "Name": format!("{name}:{selector}") }),
        )
        .await;
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, expected_code),
            "case {case:?} ({selector}): expected 400 {expected_code}, got {status} with \
             {answered}"
        );
        if expected_code == "ValidationException" {
            assert_eq!(
                error_message(&answered),
                invalid_label_format(selector),
                "case {case:?}: expected the refusal to name the offending label, got {answered}"
            );
        }
    }
}

/// RULE, the automation half: a target whose KEY is not one an automation resolves targets by,
/// and one whose VALUES are not values that key admits, are faults in the execution's
/// PARAMETERS — while a target naming a node this Region holds is served.
///
/// The rows span the ways a target's values miss what its key admits: an id the Region holds
/// no node for, an id that is no node id at all, and a key carrying no value to select by;
/// plus a key outside the vocabulary an automation draws target keys from, under both node-id
/// spellings.
#[tokio::test]
async fn an_automation_target_this_region_cannot_resolve_is_a_parameter_refusal() {
    let (router, engine) = router_with_engine();
    create_runbook(&router).await;
    register(&engine, REGION, REGISTERED_NODE);

    // (case, the targets, the sentence the refusal carries)
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "a node id this Region holds no managed node for",
            json!([{ "Key": "InstanceIds", "Values": [UNREGISTERED_NODE] }]),
            "Invalid target value for key InstanceIds".to_string(),
        ),
        (
            "a value that is no node id at all",
            json!([{ "Key": "InstanceIds", "Values": ["not-a-node-id"] }]),
            "Invalid target value for key InstanceIds".to_string(),
        ),
        (
            "the EC2 spelling of the node-id form over an unheld id",
            json!([{ "Key": "AWS::EC2::Instance", "Values": [UNREGISTERED_NODE] }]),
            "Invalid target value for key AWS::EC2::Instance".to_string(),
        ),
        (
            "a key carrying no value to select by",
            json!([{ "Key": "ParameterValues", "Values": [] }]),
            "Invalid target value for key ParameterValues".to_string(),
        ),
        (
            "a key outside the vocabulary an automation resolves targets by",
            json!([{ "Key": "Unsupported", "Values": ["anything"] }]),
            "Target key can have only following values : ParameterValues, ResourceGroup or \
             begin with tag:, AWS::EC2::Instance, InstanceIds, instanceids, CloudConnector, \
             AzureCloudConnector, GcpCloudConnector"
                .to_string(),
        ),
    ];

    for (case, targets, says) in rows {
        let (status, answered) = call(
            &router,
            "StartAutomationExecution",
            &json!({
                "DocumentName": RUNBOOK,
                "TargetParameterName": "Node",
                "Targets": targets,
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {answered}"
        );
        assert_eq!(
            error_code(&answered),
            "InvalidAutomationExecutionParametersException",
            "case {case:?}: expected the execution's own parameter refusal, got {answered}"
        );
        assert_eq!(
            error_message(&answered),
            says,
            "case {case:?}: expected {says:?}, got {answered}"
        );
    }

    // The control: the same start over a node this Region DOES hold is served, so the rows
    // above refuse the target rather than the form of the request.
    let (status, started) = call(
        &router,
        "StartAutomationExecution",
        &json!({
            "DocumentName": RUNBOOK,
            "TargetParameterName": "Node",
            "Targets": [{ "Key": "InstanceIds", "Values": [REGISTERED_NODE] }],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "a target naming a node this Region holds is served, got {status} with {started}"
    );
    assert!(
        started["AutomationExecutionId"]
            .as_str()
            .is_some_and(|id| !id.is_empty()),
        "a served start reports the execution it minted, got {started}"
    );
}

/// Create the runbook the automation rows start: one sleeping step, with the parameter the
/// targets are bound to.
async fn create_runbook(router: &MultiServiceRouter) {
    let content = json!({
        "schemaVersion": "0.3",
        "parameters": { "Node": { "type": "String" } },
        "mainSteps": [{
            "name": "wait",
            "action": "aws:sleep",
            "inputs": { "Duration": "PT0S" },
        }],
    });
    let (status, created) = call(
        router,
        "CreateDocument",
        &json!({
            "Name": RUNBOOK,
            "DocumentType": "Automation",
            "DocumentFormat": "JSON",
            "Content": content.to_string(),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the runbook every automation row starts must be created, got {status} with {created}"
    );
}
