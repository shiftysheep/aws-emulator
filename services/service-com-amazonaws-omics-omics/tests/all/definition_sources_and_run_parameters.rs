// SPDX-License-Identifier: CC0-1.0

//! How a workflow's DEFINITION SOURCE and a run's PARAMETERS are validated before anything is
//! written.
//!
//! Two rules, each driven over the real wire path (the production `MultiServiceRouter`,
//! restJson1 serialization, the modelled-constraint walk and the handlers):
//!
//! * **a workflow, and a version of one, is built from ONE definition source**: `definitionZip`,
//!   `definitionUri` and `definitionRepository` are the mutually exclusive ways of naming it, so
//!   a request carrying more than one of them settles no definition and is refused with
//!   `ValidationException` and the sentence this service words that class in
//!   ([`DEFINITION_SOURCE_REQUIRED`]), leaving no workflow and no version behind;
//! * **a run's `parameters` are exactly the workflow's declared input surface**: a name the
//!   `parameterTemplate` does not define is refused as an unexpected parameter, and a template
//!   entry the workflow did not declare optional that the run leaves out is refused as a missing
//!   one — each in the sentence AWS words that class in, with the names it names.
//!
//! The rows differ along what each rule generalises over: which sources a request names and how
//! many, and which parameters a run supplies (none at all, the optional ones alone, an
//! undefined one, a qualified spelling, several missing at once) against templates declaring
//! one and two required parameters.

use serde_json::{json, Map, Value};
use service_com_amazonaws_omics_omics::state::{
    missing_parameters_message, unexpected_parameters_message,
    get_workflow_version_not_found_message, DEFINITION_SOURCE_REQUIRED,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::private_workflow_runs::{
    call, create_workflow, emulator, error_code, items, list_runs, list_workflows, page_of,
    start_run, start_run_body, ACCOUNT,
};

/// A definition archive's base64, as a create carries it — the one this crate's suites build
/// (`run_output_objects::definition_zip`). The content itself is immaterial to these rules:
/// what is under test is how MANY sources a request names.
fn definition_zip() -> String {
    crate::run_output_objects::definition_zip("version 1.1\n\nworkflow main {\n}\n")
}

/// A `definitionRepository` as the model shapes it.
fn definition_repository() -> Value {
    json!({
        "connectionArn": format!(
            "arn:aws:codeconnections:us-west-2:{ACCOUNT}:connection/omics-emulator"
        ),
        "fullRepositoryId": "genomics-org/pipelines",
        // Source: `smithy_query(query="shape",shape="SourceReferenceType")` -> BRANCH | TAG |
        // COMMIT.
        "sourceReference": { "type": "BRANCH", "value": "main" },
    })
}

/// The `message` a modelled error carried.
fn error_message(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string()
}

/// One row of the definition-source table: the sources a request names, and whether the request
/// settles on exactly one of them.
struct SourceCase {
    case: &'static str,
    /// The definition members the request carries.
    sources: Value,
    /// Whether the request is accepted.
    accepted: bool,
}

fn source_cases() -> Vec<SourceCase> {
    let zip = definition_zip();
    vec![
        SourceCase {
            case: "an archive alone",
            sources: json!({ "definitionZip": zip }),
            accepted: true,
        },
        SourceCase {
            case: "a URI alone",
            sources: json!({ "definitionUri": "s3://omics-emulator-bucket/one.zip" }),
            accepted: true,
        },
        SourceCase {
            case: "a repository alone",
            sources: json!({ "definitionRepository": definition_repository() }),
            accepted: true,
        },
        SourceCase {
            case: "an archive and a URI",
            sources: json!({
                "definitionZip": zip,
                "definitionUri": "s3://omics-emulator-bucket/both.zip",
            }),
            accepted: false,
        },
        SourceCase {
            case: "an archive and a repository",
            sources: json!({
                "definitionZip": zip,
                "definitionRepository": definition_repository(),
            }),
            accepted: false,
        },
        SourceCase {
            case: "a URI and a repository",
            sources: json!({
                "definitionUri": "s3://omics-emulator-bucket/both.zip",
                "definitionRepository": definition_repository(),
            }),
            accepted: false,
        },
        SourceCase {
            case: "all three at once",
            sources: json!({
                "definitionZip": zip,
                "definitionUri": "s3://omics-emulator-bucket/all.zip",
                "definitionRepository": definition_repository(),
            }),
            accepted: false,
        },
    ]
}

/// A create body: the members every row needs, plus the row's own sources.
fn with_sources(members: &Value, sources: &Value) -> Value {
    let mut body: Map<String, Value> = members
        .as_object()
        .expect("a create body is an object")
        .clone();
    for (member, value) in sources.as_object().expect("the sources are an object") {
        body.insert(member.clone(), value.clone());
    }
    Value::Object(body)
}

#[tokio::test]
async fn a_workflow_create_settles_on_one_definition_source_or_is_refused() {
    let router = emulator();
    for (index, row) in source_cases().iter().enumerate() {
        let case = row.case;
        let name = format!("sources-{index}");
        let body = with_sources(
            &json!({ "requestId": format!("req-{index}"), "name": name, "engine": "WDL" }),
            &row.sources,
        );
        let (status, response) = create_workflow(&router, &body).await;

        if row.accepted {
            assert_eq!(
                status, 201,
                "case {case:?}: expected 201 from CreateWorkflow, got {response:?}"
            );
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400 from CreateWorkflow, got {response:?}"
            );
            assert_eq!(
                error_code(&response),
                "ValidationException",
                "case {case:?}: expected ValidationException, got {response:?}"
            );
            assert_eq!(
                error_message(&response),
                DEFINITION_SOURCE_REQUIRED,
                "case {case:?}: expected the service's own sentence, got {response:?}"
            );
        }

        // Whatever the answer was, the store agrees with it: a refused create left no workflow
        // of that name, and an accepted one left exactly one.
        let (status, page) = list_workflows(&router, &format!("?name={name}&type=PRIVATE")).await;
        let listed = items(case, status, &page).len();
        assert_eq!(
            listed,
            usize::from(row.accepted),
            "case {case:?}: expected {} workflow(s) named {name}, got {page:?}",
            usize::from(row.accepted)
        );
    }
}

