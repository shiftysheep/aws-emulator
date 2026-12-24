// SPDX-License-Identifier: CC0-1.0

//! What a stack operation reports when a declaration writes, in a MAP-valued property, a key the
//! resource type's registry schema does not admit — end to end over the awsQuery wire.
//!
//! RULE: CloudFormation validates each declared resource against its resource type's registry
//! schema before invoking any provider, and a property that schema states as an object whose
//! KEYS are constrained by a pattern admits no member outside it — so a map carrying such a key
//! fails the operation at that stage: nothing is asked of the service that owns the resource, no
//! resource of the stack is created or reports an event of its own, the stack carries
//! CloudFormation's own summary over the stage's errors, and the diagnosis is the validation
//! result recorded for the resource it failed on — `Unsupported property [<key>]`, the same
//! sentence a member the type does not have earns, at the JSON pointer of the MAP that carried
//! the key.
//!
//! The rows differ along what the rule generalises over: which character takes the key outside
//! the admitted form and where in the key it sits (a hyphen, a dot, a space, a leading digit, a
//! leading underscore), how many keys the map carries and which of them the stage names, and —
//! on the other side of the rule — a map of keys the form admits, which is deployed and whose
//! variables AWS AppSync itself then holds.
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::appsync_event_and_merged_api_resources::appsync;
use crate::harness::{call, create_stack, member, router, settled_stack, xml_blocks, xml_text, REGION};
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The validation CloudFormation names for the check that holds a declaration's properties to
/// its type's schema. Source: `state::property_validation::PROPERTY_VALIDATION`.
const PROPERTY_VALIDATION: &str = "PROPERTY_VALIDATION";

/// The `EventType` a validation result is reported under, from the model's `EventType` enum
/// (`smithy_query(query="shape", shape="EventType")`).
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";

/// `OperationEvent$ValidationFailureMode` for a validation whose failure was handled by FAILING
/// the operation, and `OperationEvent$ValidationStatus` for one the declaration did not pass.
const FAIL: &str = "FAIL";
const FAILED: &str = "FAILED";

/// The logical id every template below declares its API under.
const API: &str = "Graph";

/// The map-valued property whose keys the type's schema constrains.
const ENVIRONMENT_VARIABLES: &str = "EnvironmentVariables";

/// How CloudFormation reports a member a type's schema does not state — here the KEY a map
/// carried. Source: `state::property_validation::declared_properties::unsupported_property_reason`.
fn unsupported_property(key: &str) -> String {
    format!("Unsupported property [{key}]")
}

/// The JSON pointer of the judged element in the submitted template: the resource's own
/// declaration, its property document and the map that carried the key.
fn environment_variables_path() -> String {
    format!("/Resources/{API}/Properties/{ENVIRONMENT_VARIABLES}")
}

/// A template declaring one GraphQL API carrying `variables` as its environment variables — and
/// none at all where the row states none.
fn template(name: &str, variables: &[(&str, &str)]) -> String {
    let mut properties = json!({ "Name": name, "AuthenticationType": "API_KEY" });
    if !variables.is_empty() {
        let map: Map<String, Value> = variables
            .iter()
            .map(|(key, value)| ((*key).to_string(), Value::String((*value).to_string())))
            .collect();
        properties[ENVIRONMENT_VARIABLES] = Value::Object(map);
    }
    json!({
        "Resources": { API: { "Type": "AWS::AppSync::GraphQLApi", "Properties": properties } },
        "Outputs": { "ApiIdOut": { "Value": { "Fn::GetAtt": [API, "ApiId"] } } },
    })
    .to_string()
}

/// One row: the environment variables the declaration writes, and the key the validation must
/// name — `None` for a map whose every key the schema admits.
struct Row {
    case: &'static str,
    stack: &'static str,
    variables: &'static [(&'static str, &'static str)],
    refused: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "a key carrying a hyphen",
        stack: "appsync-env-key-hyphen",
        variables: &[("Deploy-Tier", "gold")],
        refused: Some("Deploy-Tier"),
    },
    Row {
        case: "a key carrying a dot",
        stack: "appsync-env-key-dot",
        variables: &[("Deploy.Tier", "gold")],
        refused: Some("Deploy.Tier"),
    },
    Row {
        case: "a key carrying a space",
        stack: "appsync-env-key-space",
        variables: &[("Deploy Tier", "gold")],
        refused: Some("Deploy Tier"),
    },
    Row {
        case: "a key beginning with a digit",
        stack: "appsync-env-key-digit",
        variables: &[("1Tier", "gold")],
        refused: Some("1Tier"),
    },
    Row {
        case: "a key beginning with the underscore the rest of it admits",
        stack: "appsync-env-key-underscore",
        variables: &[("_Tier", "gold")],
        refused: Some("_Tier"),
    },
    Row {
        case: "the inadmissible key of a map whose other keys the form admits",
        stack: "appsync-env-key-mixed",
        variables: &[("Allowed", "yes"), ("Deploy-Tier", "gold")],
        refused: Some("Deploy-Tier"),
    },
    Row {
        case: "keys of letters alone",
        stack: "appsync-env-key-letters",
        variables: &[("DeployTier", "gold")],
        refused: None,
    },
    Row {
        case: "keys carrying the digits and the underscore the form admits",
        stack: "appsync-env-key-admitted",
        variables: &[("Deploy_Tier2", "gold"), ("Ab", "c")],
        refused: None,
    },
    Row {
        case: "a declaration stating no environment variables at all",
        stack: "appsync-env-key-none",
        variables: &[],
        refused: None,
    },
];

