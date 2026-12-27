// SPDX-License-Identifier: CC0-1.0

//! What READING a workflow's definition establishes about the workflow itself.
//!
//! A create carries the definition as an archive, whose documents are kept beside the record
//! ([`super::workflow_definition`]) so a run has something to carry out. Reading those
//! documents establishes three things the API reports about the WORKFLOW rather than about
//! any run of it:
//!
//! * `main` — the entry-point document the workflow is entered at, which a create that named
//!   none leaves to the archive to settle;
//! * `parameterTemplate` — one entry per input parameter the definition declares, which is
//!   what `parameterTemplate`'s own documentation says the service derives when the request
//!   carries none: "If this field is blank, Amazon Web Services HealthOmics will
//!   automatically parse the parameter template values from your workflow definition file.";
//! * `statusMessage` — a SUMMARY of the definition the read went through, laid out as the
//!   service lays one out: the entry-point document on the first line and one indented line per
//!   declaration that document makes — its workflows, the calls each workflow makes, one level
//!   deeper, and the tasks the document declares — and, for a definition declaring no input
//!   parameter at all, the sentence the service answers that with in front of it, on the same
//!   line, a single space ahead of the document's name, and after it one DIAGNOSTIC line per
//!   container image the document's tasks ask for that the create's container registry map
//!   does not map ([`super::container_registry_map`]), since `statusMessage` is the only
//!   channel by which a caller learns a task of the workflow will not be served its image.
//!
//! The grammar is not read here either: the document is parsed by `wdl-ast`, the same
//! maintained parser a run's performance is carried out over
//! ([`super::workflow_execution`]), so what is reported follows from the definition the
//! caller really uploaded and from nothing else. A definition this emulator holds no content
//! for — one named by URI or by a repository — establishes none of the three, exactly as it
//! establishes no `digest`.

use std::collections::BTreeMap;

use ::wdl_ast::v1::{
    CallStatement, Expr, LiteralExpr, LiteralString, MetadataValue, StringPart, TaskDefinition,
    WorkflowDefinition, WorkflowItem,
};
use ::wdl_ast::{Ast, AstNode, AstToken, Document};

use super::container_registry_map::ContainerImageSources;
use super::workflow_definition::{WorkflowDefinitionArchive, WDL_DOCUMENT_EXTENSION};
use super::workflow_execution::{single_line, FALLBACK_LANGUAGE_VERSION, PERFORMED_ENGINES};
use crate::ops::types::WorkflowParameter;

/// What the service answers as a workflow's `statusMessage` when reading its definition found
/// no input parameter to build a parameter template from.
///
/// Fixed text, so it is reproduced as the service words it; nothing of it varies with the
/// definition, which is why the sentence opens such a workflow's report, a single space in
/// front of the summary of the declarations the read went through.
pub const NO_INPUT_PARAMETERS_STATUS_MESSAGE: &str =
    "No input parameters found in the workflow definition. Ensure your workflow definition \
     contains valid parameter names or upload a parameters template to define the workflow \
     parameters.";

/// The most parameters this emulator derives from one definition.
///
/// The modelled `WorkflowParameterTemplate` holds at most 2000 entries
/// (`smithy_query(query="shape",shape="WorkflowParameterTemplate")`), so a definition
/// declaring more inputs than a template can carry is read up to that ceiling rather than
/// building a map no reader of it could report.
pub const MAX_DERIVED_PARAMETERS: usize = 2000;

/// The most characters of a container image reference read out of a definition.
///
/// A mapping states the image it maps as the modelled `Uri` (length 1..750,
/// `smithy_query(query="shape",shape="ImageMapping")`), so a reference longer than any mapping
/// could name is read up to that bound.
pub const MAX_IMAGE_REFERENCE: usize = 750;

/// The most characters a derived parameter description carries.
///
/// The modelled `WorkflowParameterDescription` length is 0..256
/// (`smithy_query(query="shape",shape="WorkflowParameter")`), so a longer description in the
/// definition is read up to that bound.
pub const MAX_PARAMETER_DESCRIPTION: usize = 256;

/// The most workflow declarations of one document the summary lists.
///
/// The EMULATOR's bound: the document is caller-supplied text, so what one summary may grow a
/// line for is stated here rather than left to the document's own size. A definition document
/// declares one workflow.
pub const MAX_SUMMARISED_WORKFLOWS: usize = 64;

/// The most task declarations of one document the summary lists, for the same reason: a
/// definition document declares a handful of tasks.
pub const MAX_SUMMARISED_DECLARATIONS: usize = 256;

/// What each LEVEL of the summary's declaration lines is indented by: the service lays the
/// declarations found in the entry-point document out under its name, four spaces in, and what
/// one of those declarations is made of one level deeper again.
const SUMMARY_INDENT: &str = "    ";