#[tokio::test]
async fn a_workflow_version_create_settles_on_one_definition_source_or_is_refused() {
    let router = emulator();
    let (status, created) = create_workflow(
        &router,
        &json!({
            "requestId": "version-parent",
            "name": "version-parent",
            "engine": "WDL",
            "definitionUri": "s3://omics-emulator-bucket/parent.zip",
        }),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: the parent workflow must be created, got {created:?}"
    );
    let workflow_id = created
        .get("id")
        .and_then(Value::as_str)
        .expect("the create reported an id")
        .to_string();

    // The rows of the shared table, plus the one a version is additionally refused for: a
    // version IS the performance of a definition, so a request naming NONE of the three names
    // nothing that could ever run.
    let mut rows = source_cases();
    rows.push(SourceCase {
        case: "no definition source at all",
        sources: json!({}),
        accepted: false,
    });

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let version_name = format!("v{index}");
        let body = with_sources(
            &json!({
                "requestId": format!("version-req-{index}"),
                "versionName": version_name,
                "engine": "WDL",
            }),
            &row.sources,
        );
        let (status, response) = call(
            &router,
            "POST",
            &format!("/workflow/{workflow_id}/version"),
            Some(&body),
        )
        .await;

        if row.accepted {
            assert_eq!(
                status, 201,
                "case {case:?}: expected 201 from CreateWorkflowVersion, got {response:?}"
            );
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400 from CreateWorkflowVersion, got {response:?}"
            );
            assert_eq!(
                error_code(&response),
                "ValidationException",
                "case {case:?}: expected ValidationException, got {response:?}"
            );
            assert_eq!(
                error_message(&response),
                DEFINITION_SOURCE_REQUIRED,
                "case {case:?}: expected the service's own sentence, got {response:?}"
            );
            // A refused create added no version: the read of that pair answers the service's
            // own "not found", and the listing does not carry it either.
            let (status, read) = call(
                &router,
                "GET",
                &format!("/workflow/{workflow_id}/version/{version_name}"),
                None,
            )
            .await;
            assert_eq!(
                status, 404,
                "case {case:?}: expected 404 from GetWorkflowVersion, got {read:?}"
            );
            assert_eq!(
                error_code(&read),
                "ResourceNotFoundException",
                "case {case:?}: expected ResourceNotFoundException, got {read:?}"
            );
            assert_eq!(
                error_message(&read),
                get_workflow_version_not_found_message(&workflow_id, &version_name),
                "case {case:?}: expected the service's own sentence, got {read:?}"
            );
        }

        let (status, page) = call(
            &router,
            "GET",
            &format!("/workflow/{workflow_id}/version"),
            None,
        )
        .await;
        let listed: Vec<String> = page_of(case, "items", &page)
            .iter()
            .filter_map(|item| item.get("versionName").and_then(Value::as_str))
            .map(str::to_string)
            .collect();
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from ListWorkflowVersions, got {page:?}"
        );
        assert_eq!(
            listed.contains(&version_name),
            row.accepted,
            "case {case:?}: expected listed {} for {version_name}, got {listed:?}",
            row.accepted
        );
    }
}

