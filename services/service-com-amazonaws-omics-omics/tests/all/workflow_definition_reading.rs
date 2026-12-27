// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for what READING a workflow's definition establishes about the
//! workflow and about each of its versions.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is what
//! a signed AWS SDK request observes. The HTTP harness is the one `private_workflow_runs`
//! owns.
//!
//! The rule under test: a read of a workflow, or of one of its versions, reports what reading
//! the definition the create carried established — the entry-point document as `main`, one
//! `parameterTemplate` entry per input parameter the definition declares (for a create that
//! supplied no template of its own), each with the description the definition documents and
//! whether the input may be left out, and, as `statusMessage`, the SUMMARY of the definition
//! the read went through: the entry-point document's own name on the first line, then one
//! four-space-indented `workflow <name>` line per workflow that document declares, an
//! eight-space-indented `call <name>` line for each call that workflow makes, and a
//! four-space-indented `task <name>` line per task the document declares, closed by a newline —
//! structure, never prose about what was parsed — and, for a definition declaring no input
//! parameter at all, the service's fixed sentence about that a single SPACE in front of the
//! whole outline, and after the outline one diagnostic line per container image the
//! definition's tasks ask for that the create maps nothing for (the rule
//! `workflow_unmapped_container_images` covers). Beside it, the two members every such read
//! carries whatever the create said:
//! the storage selection, which is the service's default for a create that named none, and a
//! `tags` map, EMPTY rather than absent.
//!
//! The rows differ along what the rule generalises over: how many inputs the definition
//! declares and none at all, each form that makes an input optional, whether the definition
//! documents its parameters, where the entry point sits and whether the create names it,
//! whether the definition's tasks name container images, how many calls the workflow makes and
//! whether they are aliased or stated inside a `scatter` or an `if` block, whether the archive
//! carries a second document declaring a workflow of its own, whether the document parses, and
//! whether there is any definition content to read at all.

use std::io::Write;

use serde_json::{json, Map, Value};
use service_com_amazonaws_omics_omics::state::MAX_DEFINITION_BYTES;
use smithy_server_runtime::MultiServiceRouter;

use crate::private_workflow_runs::{
    assert_absent, assert_members, call, create_workflow, created_id, emulator, error_code,
    get_workflow,
};
use crate::workflow_unmapped_container_images::unmapped_image;

/// The workflow name every definition below declares.
const WORKFLOW_NAME: &str = "reported";

/// The sentence the service answers as a workflow's `statusMessage` when the definition it
/// read declares no input parameter to build a parameter template from. Fixed text, so a read
/// of such a workflow carries it word for word.
const NO_INPUT_PARAMETERS: &str = "No input parameters found in the workflow definition. \
     Ensure your workflow definition contains valid parameter names or upload a parameters \
     template to define the workflow parameters.";

/// The definition summary a read must carry for an archive entered at `entry` whose entry-point
/// document declares the one workflow every definition below declares, making the calls named in
/// `calls`, and the tasks named in `tasks`: the document's own name, then the workflow's own
/// four-space-indented line, then one eight-space-indented line per call that workflow makes,
/// then one four-space-indented line per task the document declares, then the closing newline.
fn summary(entry: &str, calls: &[&str], tasks: &[&str]) -> String {
    let mut summary = format!("{entry}\n    workflow {WORKFLOW_NAME}\n");
    for called in calls {
        summary.push_str(&format!("        call {called}\n"));
    }
    for task in tasks {
        summary.push_str(&format!("    task {task}\n"));
    }
    summary
}

/// A WDL task declaration named `name`, with the command the language requires of one.
fn task_document(name: &str) -> String {
    format!("task {name} {{\n  command <<<\n    echo {name}\n  >>>\n}}\n")
}

/// A definition archive: each entry a path and the document it carries, built with the
/// maintained implementation of the format, entirely in memory, and base64-encoded as a JSON
/// request carries a blob member.
fn definition_zip(documents: &[(&str, String)]) -> String {
    let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options: zip::write::SimpleFileOptions = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (path, text) in documents {
        archive
            .start_file(*path, options)
            .expect("the archive takes an entry");
        archive
            .write_all(text.as_bytes())
            .expect("the entry takes the document");
    }
    let bytes = archive
        .finish()
        .expect("the archive finishes")
        .into_inner();
    aws_smithy_types::base64::encode(&bytes)
}