/// The most characters a derived parameter NAME carries, which is the modelled
/// `WorkflowParameterName` length (1..128,
/// `smithy_query(query="shape",shape="WorkflowParameterTemplate")`). A declaration whose name
/// no template key could carry is left out of the derived template rather than written into a
/// map no reader of it could report.
pub const MAX_PARAMETER_NAME: usize = 128;

/// The most characters a derived status message carries.
///
/// The EMULATOR's bound: every name the summary lists is an identifier the caller's own
/// definition chose, so what one summary may grow to is stated here. The modelled
/// `WorkflowStatusMessage` publishes no length, only a pattern
/// (`smithy_query(query="shape",shape="WorkflowStatusMessage")`).
pub const MAX_STATUS_MESSAGE: usize = 4096;

/// How deeply a parameter's metadata entry is followed looking for its description. The
/// EMULATOR's bound on a caller-supplied metadata section that nests objects.
const MAX_METADATA_DEPTH: usize = 4;

/// What reading one workflow definition established.
///
/// Every member is what the DEFINITION says, so a workflow this emulator holds no definition
/// content for carries the default: no entry point beyond the one the create named, no
/// derived parameter and nothing found to report.
#[derive(Debug, Clone, Default)]
pub struct DefinitionReading {
    /// The entry-point document: the one the create named, or the one the archive settles on
    /// for a create that named none.
    pub main: Option<String>,
    /// One entry per input parameter the definition declares, keyed by the parameter's own
    /// name as a run's parameters document spells it.
    pub parameter_template: BTreeMap<String, WorkflowParameter>,
    /// What reading the definition found, as the workflow's `statusMessage`.
    pub status_message: Option<String>,
}

/// Read the definition `archive` a create carried, entered at the `main` it named, for the
/// `engine` it declared, against the `images` that create settled its tasks' container images
/// are pulled from.
///
/// The language this emulator reads is WDL — the grammar it holds a maintained parser for, the
/// same one a run's performance is carried out over. A definition written for another engine is
/// reported as one this emulator does not read, rather than blamed for not being a WDL
/// document; nothing is derived from it.
pub fn read_definition(
    engine: Option<&str>,
    archive: &WorkflowDefinitionArchive,
    declared_main: Option<&str>,
    images: ContainerImageSources<'_>,
) -> DefinitionReading {
    let mut reading = DefinitionReading {
        main: declared_main.map(str::to_string),
        ..DefinitionReading::default()
    };
    // An archive with no entry point this emulator can settle on is one nothing was read
    // from: the create's own `main` is all there is to report.
    let Some((path, text)) = archive.main_document(declared_main) else {
        return reading;
    };
    // The entry point as the workflow reports it: the one the create named, or the one the
    // archive settled on for a create that named none. The same name opens the summary.
    let entry = declared_main.unwrap_or(path);
    reading.main = Some(entry.to_string());
    // Which language the entry point is in: the engine the create declared, and for a create
    // that declared none the document's own extension, since an archive entered at a WDL
    // document is a WDL workflow.
    let wdl = match engine {
        Some(declared) => PERFORMED_ENGINES.contains(&declared),
        None => path.ends_with(WDL_DOCUMENT_EXTENSION),
    };
    if !wdl {
        reading.status_message = Some(single_line(&format!(
            "The workflow definition {path} is written in a language this emulator does not \
             read."
        )));
        return reading;
    }
    let (document, diagnostics) = Document::parse(text, Some(FALLBACK_LANGUAGE_VERSION));
    // Only an ERROR says the document could not be read: the parser also reports warnings and
    // notes about a document it read in full, and a definition the service accepted is one the
    // parameter template is still derived from.
    if diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity() == ::wdl_ast::Severity::Error)
    {
        reading.status_message = Some(single_line(&format!(
            "The workflow definition {path} is not a well-formed document of its language."
        )));
        return reading;
    }
    let Ast::V1(ast) = document.ast() else {
        reading.status_message = Some(single_line(&format!(
            "The workflow definition {path} states a language version this emulator does not \
             read."
        )));
        return reading;
    };
    let tasks: Vec<TaskDefinition> = ast.tasks().take(MAX_SUMMARISED_DECLARATIONS).collect();
    let workflows: Vec<WorkflowDefinition> =
        ast.workflows().take(MAX_SUMMARISED_WORKFLOWS).collect();
    // What the entry-point document DECLARES: one line per workflow, each followed by the calls
    // that workflow makes one level deeper, then one line per task the document declares, in
    // the order the document states them. That is the summary's body.
    let mut declared: Vec<(usize, String)> = Vec::new();
    for workflow in &workflows {
        declared.push((1, format!("workflow {}", workflow.name().text())));
        declared.extend(
            workflow_calls(workflow)
                .into_iter()
                .map(|called| (2, format!("call {called}"))),
        );
    }
    declared.extend(
        tasks
            .iter()
            .map(|task| (1, format!("task {}", task.name().text()))),
    );
    // A parameter template is the input surface of ONE workflow, so it is derived only from a
    // document declaring exactly one; the summary lists whatever the document declares.
    let mut inputs = Vec::new();
    if let [workflow] = workflows.as_slice() {
        let described = parameter_descriptions(workflow);
        if let Some(section) = workflow.input() {
            for declaration in section.declarations() {
                if reading.parameter_template.len() >= MAX_DERIVED_PARAMETERS {
                    break;
                }
                let name = declaration.name().text().to_string();
                // A name no modelled template key could carry is not one this template
                // defines.
                if name.chars().count() > MAX_PARAMETER_NAME {
                    continue;
                }
                // The language's own rule for an optional input: one the caller may leave
                // out, which is a declaration carrying a default value or one of an optional
                // type.
                let optional = declaration.expr().is_some() || declaration.ty().is_optional();
                let description = described.get(&name).cloned().unwrap_or_default();
                reading.parameter_template.insert(
                    name.clone(),
                    WorkflowParameter {
                        description: Some(description),
                        optional: Some(optional),
                    },
                );
                inputs.push(name);
            }
        }
    }
    // What the tasks of that document ask to be RUN IN, against what the create said those
    // images are pulled from: an image neither the account's own private registry holds nor
    // the map maps is one no task could pull, which is what the diagnostic says.
    let unmapped: Vec<String> = declared_container_images(&tasks)
        .into_iter()
        .filter(|(_task, image)| !images.maps(image))
        .map(|(task, image)| unmapped_image_diagnostic(&image, &task))
        .collect();
    reading.status_message = Some(definition_summary(
        entry,
        &declared,
        inputs.is_empty(),
        &unmapped,
    ));
    reading
}