/// The parameter the workflows below declare as REQUIRED, which the template does not mark
/// optional.
const REQUIRED_PARAMETER: &str = "sample_id";

/// The parameter they declare as optional, which a run may leave out.
const OPTIONAL_PARAMETER: &str = "read_group";

/// A name no template below defines, which a run may not name at all.
const UNDEFINED_PARAMETER: &str = "lane_id";

/// Create a workflow whose `parameterTemplate` is `template`, and answer its id.
async fn workflow_with_template(
    router: &MultiServiceRouter,
    request_id: &str,
    template: Value,
) -> String {
    let (status, body) = create_workflow(
        router,
        &json!({
            "requestId": request_id,
            "name": request_id,
            "engine": "WDL",
            "definitionUri": format!("s3://omics-emulator-bucket/{request_id}.zip"),
            "parameterTemplate": template,
        }),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: the workflow {request_id:?} must be created, got {body:?}"
    );
    body.get("id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("setup: {request_id:?} reported no id, got {body:?}"))
        .to_string()
}

/// One row of the run-parameter table: the `parameters` a run supplies, and the refusal it must
/// be answered with — `None` for a run that must be started.
struct ParameterCase {
    case: &'static str,
    /// The `parameters` document, or `None` for a request that carries no `parameters` member.
    parameters: Option<Value>,
    /// The exact message the refusal must carry.
    refusal: Option<String>,
}

#[tokio::test]
async fn a_run_is_refused_unless_its_parameters_are_the_workflows_declared_surface() {
    let router = emulator();
    // One required parameter and one optional one — the shape a definition's inputs take when
    // one declares a default and the other does not.
    let workflow_id = workflow_with_template(
        &router,
        "one-required",
        json!({
            REQUIRED_PARAMETER: { "description": "the sample", "optional": false },
            OPTIONAL_PARAMETER: { "description": "the read group", "optional": true },
        }),
    )
    .await;

    let rows = [
        ParameterCase {
            case: "no parameters member at all",
            parameters: None,
            refusal: Some(missing_parameters_message(REQUIRED_PARAMETER)),
        },
        ParameterCase {
            case: "an empty parameters document",
            parameters: Some(json!({})),
            refusal: Some(missing_parameters_message(REQUIRED_PARAMETER)),
        },
        ParameterCase {
            case: "the optional parameter alone",
            parameters: Some(json!({ OPTIONAL_PARAMETER: "rg7" })),
            refusal: Some(missing_parameters_message(REQUIRED_PARAMETER)),
        },
        ParameterCase {
            case: "a parameter the template does not define",
            parameters: Some(json!({ UNDEFINED_PARAMETER: "L001" })),
            refusal: Some(unexpected_parameters_message(UNDEFINED_PARAMETER)),
        },
        ParameterCase {
            case: "the required parameter beside an undefined one",
            parameters: Some(json!({ REQUIRED_PARAMETER: "S9", UNDEFINED_PARAMETER: "L001" })),
            refusal: Some(unexpected_parameters_message(UNDEFINED_PARAMETER)),
        },
        ParameterCase {
            case: "the required parameter alone",
            parameters: Some(json!({ REQUIRED_PARAMETER: "S9" })),
            refusal: None,
        },
        ParameterCase {
            case: "both declared parameters",
            parameters: Some(json!({ REQUIRED_PARAMETER: "S9", OPTIONAL_PARAMETER: "rg7" })),
            refusal: None,
        },
        ParameterCase {
            case: "the required parameter qualified by its workflow",
            parameters: Some(Value::Object(Map::from_iter([(
                format!("main.{REQUIRED_PARAMETER}"),
                json!("S9"),
            )]))),
            refusal: None,
        },
    ];

    let mut started = 0;
    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let mut extra = Map::new();
        if let Some(parameters) = &row.parameters {
            extra.insert("parameters".to_string(), parameters.clone());
        }
        let body = start_run_body(&workflow_id, &format!("run-{index}"), &Value::Object(extra));
        let (status, response) = start_run(&router, &body).await;

        match &row.refusal {
            Some(expected) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected 400 from StartRun, got {response:?}"
                );
                assert_eq!(
                    error_code(&response),
                    "ValidationException",
                    "case {case:?}: expected ValidationException, got {response:?}"
                );
                assert_eq!(
                    error_message(&response),
                    *expected,
                    "case {case:?}: expected {expected:?}, got {response:?}"
                );
            }
            None => {
                assert_eq!(
                    status, 201,
                    "case {case:?}: expected 201 from StartRun, got {response:?}"
                );
                started += 1;
            }
        }
        // Every refused run started nothing: the store holds exactly the runs the accepted
        // rows started.
        let (status, page) = list_runs(&router, "").await;
        assert_eq!(
            items(case, status, &page).len(),
            started,
            "case {case:?}: expected {started} run(s) in the store, got {page:?}"
        );
    }
}