/// A WDL document whose workflow carries `items` — its sections, written as the language
/// states them.
fn workflow_document(items: &str) -> String {
    format!("version 1.1\n\nworkflow {WORKFLOW_NAME} {{\n{items}\n}}\n")
}

/// `POST /workflow/{id}/version` — `CreateWorkflowVersion`.
async fn create_version(
    router: &MultiServiceRouter,
    workflow_id: &str,
    body: &Value,
) -> (u16, Value) {
    call(
        router,
        "POST",
        &format!("/workflow/{workflow_id}/version"),
        Some(body),
    )
    .await
}

/// `GET /workflow/{id}/version/{versionName}` — `GetWorkflowVersion`.
async fn get_version(
    router: &MultiServiceRouter,
    workflow_id: &str,
    version_name: &str,
) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("/workflow/{workflow_id}/version/{version_name}"),
        None,
    )
    .await
}

/// One row: a definition to create a workflow (and a version) from, and what reading it must
/// establish.
struct Case {
    /// How the row is reported in a failure, and the version name it is created under.
    case: &'static str,
    /// The documents the archive carries, or none for a create that carries no archive.
    documents: Vec<(&'static str, String)>,
    /// The `main` the create names, or none to leave the entry point to the archive.
    main: Option<&'static str>,
    /// The `parameterTemplate` the create supplies, which overrides what the definition
    /// declares.
    supplied_template: Option<Value>,
    /// Every member the read-back must carry, exactly.
    expected: Value,
    /// Members the read-back must NOT carry, because nothing established them.
    absent: Vec<&'static str>,
    /// The whole `statusMessage` the read must carry, for a row that pins it.
    exact_message: Option<String>,
    /// Text the `statusMessage` must contain, for a row that pins only part of it.
    message_holds: Vec<&'static str>,
}

fn cases() -> Vec<Case> {
    vec![
        // A definition declaring no input: no template can be derived from it, so the read
        // carries the service's own sentence for that and no `parameterTemplate` at all.
        Case {
            case: "no-inputs",
            documents: vec![(
                "main.wdl",
                workflow_document("  output {\n    String greeting = \"hello\"\n  }"),
            )],
            main: None,
            supplied_template: None,
            expected: json!({ "main": "main.wdl", "storageType": "DYNAMIC", "tags": {} }),
            absent: vec!["parameterTemplate"],
            // The fixed sentence opens the report, a single space in front of the summary of
            // what the read went through.
            exact_message: Some(format!(
                "{NO_INPUT_PARAMETERS} {}",
                summary("main.wdl", &[], &[])
            )),
            message_holds: vec![],
        },
        // A definition declaring no input whose workflow is entered through a call: the
        // sentence, a single space, and then the outline of what the read went through — the
        // workflow, the call it makes one level deeper, and the task the document declares.
        Case {
            case: "no-inputs-with-a-call",
            documents: vec![(
                "main.wdl",
                format!(
                    "version 1.1\n\n\
                     workflow {WORKFLOW_NAME} {{\n  call counted\n}}\n\n{}",
                    task_document("counted"),
                ),
            )],
            main: None,
            supplied_template: None,
            expected: json!({ "main": "main.wdl", "storageType": "DYNAMIC", "tags": {} }),
            absent: vec!["parameterTemplate"],
            exact_message: Some(format!(
                "{NO_INPUT_PARAMETERS} {}",
                summary("main.wdl", &["counted"], &["counted"])
            )),
            message_holds: vec![],
        },
        // Calls stated every way the language states one: on its own, under an alias, and
        // inside a `scatter` and an `if` block. Each is a call the workflow makes, so each is
        // one line of the outline, naming the task it calls — the alias is the workflow's own
        // name for the call's outputs, not part of the outline — in the order the document
        // states them.
        Case {
            case: "aliased-and-nested-calls",
            documents: vec![(
                "main.wdl",
                format!(
                    "version 1.1\n\n\
                     workflow {WORKFLOW_NAME} {{\n  \
                       input {{\n    Boolean flag = true\n  }}\n  \
                       call alpha\n  \
                       call beta as renamed\n  \
                       scatter (each in [1, 2]) {{\n    call gamma\n  }}\n  \
                       if (flag) {{\n    call delta\n  }}\n\
                     }}\n\n{}{}{}{}",
                    task_document("alpha"),
                    task_document("beta"),
                    task_document("gamma"),
                    task_document("delta"),
                ),
            )],
            main: None,
            supplied_template: None,
            expected: json!({
                "main": "main.wdl",
                "parameterTemplate": { "flag": { "description": "", "optional": true } },
                "storageType": "DYNAMIC",
                "tags": {},
            }),
            absent: vec![],
            exact_message: Some(summary(
                "main.wdl",
                &["alpha", "beta", "gamma", "delta"],
                &["alpha", "beta", "gamma", "delta"],
            )),
            message_holds: vec![],
        },
        // One input with no default and a non-optional type: a run must supply it.
        Case {
            case: "one-required-input",
            documents: vec![(
                "main.wdl",
                workflow_document("  input {\n    String label\n  }"),
            )],
            main: None,
            supplied_template: None,
            expected: json!({
                "main": "main.wdl",
                "parameterTemplate": { "label": { "description": "", "optional": false } },
                "storageType": "DYNAMIC",
                "tags": {},
            }),
            absent: vec![],
            exact_message: Some(summary("main.wdl", &[], &[])),
            message_holds: vec![],
        },
        // The two forms that make an input optional — a default value, and an optional type —
        // beside a required one, and one described by the definition's own parameter
        // metadata.
        Case {
            case: "optional-forms-and-descriptions",
            documents: vec![(
                "main.wdl",
                workflow_document(
                    "  input {\n    String label\n    Int threads = 4\n    File? reference\n  }\n  \
                     parameter_meta {\n    label: \"the sample label\"\n    \
                     reference: { description: \"the reference genome\", category: \"advanced\" }\n  }",
                ),
            )],
            main: None,
            supplied_template: None,
            expected: json!({
                "main": "main.wdl",
                "parameterTemplate": {
                    "label": { "description": "the sample label", "optional": false },
                    "threads": { "description": "", "optional": true },
                    "reference": { "description": "the reference genome", "optional": true },
                },
                "storageType": "DYNAMIC",
                "tags": {},
            }),
            absent: vec![],
            exact_message: Some(summary("main.wdl", &[], &[])),
            message_holds: vec![],
        },
        // An entry point the create names, sitting under a directory beside another document:
        // the read reports the document the create entered the archive at.
        Case {
            case: "named-entry-point",
            documents: vec![
                (
                    "workflow/entry.wdl",
                    workflow_document("  input {\n    String sample\n  }"),
                ),
                ("docs/notes.txt", "not a workflow document\n".to_string()),
            ],
            main: Some("workflow/entry.wdl"),
            supplied_template: None,
            expected: json!({
                "main": "workflow/entry.wdl",
                "parameterTemplate": { "sample": { "description": "", "optional": false } },
                "storageType": "DYNAMIC",
                "tags": {},
            }),
            absent: vec![],
            exact_message: Some(summary("workflow/entry.wdl", &[], &[])),
            message_holds: vec![],
        },
        // A definition whose tasks name container images: each task the document declares is one
        // of the summary's lines, in the order the document declares them, and — since this
        // create maps none of the images those tasks ask for — the outline is followed by one
        // diagnostic line per unmapped image, which is the rule
        // `workflow_unmapped_container_images` covers over the whole class.
        Case {
            case: "tasks-with-container-images",
            documents: vec![(
                "main.wdl",
                format!(
                    "version 1.1\n\n\
                     task speak {{\n  \
                       command <<<\n    echo spoken\n  >>>\n  \
                       runtime {{\n    container: \"public.ecr.aws/emulated/wdl:1\"\n  }}\n\
                     }}\n\n\
                     task repeat {{\n  \
                       command <<<\n    echo again\n  >>>\n  \
                       runtime {{\n    docker: \"public.ecr.aws/emulated/wdl:2\"\n  }}\n\
                     }}\n\n\
                     workflow {WORKFLOW_NAME} {{\n  \
                       input {{\n    String label\n  }}\n  \
                       call speak\n  \
                       call repeat\n\
                     }}\n"
                ),
            )],
            main: None,
            supplied_template: None,
            expected: json!({
                "main": "main.wdl",
                "parameterTemplate": { "label": { "description": "", "optional": false } },
                "storageType": "DYNAMIC",
                "tags": {},
            }),
            absent: vec![],
            exact_message: Some(format!(
                "{}\n{}\n{}",
                summary("main.wdl", &["speak", "repeat"], &["speak", "repeat"]),
                unmapped_image("public.ecr.aws/emulated/wdl:1", "speak"),
                unmapped_image("public.ecr.aws/emulated/wdl:2", "repeat"),
            )),
            message_holds: vec![],
        },
        // A second document in the archive declaring a workflow of its own: the summary lists
        // the declarations of the ENTRY-POINT document, so the other document's workflow is
        // not one of its lines.
        Case {
            case: "a-second-document-declaring-its-own-workflow",
            documents: vec![
                (
                    "main.wdl",
                    workflow_document("  input {\n    String label\n  }"),
                ),
                (
                    "library.wdl",
                    "version 1.1\n\nworkflow aside {\n  input {\n    String other\n  }\n}\n"
                        .to_string(),
                ),
            ],
            main: Some("main.wdl"),
            supplied_template: None,
            expected: json!({
                "main": "main.wdl",
                "parameterTemplate": { "label": { "description": "", "optional": false } },
                "storageType": "DYNAMIC",
                "tags": {},
            }),
            absent: vec![],
            exact_message: Some(summary("main.wdl", &[], &[])),
            message_holds: vec![],
        },
        // A template the create supplied: "To override these service generated default
        // values, provide a parameter template." — so the request's is what is reported, and
        // the definition's inputs are not folded into it.
        Case {
            case: "a-supplied-template-overrides-the-definition",
            documents: vec![(
                "main.wdl",
                workflow_document("  input {\n    String label\n  }"),
            )],
            main: None,
            supplied_template: Some(json!({
                "chosen": { "description": "the caller's own parameter", "optional": true },
            })),
            expected: json!({
                "main": "main.wdl",
                "parameterTemplate": {
                    "chosen": { "description": "the caller's own parameter", "optional": true },
                },
                "storageType": "DYNAMIC",
                "tags": {},
            }),
            absent: vec![],
            exact_message: Some(summary("main.wdl", &[], &[])),
            message_holds: vec![],
        },
        // A document of no language: nothing is derived from it, and the read says the
        // definition could not be read rather than reporting parameters it never found.
        Case {
            case: "an-unreadable-document",
            documents: vec![("main.wdl", "this is not a workflow\n".to_string())],
            main: None,
            supplied_template: None,
            expected: json!({ "main": "main.wdl", "storageType": "DYNAMIC", "tags": {} }),
            absent: vec!["parameterTemplate"],
            exact_message: None,
            message_holds: vec!["main.wdl"],
        },
        // No definition content at all: this emulator read nothing, so it establishes
        // nothing — exactly as it reports no content `digest` for such a workflow.
        Case {
            case: "no-definition-content",
            documents: vec![],
            main: None,
            supplied_template: None,
            expected: json!({ "storageType": "DYNAMIC", "tags": {} }),
            absent: vec!["main", "parameterTemplate", "statusMessage", "digest"],
            exact_message: None,
            message_holds: vec![],
        },
    ]
}

/// The create body a row asks for, shared by the workflow and the version it is read back
/// through.
fn request_for(case: &Case) -> Map<String, Value> {
    let mut body = Map::new();
    body.insert("engine".to_string(), json!("WDL"));
    if case.documents.is_empty() {
        body.insert(
            "definitionUri".to_string(),
            json!("s3://omics-emulator-bucket/absent.zip"),
        );
    } else {
        body.insert(
            "definitionZip".to_string(),
            json!(definition_zip(&case.documents)),
        );
    }
    if let Some(main) = case.main {
        body.insert("main".to_string(), json!(main));
    }
    if let Some(template) = &case.supplied_template {
        body.insert("parameterTemplate".to_string(), template.clone());
    }
    body
}

/// Assert the `statusMessage` a row pins: the whole value where the row states it, and the
/// text the value must carry where it states only that.
fn assert_status_message(case: &Case, via: &str, body: &Value) {
    if case.exact_message.is_none() && case.message_holds.is_empty() {
        return;
    }
    let message = body
        .get("statusMessage")
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!(
                "case {:?} read via {via}: expected a statusMessage, got {body:?}",
                case.case
            )
        });
    if let Some(expected) = &case.exact_message {
        assert_eq!(
            message, expected,
            "case {:?} read via {via}: expected statusMessage {expected:?}, got {message:?}",
            case.case
        );
    }
    for held in &case.message_holds {
        assert!(
            message.contains(held),
            "case {:?} read via {via}: expected the statusMessage to report {held:?}, \
             got {message:?}",
            case.case
        );
    }
}