/// What a workflow reports about one container image its definition asks for that nothing maps.
///
/// Fixed text as the service words it for this diagnostic; its variable parts are the image
/// reference as the definition writes it and the name of the task that asks for it, both read
/// out of the submitted definition.
#[must_use]
pub fn unmapped_image_diagnostic(image: &str, task: &str) -> String {
    format!(
        "The image '{image}' used in task '{task}' does not have a pull-through cache mapping \
         provided in container-registry-map"
    )
}

/// Every container image the document's tasks ask to be run in, paired with the task that asks
/// for it, in the order the document declares them.
///
/// A task states that image in its `runtime` section (`docker`, the `version 1.0`/`1.1` form)
/// or in its `requirements` section (`container`, the `1.2` one); both sections and both keys
/// name the same thing, so both are read, each as the one reference it is or as the list of
/// alternatives the language also admits. Only a LITERAL reference is read: one assembled by a
/// placeholder is not an image the definition names.
fn declared_container_images(tasks: &[TaskDefinition]) -> Vec<(String, String)> {
    let mut declared: Vec<(String, String)> = Vec::new();
    for task in tasks {
        let name = task.name().text().to_string();
        let mut items: Vec<(String, Expr)> = Vec::new();
        if let Some(section) = task.runtime() {
            for item in section.items() {
                items.push((item.name().text().to_string(), item.expr()));
            }
        }
        if let Some(section) = task.requirements() {
            for item in section.items() {
                items.push((item.name().text().to_string(), item.expr()));
            }
        }
        for (key, expr) in &items {
            if !matches!(key.as_str(), "docker" | "container") {
                continue;
            }
            for image in literal_strings(expr) {
                if declared.len() >= MAX_SUMMARISED_DECLARATIONS {
                    return declared;
                }
                // One task asking for one image twice — in both sections, or twice in a list
                // of alternatives — is one image that task asks for.
                if !declared
                    .iter()
                    .any(|(asked_by, asked_for)| asked_by == &name && asked_for == &image)
                {
                    declared.push((name.clone(), image));
                }
            }
        }
    }
    declared
}

/// The references one declaration states: the string it is, or the strings of the list of
/// alternatives it is. Anything else states no reference this reading can name.
fn literal_strings(expr: &Expr) -> Vec<String> {
    match expr {
        Expr::Literal(LiteralExpr::String(text)) => {
            literal_text(text, MAX_IMAGE_REFERENCE).into_iter().collect()
        }
        Expr::Literal(LiteralExpr::Array(values)) => values
            .elements()
            .filter_map(|element| match element {
                Expr::Literal(LiteralExpr::String(text)) => {
                    literal_text(&text, MAX_IMAGE_REFERENCE)
                }
                _ => None,
            })
            .take(MAX_SUMMARISED_DECLARATIONS)
            .collect(),
        _ => Vec::new(),
    }
}

