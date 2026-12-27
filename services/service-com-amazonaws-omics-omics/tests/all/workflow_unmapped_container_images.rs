// SPDX-License-Identifier: CC0-1.0

//! What a workflow, and each of its versions, reports about the container images its definition
//! asks its tasks to be run in.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is what a
//! signed AWS SDK request observes. The HTTP harness is the one `private_workflow_runs` owns.
//!
//! The rule under test: reading a workflow definition reports, after the outline of what it
//! went through, one diagnostic line per container image the definition's tasks ask for that
//! the create's container registry map does not map — naming that image as the definition
//! writes it and the task that asks for it — and reports none for an image that map maps, by
//! the image itself or by the upstream registry it is written on, nor for one already in the
//! account's own private registry.
//!
//! The rows differ along what the rule generalises over: which section and key the task names
//! its image in, whether it names one reference or a list of alternatives, the registry the
//! reference is written on and whether it names one at all, which way the map maps it (by
//! image, by registry, by registry narrowed to a repository prefix) and whether that mapping
//! reaches the image, how many tasks ask for how many images, and whether the create carries a
//! map at all.

use std::io::Write;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::private_workflow_runs::{
    call, create_workflow, created_id, emulator, get_workflow, ACCOUNT, REGION,
};

/// The workflow name every definition below declares.
const WORKFLOW_NAME: &str = "charted";

/// What a workflow reports about one image its definition asks for that nothing maps.
///
/// Fixed text, so a read of such a workflow carries it word for word; the image reference and
/// the task's name are the only parts that come from the definition. Shared with
/// `workflow_definition_reading`, whose own container-image row carries the same lines.
pub(crate) fn unmapped_image(image: &str, task: &str) -> String {
    format!(
        "The image '{image}' used in task '{task}' does not have a pull-through cache mapping \
         provided in container-registry-map"
    )
}

/// A private-registry image URI of this account, as Amazon ECR publishes one
/// (`<account-id>.dkr.ecr.<region>.amazonaws.com/<repository>[:<tag>]`).
fn private_image(path: &str) -> String {
    format!("{ACCOUNT}.dkr.ecr.{REGION}.amazonaws.com/{path}")
}

/// A `runtime` section naming the image the task runs in under the `version 1.0`/`1.1` key.
fn runtime_docker(image: &str) -> String {
    format!("  runtime {{\n    docker: \"{image}\"\n  }}\n")
}

/// A `requirements` section naming it under the `1.2` key.
fn requirements_container(image: &str) -> String {
    format!("  requirements {{\n    container: \"{image}\"\n  }}\n")
}

/// The same `1.2` section, naming the list of alternatives the language also admits.
fn requirements_alternatives(images: &[&str]) -> String {
    let listed: Vec<String> = images.iter().map(|image| format!("\"{image}\"")).collect();
    format!(
        "  requirements {{\n    container: [{}]\n  }}\n",
        listed.join(", ")
    )
}

/// A WDL document of language `version`: one task per entry of `tasks`, each with the command
/// the language requires of one and the section that entry carries, and a workflow that calls
/// every one of them.
fn document(version: &str, tasks: &[(&str, String)]) -> String {
    let mut text = format!("version {version}\n\n");
    for (name, section) in tasks {
        text.push_str(&format!(
            "task {name} {{\n  command <<<\n    echo {name}\n  >>>\n{section}}}\n\n"
        ));
    }
    text.push_str(&format!(
        "workflow {WORKFLOW_NAME} {{\n  input {{\n    String label\n  }}\n"
    ));
    for (name, _section) in tasks {
        text.push_str(&format!("  call {name}\n"));
    }
    text.push_str("}\n");
    text
}