#[tokio::test]
async fn a_workflow_read_reports_what_reading_its_definition_established() {
    let router = emulator();
    let cases = cases();

    // Create them all first, so each read-back also proves the store keeps the rows apart
    // rather than answering with the most recent one.
    let mut ids = Vec::with_capacity(cases.len());
    for case in &cases {
        let mut body = request_for(case);
        body.insert("requestId".to_string(), json!(format!("wf-{}", case.case)));
        body.insert("name".to_string(), json!(format!("wf-{}", case.case)));
        let (status, created) = create_workflow(&router, &Value::Object(body)).await;
        ids.push(created_id(case.case, status, &created));
    }

    for (case, id) in cases.iter().zip(&ids) {
        let (status, body) = get_workflow(&router, id).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200 from GetWorkflow, got {body:?}",
            case.case
        );
        assert_members(case.case, "GetWorkflow", &case.expected, &body);
        assert_absent(case.case, &case.absent, &body);
        assert_status_message(case, "GetWorkflow", &body);
    }
}

#[tokio::test]
async fn a_version_read_reports_what_reading_its_own_definition_established() {
    let router = emulator();
    let cases = cases();
    // One workflow carrying no definition of its own, so nothing a version reports can have
    // come from it.
    let (status, created) = create_workflow(
        &router,
        &json!({ "requestId": "versions", "name": "versions", "engine": "WDL" }),
    )
    .await;
    let workflow_id = created_id("the versions' workflow", status, &created);

    for case in &cases {
        let mut body = request_for(case);
        body.insert("requestId".to_string(), json!(format!("v-{}", case.case)));
        body.insert("versionName".to_string(), json!(case.case));
        let (status, answered) = create_version(&router, &workflow_id, &Value::Object(body)).await;
        assert_eq!(
            status, 201,
            "case {:?}: expected 201 from CreateWorkflowVersion, got {answered:?}",
            case.case
        );
        // A version's tags are on the wire from the moment it is created, empty included.
        assert_members(
            case.case,
            "CreateWorkflowVersion",
            &json!({ "tags": {} }),
            &answered,
        );
    }

    for case in &cases {
        let (status, body) = get_version(&router, &workflow_id, case.case).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200 from GetWorkflowVersion, got {body:?}",
            case.case
        );
        assert_members(case.case, "GetWorkflowVersion", &case.expected, &body);
        assert_absent(case.case, &case.absent, &body);
        assert_status_message(case, "GetWorkflowVersion", &body);
    }

    // The workflow these versions hang off carries no definition, so reading one established
    // nothing about IT: the members a version derived are the version's own.
    let (status, workflow) = get_workflow(&router, &workflow_id).await;
    assert_eq!(status, 200, "the workflow must read, got {workflow:?}");
    assert_absent(
        "the versions' workflow",
        &["main", "parameterTemplate", "statusMessage", "digest"],
        &workflow,
    );
}