/// The validation RESULTS `DescribeEvents` reports for `stack`: one tuple per event carrying a
/// `ValidationName`, in the order the operation's events are reported.
async fn validation_results(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<(String, String, String, String, String, String, String)> {
    let (code, body) = call(router, "DescribeEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the operation's events must be readable, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter(|event| xml_text(event, "EventType").as_deref() == Some(VALIDATION_ERROR))
        .map(|event| {
            (
                xml_text(event, "LogicalResourceId").unwrap_or_default(),
                xml_text(event, "EventType").unwrap_or_default(),
                xml_text(event, "ValidationName").unwrap_or_default(),
                xml_text(event, "ValidationStatus").unwrap_or_default(),
                xml_text(event, "ValidationFailureMode").unwrap_or_default(),
                xml_text(event, "ValidationStatusReason").unwrap_or_default(),
                xml_text(event, "ValidationPath").unwrap_or_default(),
            )
        })
        .collect()
}

/// How many events `stack` recorded about its declared API, which is how a declaration refused
/// before provisioning is told from one that was deployed: the refused operation asks nothing of
/// any owning service, so the resource reports no event at all.
async fn resource_events(router: &MultiServiceRouter, case: &str, stack: &str) -> usize {
    let (code, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the stack's events must be readable, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter(|event| xml_text(event, "LogicalResourceId").as_deref() == Some(API))
        .count()
}

/// One output's value off a settled `DescribeStacks` body, keyed by `OutputKey`.
fn output(case: &str, described: &str, key: &str) -> String {
    let outputs = xml_blocks(described, "Outputs").first().cloned().unwrap_or_default();
    xml_blocks(&outputs, "member")
        .into_iter()
        .find(|entry| xml_text(entry, "OutputKey").as_deref() == Some(key))
        .and_then(|entry| xml_text(&entry, "OutputValue"))
        .unwrap_or_else(|| panic!("case {case:?}: expected the output {key:?} in {described}"))
}

/// The environment variables AWS AppSync itself holds for the API, read back through that
/// service's own `GetGraphqlApiEnvironmentVariables`.
async fn held_variables(
    router: &MultiServiceRouter,
    case: &str,
    api_id: &str,
) -> BTreeMap<String, String> {
    let uri = format!("/v1/apis/{api_id}/environmentVariables");
    let (code, read) = appsync(router, &uri).await;
    assert_eq!(
        code, 200,
        "case {case:?}: GetGraphqlApiEnvironmentVariables({uri:?}) must answer 200, got {code} \
         {read}"
    );
    read.get("environmentVariables")
        .and_then(Value::as_object)
        .map(|variables| {
            variables
                .iter()
                .map(|(key, value)| {
                    (key.clone(), value.as_str().unwrap_or_default().to_string())
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Every row: a key the map's schema does not admit fails the stack before anything is
/// provisioned — one validation result naming the resource, the key and the map's own path, and
/// no resource event at all — while a map of admitted keys is deployed and AWS AppSync holds
/// exactly the variables it declared.
#[tokio::test]
async fn an_environment_variable_key_outside_its_admitted_form_rolls_the_stack_back() {
    for row in ROWS {
        let case = row.case;
        // A router of its own per row: what each case is about is its own declaration, not what
        // another row left behind.
        let router = router();

        let (code, created) = create_stack(
            &router,
            row.stack,
            &template(row.stack, row.variables),
            &[],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the request is valid and the stack \
             exists — got {code} {created}"
        );

        let described = settled_stack(case, &router, REGION, row.stack).await;
        let settled = xml_text(&described, "StackStatus").unwrap_or_default();
        let expected_status = match row.refused {
            Some(_) => status::ROLLBACK_COMPLETE,
            None => status::CREATE_COMPLETE,
        };
        assert_eq!(
            settled, expected_status,
            "case {case:?}: expected the stack to settle {expected_status}, got {settled:?} \
             ({described})"
        );

        let results = validation_results(&router, case, row.stack).await;
        let expected_results: Vec<(String, String, String, String, String, String, String)> = row
            .refused
            .map(|key| {
                vec![(
                    API.to_string(),
                    VALIDATION_ERROR.to_string(),
                    PROPERTY_VALIDATION.to_string(),
                    FAILED.to_string(),
                    FAIL.to_string(),
                    unsupported_property(key),
                    environment_variables_path(),
                )]
            })
            .unwrap_or_default();
        assert_eq!(
            results, expected_results,
            "case {case:?}: expected the validation results {expected_results:?}, got {results:?}"
        );

        let events = resource_events(&router, case, row.stack).await;
        match row.refused {
            Some(_) => assert_eq!(
                events, 0,
                "case {case:?}: a refusal before provisioning must record no resource event, got \
                 {events} of them"
            ),
            None => {
                assert!(
                    events > 0,
                    "case {case:?}: a deployed declaration must record resource events, got \
                     {events}"
                );
                // The variables the declaration stated are the ones AppSync was really asked
                // for, read back through that service's own read of the API's variables.
                let api_id = output(case, &described, "ApiIdOut");
                let held = held_variables(&router, case, &api_id).await;
                let expected: BTreeMap<String, String> = row
                    .variables
                    .iter()
                    .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                    .collect();
                assert_eq!(
                    held, expected,
                    "case {case:?}: expected AppSync to hold the declared variables \
                     {expected:?}, got {held:?}"
                );
            }
        }
    }
}