/// The whole `statusMessage` a read must carry for a definition whose tasks are `tasks`: the
/// entry-point document's name, the workflow's line, one line per call it makes, one per task
/// the document declares, and then each diagnostic on a line of its own, the first of them one
/// blank line below the outline.
fn expected_message(tasks: &[(&str, String)], diagnostics: &[String]) -> String {
    let mut message = format!("main.wdl\n    workflow {WORKFLOW_NAME}\n");
    for (name, _section) in tasks {
        message.push_str(&format!("        call {name}\n"));
    }
    for (name, _section) in tasks {
        message.push_str(&format!("    task {name}\n"));
    }
    for diagnostic in diagnostics {
        message.push_str(&format!("\n{diagnostic}"));
    }
    message
}

/// A definition archive carrying `main.wdl`, built with the maintained implementation of the
/// format entirely in memory and base64-encoded as a JSON request carries a blob member.
fn definition_zip(text: &str) -> String {
    let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options: zip::write::SimpleFileOptions = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    archive
        .start_file("main.wdl", options)
        .expect("the archive takes an entry");
    archive
        .write_all(text.as_bytes())
        .expect("the entry takes the document");
    let bytes = archive
        .finish()
        .expect("the archive finishes")
        .into_inner();
    aws_smithy_types::base64::encode(&bytes)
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

/// One row: a definition, the container registry map the create carries for it, and the
/// diagnostics reading the two together must report.
struct Case {
    /// How the row is reported in a failure, and the version name it is created under.
    case: &'static str,
    /// The language version the document states.
    version: &'static str,
    /// Each task the document declares: its name and the section naming what it runs in.
    tasks: Vec<(&'static str, String)>,
    /// The `containerRegistryMap` the create carries, or none for a create carrying none.
    map: Option<Value>,
    /// The images, with the task that asks for each, the read must report as unmapped, in
    /// order.
    unmapped: Vec<(String, &'static str)>,
}

/// An image mapping to a destination in this account's own private registry, which is the only
/// destination a create is accepted for.
fn image_mapping(source: &str) -> Value {
    json!({ "sourceImage": source, "destinationImage": private_image("mirrored:latest") })
}

fn cases() -> Vec<Case> {
    let public_image = "public.ecr.aws/amazonlinux/amazonlinux:2023";
    vec![
        // The whole class: a task asking for an image of a registry that is not the account's
        // own, and a create that maps nothing.
        Case {
            case: "an image on the public registry with no map at all",
            version: "1.1",
            tasks: vec![("say", runtime_docker(public_image))],
            map: None,
            unmapped: vec![(public_image.to_string(), "say")],
        },
        // The same image, mapped by its own reference: there is nothing to report.
        Case {
            case: "an image the map maps by its own reference",
            version: "1.1",
            tasks: vec![("say", runtime_docker(public_image))],
            map: Some(json!({ "imageMappings": [image_mapping(public_image)] })),
            unmapped: vec![],
        },
        // A map that maps another image entirely: this one is still unmapped.
        Case {
            case: "a map naming a different image",
            version: "1.1",
            tasks: vec![("say", runtime_docker(public_image))],
            map: Some(json!({
                "imageMappings": [image_mapping("quay.io/biocontainers/samtools:1.19")],
            })),
            unmapped: vec![(public_image.to_string(), "say")],
        },
        // The map's other way of mapping: the whole upstream REGISTRY the image is written on.
        Case {
            case: "an image whose upstream registry is mapped",
            version: "1.1",
            tasks: vec![("align", runtime_docker("quay.io/biocontainers/samtools:1.19"))],
            map: Some(json!({
                "registryMappings": [
                    { "upstreamRegistryUrl": "quay.io", "ecrRepositoryPrefix": "quay" },
                ],
            })),
            unmapped: vec![],
        },
        // The same mapping written the way a registry URL is written for a browser: the host a
        // client dials is the same one.
        Case {
            case: "an upstream registry written with a scheme",
            version: "1.1",
            tasks: vec![("align", runtime_docker("quay.io/biocontainers/samtools:1.19"))],
            map: Some(json!({
                "registryMappings": [
                    { "upstreamRegistryUrl": "https://quay.io/", "ecrRepositoryPrefix": "quay" },
                ],
            })),
            unmapped: vec![],
        },
        // A registry mapping of another registry reaches nothing on this one.
        Case {
            case: "an image on a registry the map does not name",
            version: "1.1",
            tasks: vec![("say", runtime_docker(public_image))],
            map: Some(json!({
                "registryMappings": [
                    { "upstreamRegistryUrl": "quay.io", "ecrRepositoryPrefix": "quay" },
                ],
            })),
            unmapped: vec![(public_image.to_string(), "say")],
        },
        // A registry mapping narrowed to a repository prefix reaches the repositories under it.
        Case {
            case: "a registry mapping whose repository prefix reaches the image",
            version: "1.1",
            tasks: vec![("align", runtime_docker("quay.io/biocontainers/samtools:1.19"))],
            map: Some(json!({
                "registryMappings": [{
                    "upstreamRegistryUrl": "quay.io",
                    "ecrRepositoryPrefix": "quay",
                    "upstreamRepositoryPrefix": "biocontainers",
                }],
            })),
            unmapped: vec![],
        },
        // And only those: an image of another repository of that registry is unmapped.
        Case {
            case: "a registry mapping narrowed to another repository prefix",
            version: "1.1",
            tasks: vec![("align", runtime_docker("quay.io/aside/samtools:1.19"))],
            map: Some(json!({
                "registryMappings": [{
                    "upstreamRegistryUrl": "quay.io",
                    "ecrRepositoryPrefix": "quay",
                    "upstreamRepositoryPrefix": "biocontainers",
                }],
            })),
            unmapped: vec![("quay.io/aside/samtools:1.19".to_string(), "align")],
        },
        // An image of the account's OWN private registry is pulled from there, so a create
        // carrying no map at all has nothing to report about it.
        Case {
            case: "an image already in the account's private registry",
            version: "1.1",
            tasks: vec![("align", runtime_docker(&private_image("aligner:v1")))],
            map: None,
            unmapped: vec![],
        },
        // A reference naming no registry at all, which the map can still map by the reference
        // itself.
        Case {
            case: "an unqualified reference the map maps",
            version: "1.1",
            tasks: vec![("say", runtime_docker("amazonlinux:2023"))],
            map: Some(json!({ "imageMappings": [image_mapping("amazonlinux:2023")] })),
            unmapped: vec![],
        },
        Case {
            case: "an unqualified reference nothing maps",
            version: "1.1",
            tasks: vec![("say", runtime_docker("amazonlinux:2023"))],
            map: None,
            unmapped: vec![("amazonlinux:2023".to_string(), "say")],
        },
        // The `1.2` section and key name the same thing, so they are read the same way.
        Case {
            case: "an image named by the requirements section",
            version: "1.2",
            tasks: vec![("say", requirements_container(public_image))],
            map: None,
            unmapped: vec![(public_image.to_string(), "say")],
        },
        // A task may name a LIST of alternatives: each is an image that task asks for, so each
        // unmapped one is reported, and a mapped one is not.
        Case {
            case: "a list of alternatives, one of them mapped",
            version: "1.2",
            tasks: vec![(
                "say",
                requirements_alternatives(&[public_image, "quay.io/biocontainers/samtools:1.19"]),
            )],
            map: Some(json!({ "imageMappings": [image_mapping(public_image)] })),
            unmapped: vec![("quay.io/biocontainers/samtools:1.19".to_string(), "say")],
        },
        // One task naming the same image under both keys asks for one image.
        Case {
            case: "the same image under both keys of one section",
            version: "1.1",
            tasks: vec![(
                "say",
                format!(
                    "  runtime {{\n    docker: \"{public_image}\"\n    \
                     container: \"{public_image}\"\n  }}\n"
                ),
            )],
            map: None,
            unmapped: vec![(public_image.to_string(), "say")],
        },
        // Several tasks: one line per unmapped image, naming the task that asks for it, in the
        // order the document declares them — and nothing for the task whose image is mapped or
        // the task that asks for no image at all.
        Case {
            case: "several tasks asking for several images",
            version: "1.1",
            tasks: vec![
                ("say", runtime_docker(public_image)),
                ("align", runtime_docker("quay.io/biocontainers/samtools:1.19")),
                ("mirror", runtime_docker(&private_image("aligner:v1"))),
                ("plain", String::new()),
            ],
            map: Some(json!({
                "imageMappings": [image_mapping("quay.io/biocontainers/samtools:1.19")],
            })),
            unmapped: vec![(public_image.to_string(), "say")],
        },
        // A definition whose tasks ask for no image at all has nothing to report.
        Case {
            case: "a task naming no image",
            version: "1.1",
            tasks: vec![("plain", String::new())],
            map: None,
            unmapped: vec![],
        },
    ]
}

/// The create body a row asks for, shared by the workflow and the version it is read back
/// through.
fn request_for(case: &Case) -> Value {
    let mut body = json!({
        "engine": "WDL",
        "definitionZip": definition_zip(&document(case.version, &case.tasks)),
    });
    if let Some(map) = &case.map {
        body.as_object_mut()
            .expect("the request is an object")
            .insert("containerRegistryMap".to_string(), map.clone());
    }
    body
}

/// The whole `statusMessage` a row's read must carry.
fn expected_for(case: &Case) -> String {
    let diagnostics: Vec<String> = case
        .unmapped
        .iter()
        .map(|(image, task)| unmapped_image(image, task))
        .collect();
    expected_message(&case.tasks, &diagnostics)
}

/// Assert the `statusMessage` a read carried is the whole value the row pins.
fn assert_message(case: &Case, via: &str, body: &Value) {
    let message = body
        .get("statusMessage")
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!(
                "case {:?} read via {via}: expected a statusMessage, got {body:?}",
                case.case
            )
        });
    let expected = expected_for(case);
    assert_eq!(
        message, expected,
        "case {:?} read via {via}: expected statusMessage {expected:?}, got {message:?}",
        case.case
    );
}

#[tokio::test]
async fn a_workflow_reports_every_container_image_its_map_does_not_cover() {
    let router = emulator();
    for case in cases() {
        let mut body = request_for(&case);
        let members = body.as_object_mut().expect("the request is an object");
        members.insert(
            "requestId".to_string(),
            json!(format!("workflow-{}", case.case)),
        );
        members.insert("name".to_string(), json!(case.case.replace(' ', "-")));
        let (status, created) = create_workflow(&router, &body).await;
        let workflow_id = created_id(case.case, status, &created);

        let (status, read) = get_workflow(&router, &workflow_id).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200 from GetWorkflow, got {read:?}",
            case.case
        );
        assert_message(&case, "GetWorkflow", &read);
    }
}

#[tokio::test]
async fn a_workflow_version_reports_every_container_image_its_map_does_not_cover() {
    let router = emulator();
    let (status, created) = create_workflow(
        &router,
        &json!({
            "requestId": "unmapped-images-owner",
            "definitionUri": "s3://omics-emulator-bucket/workflow.zip",
        }),
    )
    .await;
    let workflow_id = created_id("the versions' workflow", status, &created);

    for (index, case) in cases().into_iter().enumerate() {
        let version_name = format!("version-{index}");
        let mut body = request_for(&case);
        let members = body.as_object_mut().expect("the request is an object");
        members.insert("versionName".to_string(), json!(version_name));
        members.insert(
            "requestId".to_string(),
            json!(format!("version-{}", case.case)),
        );
        let (status, created) = create_version(&router, &workflow_id, &body).await;
        assert_eq!(
            status, 201,
            "case {:?}: expected 201 from CreateWorkflowVersion, got {created:?}",
            case.case
        );

        let (status, read) = get_version(&router, &workflow_id, &version_name).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200 from GetWorkflowVersion, got {read:?}",
            case.case
        );
        assert_message(&case, "GetWorkflowVersion", &read);
    }
}