#[tokio::test]
async fn every_required_parameter_a_run_leaves_out_is_named_in_the_refusal() {
    let router = emulator();
    // Two required parameters and one optional one, so the refusal has several names to carry:
    // they are reported comma-separated, in the template's own order.
    let workflow_id = workflow_with_template(
        &router,
        "two-required",
        json!({
            "alpha_id": { "description": "the first", "optional": false },
            "beta_id": { "description": "the second", "optional": false },
            OPTIONAL_PARAMETER: { "description": "the read group", "optional": true },
        }),
    )
    .await;

    // (case, the parameters supplied, the names the refusal must carry)
    let rows: Vec<(&str, Value, &str)> = vec![
        ("neither required parameter", json!({}), "alpha_id, beta_id"),
        (
            "the first required parameter alone",
            json!({ "alpha_id": "A" }),
            "beta_id",
        ),
        (
            "the second required parameter alone",
            json!({ "beta_id": "B" }),
            "alpha_id",
        ),
        (
            "the optional parameter alone",
            json!({ OPTIONAL_PARAMETER: "rg7" }),
            "alpha_id, beta_id",
        ),
    ];

    for (index, (case, parameters, names)) in rows.iter().enumerate() {
        let body = start_run_body(
            &workflow_id,
            &format!("missing-{index}"),
            &json!({ "parameters": parameters }),
        );
        let (status, response) = start_run(&router, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 from StartRun, got {response:?}"
        );
        assert_eq!(
            error_message(&response),
            missing_parameters_message(names),
            "case {case:?}: expected the names {names:?}, got {response:?}"
        );
    }

    // Supplying both required parameters is accepted, which is what shows the refusals above
    // are about the parameters and not about the workflow.
    let body = start_run_body(
        &workflow_id,
        "missing-none",
        &json!({ "parameters": { "alpha_id": "A", "beta_id": "B" } }),
    );
    let (status, response) = start_run(&router, &body).await;
    assert_eq!(
        status, 201,
        "case \"both required parameters\": expected 201 from StartRun, got {response:?}"
    );
}