/// The summary of a definition the read went through, as the service lays one out: the
/// entry-point document's own name on the first line, then one line per declaration that
/// document makes — its workflows, the calls each of them makes, and the tasks the document
/// declares — each indented by its own depth, and a newline closing the last line. A definition
/// `no_inputs` was read from — one declaring no input parameter to build a template from —
/// opens with the service's fixed sentence about that, a single space in front of the
/// document's name, so the whole report is one sentence followed by the outline.
///
/// Structure, never prose about what was parsed, and nothing about the inputs themselves,
/// which the workflow reports through `parameterTemplate` instead.
fn definition_summary(
    entry: &str,
    declared: &[(usize, String)],
    no_inputs: bool,
    diagnostics: &[String],
) -> String {
    let mut summary = String::new();
    if no_inputs {
        summary.push_str(NO_INPUT_PARAMETERS_STATUS_MESSAGE);
        summary.push(' ');
    }
    summary.push_str(entry);
    summary.push('\n');
    for (depth, declaration) in declared {
        let line = format!("{}{declaration}\n", SUMMARY_INDENT.repeat(*depth));
        // Bounded as a whole, and by whole lines, so what is reported is never half a
        // declaration.
        if summary.chars().count() + line.chars().count() > MAX_STATUS_MESSAGE {
            break;
        }
        summary.push_str(&line);
    }
    // What the read has to SAY about the definition, after the outline of it: each diagnostic
    // on a line of its own, the first of them one blank line below the outline's last line, so
    // the whole report is the outline and then what is wrong with it.
    for diagnostic in diagnostics {
        // Each on a line of its own; the first lands one blank line below the outline, whose
        // last line closed with a newline of its own.
        let line = format!("\n{diagnostic}");
        if summary.chars().count() + line.chars().count() > MAX_STATUS_MESSAGE {
            break;
        }
        summary.push_str(&line);
    }
    summary.chars().take(MAX_STATUS_MESSAGE).collect()
}

/// Every call one workflow makes, in the order the document states them, under the name the
/// workflow knows each by.
///
/// A call stated inside a `scatter` or an `if` block is still a call the workflow makes, so the
/// whole workflow block is walked rather than its top-level statements alone, bounded in number
/// like everything else read out of a caller-supplied document.
fn workflow_calls(workflow: &WorkflowDefinition) -> Vec<String> {
    workflow
        .inner()
        .descendants()
        .filter_map(CallStatement::cast)
        .filter_map(|call| call_name(&call))
        .take(MAX_SUMMARISED_DECLARATIONS)
        .collect()
}

/// What one `call` statement calls: the task it names, as the definition names it — the
/// document's own task, or one of an imported document qualified by that import's namespace.
///
/// The name the call binds its outputs under (the alias a statement may give it) is the
/// workflow's business, not the definition's outline: the outline reports WHAT is called.
fn call_name(call: &CallStatement) -> Option<String> {
    let target = call.target();
    let names: Vec<String> = target.names().map(|name| name.text().to_string()).collect();
    (!names.is_empty()).then(|| names.join("."))
}

/// The description the definition documents for each of its parameters, from the workflow's
/// own `parameter_meta` section — the section the language documents its inputs in.
///
/// A parameter the section says nothing about, or says something that is not text about, is
/// one the definition documents no description for.
fn parameter_descriptions(workflow: &WorkflowDefinition) -> BTreeMap<String, String> {
    let mut descriptions = BTreeMap::new();
    for item in workflow.items() {
        let WorkflowItem::ParameterMetadata(section) = item else {
            continue;
        };
        for entry in section.items() {
            if descriptions.len() >= MAX_DERIVED_PARAMETERS {
                break;
            }
            if let Some(text) = metadata_text(&entry.value(), 0) {
                descriptions.insert(entry.name().text().to_string(), text);
            }
        }
    }
    descriptions
}

/// The text one metadata entry carries: the string it is, or the `description` member of the
/// object it is — which is how the language's convention documents a parameter with more than
/// one note about it.
fn metadata_text(value: &MetadataValue, depth: usize) -> Option<String> {
    if depth >= MAX_METADATA_DEPTH {
        return None;
    }
    match value {
        MetadataValue::String(text) => literal_text(text, MAX_PARAMETER_DESCRIPTION),
        MetadataValue::Object(object) => object
            .items()
            .find(|item| item.name().text() == "description")
            .and_then(|item| metadata_text(&item.value(), depth + 1)),
        _ => None,
    }
}

/// The text of a string literal the definition states, inside `bound` characters; `None` for
/// one holding a placeholder, which is an expression rather than text.
fn literal_text(literal: &LiteralString, bound: usize) -> Option<String> {
    let mut text = String::new();
    for part in literal.parts() {
        match part {
            StringPart::Text(literal) => literal.unescape_to(&mut text),
            StringPart::Placeholder(_) => return None,
        }
    }
    Some(text.chars().take(bound).collect())
}