#[tokio::test]
async fn a_definition_archive_past_the_services_bound_is_refused() {
    let router = emulator();
    // The archive's content is held for the life of the record, so an archive past the bound
    // this service states for one is refused rather than accepted and silently kept nothing
    // of. The rows are the bound itself: an archive at it is accepted, one byte past it is
    // the modelled `ValidationException`.
    let rows: Vec<(&str, usize, u16)> = vec![
        ("at the bound", MAX_DEFINITION_BYTES, 201),
        ("one byte past the bound", MAX_DEFINITION_BYTES + 1, 400),
    ];
    for (case, bytes, expected) in &rows {
        let (status, response) = create_workflow(
            &router,
            &json!({
                "requestId": format!("sized-{case}"),
                "name": format!("sized-{case}"),
                "engine": "WDL",
                // Not a readable archive at either size: the bound is on the bytes the
                // request carried, checked before anything is read out of them.
                "definitionZip": aws_smithy_types::base64::encode(vec![b'z'; *bytes]),
            }),
        )
        .await;
        assert_eq!(
            status, *expected,
            "case {case:?}: expected {expected}, got {response:?}"
        );
        if *expected == 400 {
            assert_eq!(
                error_code(&response),
                "ValidationException",
                "case {case:?}: expected ValidationException, got {response:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_definition_for_an_engine_this_emulator_does_not_read_derives_nothing() {
    let router = emulator();
    // The language this emulator reads is WDL. A definition written for another engine is
    // reported as one it does not read — never blamed for not being a WDL document — and
    // nothing is derived from it, though the entry point the create named is still reported.
    // Source: `smithy_query(query="shape",shape="WorkflowEngine")` -> CWL | NEXTFLOW | WDL |
    // WDL_LENIENT.
    let rows: Vec<(&str, &str, &str)> = vec![
        ("NEXTFLOW", "main.nf", "workflow { println 'hello' }\n"),
        ("CWL", "main.cwl", "cwlVersion: v1.2\nclass: Workflow\n"),
    ];
    for (engine, entry, document) in &rows {
        let (status, created) = create_workflow(
            &router,
            &json!({
                "requestId": format!("engine-{engine}"),
                "name": format!("engine-{engine}"),
                "engine": engine,
                "main": entry,
                "definitionZip": definition_zip(&[(entry, (*document).to_string())]),
            }),
        )
        .await;
        let id = created_id(engine, status, &created);
        let (status, body) = get_workflow(&router, &id).await;
        assert_eq!(
            status, 200,
            "case {engine:?}: expected 200 from GetWorkflow, got {body:?}"
        );
        assert_members(engine, "GetWorkflow", &json!({ "main": entry }), &body);
        assert_absent(engine, &["parameterTemplate"], &body);
        let message = body
            .get("statusMessage")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {engine:?}: expected a statusMessage, got {body:?}"));
        assert!(
            message.contains(entry) && message.contains("does not read"),
            "case {engine:?}: expected a statusMessage naming {entry:?} as a document this \
             emulator does not read, got {message:?}"
        );
    }
}

#[tokio::test]
async fn a_run_may_name_a_derived_parameter_in_either_spelling() {
    let router = emulator();
    // The definition declares one input, so the derived template is the workflow's input
    // surface: a run naming that parameter is accepted whether it spells it on its own or
    // qualified by the workflow it belongs to, and one naming anything else is refused.
    let mut body = request_for(&Case {
        case: "runnable",
        documents: vec![(
            "main.wdl",
            workflow_document(
                "  input {\n    String label\n  }\n  output {\n    String echoed = label\n  }",
            ),
        )],
        main: None,
        supplied_template: None,
        expected: Value::Null,
        absent: vec![],
        exact_message: None,
        message_holds: vec![],
    });
    body.insert("requestId".to_string(), json!("runnable"));
    body.insert("name".to_string(), json!(WORKFLOW_NAME));
    let (status, created) = create_workflow(&router, &Value::Object(body)).await;
    let workflow_id = created_id("runnable", status, &created);

    let rows: Vec<(&str, Value, u16)> = vec![
        ("the parameter's own name", json!({ "label": "NA12878" }), 201),
        (
            "the name qualified by the workflow",
            json!({ format!("{WORKFLOW_NAME}.label"): "NA12878" }),
            201,
        ),
        (
            "a parameter the definition does not declare",
            json!({ "sample": "NA12878" }),
            400,
        ),
    ];
    for (case, parameters, expected) in &rows {
        let (status, response) = call(
            &router,
            "POST",
            "/run",
            Some(&json!({
                "workflowId": workflow_id,
                "roleArn": format!("arn:aws:iam::000000000000:role/omics-{case}"),
                "outputUri": "s3://omics-emulator-bucket/output",
                "requestId": format!("run-{case}"),
                "parameters": parameters,
            })),
        )
        .await;
        assert_eq!(
            status, *expected,
            "case {case:?}: expected {expected}, got {response:?}"
        );
    }
}
