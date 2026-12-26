// SPDX-License-Identifier: CC0-1.0

//! The document an AppConfig CONFIGURATION is validated against, and what that validation
//! does to the content a write supplies.
//!
//! "`Requires` is used exclusively by AppConfig. When a user creates an AppConfig
//! configuration in an SSM document, the user must also specify a required document for
//! validation purposes. In this case, an `ApplicationConfiguration` document requires an
//! `ApplicationConfigurationSchema` document for validation purposes"
//! (`CreateDocument`'s `Requires` doc) — so the schema document a configuration document
//! requires is not metadata that merely round-trips: it is the schema Systems Manager holds
//! every version of that configuration to. A version whose content the schema rejects is
//! refused `InvalidDocumentContent` and is never minted, so the document's `LatestVersion`
//! stays at the last version the schema admitted.
//!
//! The schema is applied by the one shared evaluator this emulator applies a stored JSON
//! Schema with ([`service_common::json_schema_check`]), which also words the violation report
//! the refusal carries — the report is the embedded validator's, not this service's.
//!
//! Both documents a check runs over are caller-stored, so every axis of the work is bounded
//! before any of it starts, and none of it runs where it could hold anything up:
//!
//! * HOW MANY schemas one write is held to ([`MAX_REQUIRED_SCHEMAS`]), with the requirements
//!   de-duplicated by the document version they name, so a `Requires` list carrying one
//!   document a hundred times costs one reading of it and one evaluation;
//! * the SIZE and the NESTING of each document, which is what reading either of them through
//!   [`load_single_document`] bounds ([`MAX_DOCUMENT_CONTENT`], [`MAX_DOCUMENT_DEPTH`]);
//! * the REFERENCES a schema carries ([`MAX_SCHEMA_REFS`]), because a reference is what makes
//!   a schema a graph rather than a tree;
//! * the STEPS the whole check may take ([`MAX_EVALUATION_PAIRS`]), as one budget spent across
//!   every schema rather than granted afresh per schema;
//! * the WALL CLOCK a write waits on it ([`SCHEMA_CHECK_BUDGET`]). The compile and the apply
//!   are synchronous and have no yield point, so they run on a blocking thread and the store's
//!   own guard is NOT held while they do: the critical section a write takes does not span the
//!   evaluation, and a cancellation has somewhere to land.
//!
//! One concern — what the document a write REQUIRES says about that write's content — beside
//! the admission rules ([`super::document_admission`]) and the content reading itself
//! ([`super::documents`]). Every name stays reachable as `crate::state::<name>` through
//! [`super`]'s re-export.

use ::std::time::Duration;

use ::serde_json::Value;
use ::service_common::json_schema_check::{evaluate, measured, violation_report, SchemaVerdict};

use super::*;

/// The document type whose content IS the JSON Schema a configuration is validated against.
/// One of the modelled `DocumentType` values (`crate::ops::types::DOCUMENT_TYPE_VALUES`), and
/// the counterpart of [`APPLICATION_CONFIGURATION_DOCUMENT_TYPE`].
pub const APPLICATION_CONFIGURATION_SCHEMA_DOCUMENT_TYPE: &str = "ApplicationConfigurationSchema";

/// The JSON Schema dialect a required schema document that declares no `$schema` of its own
/// is read under: the AppConfig User Guide's validator page names JSON Schema version 4.x as
/// what an AppConfig configuration schema is written in. A document that DOES declare a
/// dialect keeps it, so a draft-07 schema is evaluated as draft 07.
const REQUIRED_SCHEMA_DRAFT: ::service_common::json_schema_check::Draft =
    ::service_common::json_schema_check::Draft::V4;

/// How many of a write's requirements one check reads a schema off at all.
///
/// `DocumentRequiresList` carries no upper bound, so the number of requirements is the
/// caller's to choose, while an AppConfig configuration is validated against the ONE schema
/// document it requires. This caps the requirements one write reads and evaluates — the rest
/// are left unread rather than multiplying a document parse and an evaluation by a
/// caller-chosen count. EMULATOR-chosen: no published Systems Manager limit covers it.
const MAX_REQUIRED_SCHEMAS: usize = 8;

/// The most reference keywords a required schema may carry for this emulator to evaluate it.
///
/// A reference is what makes a schema a graph rather than a tree: a referenced subschema is
/// evaluated once per PATH that reaches it, so a chain of subschemas each naming the next
/// twice unfolds into `2^refs` walks of the schema while the schema itself stays small.
/// Bounding the references is what keeps that unfolding finite before anything runs, and its
/// factor is carried into [`MAX_EVALUATION_PAIRS`]. EMULATOR-chosen: no published Systems
/// Manager limit covers it.
const MAX_SCHEMA_REFS: usize = 8;

/// The most `(schema node, content node)` pairs ONE WRITE's whole check may consider, across
/// every schema it is held to.
///
/// A schema that is a tree visits each of its nodes at most once per content node it applies
/// to, so the PRODUCT of the two node counts bounds the keyword evaluations one schema's
/// application performs — the step budget the evaluator itself does not offer. Bounding each
/// count alone would not: a small schema against a large body, or the reverse, multiplies out.
/// A schema carrying REFERENCES is not a tree, so its node count enters that product
/// multiplied by the `2^refs` paths those references can unfold into ([`MAX_SCHEMA_REFS`]).
/// It is spent ACROSS the schemas of one write rather than granted per schema, so no count a
/// caller chooses multiplies it. Far above what a configuration schema and a configuration
/// need of each other, and far below the work a pair of 64 KB bodies could otherwise describe.
/// EMULATOR-chosen: no published Systems Manager limit covers it.
const MAX_EVALUATION_PAIRS: usize = 2_000_000;

/// How long a write waits for its content to be checked against the schemas it requires.
///
/// The bounds above are what bound the WORK; this bounds the WAIT, because the compile and the
/// apply run on a blocking thread that cannot be cancelled once started. A check that does not
/// answer inside it leaves the content unchecked ([`configuration_content_rejection`]).
/// EMULATOR-chosen, and generous: inside the bounds above a check is orders of magnitude
/// faster than this.
const SCHEMA_CHECK_BUDGET: Duration = Duration::from_secs(5);

/// ONE schema a configuration document's content is held to: the document version that
/// carries it, and the JSON Schema that version's content holds.
#[derive(Debug, Clone)]
pub struct RequiredSchema {
    /// The required document, as the store holds its name.
    pub document: String,
    /// The version of that document the requirement is against.
    pub version: u64,
    /// The JSON Schema that version's content is.
    pub schema: Value,
}

/// The JSON Schemas a write's `requires` names, in the order the requirements are recorded in
/// — the schemas the content that write supplies is validated against.
///
/// A requirement names a document and the version of it the requirement is against
/// ([`recorded_requires`]), so each entry is resolved the way every document read resolves
/// one: by name or by the ARN spelling of that name, through THIS endpoint. An entry naming a
/// document of another document type carries no schema at all — only an
/// `ApplicationConfigurationSchema` document's content IS a schema, and the catalogue Systems
/// Manager publishes holds none — and neither does one whose content holds no document tree (a
/// `TEXT` body), so such an entry contributes nothing to validate against rather than a schema
/// read off something that is not one.
///
/// At most [`MAX_REQUIRED_SCHEMAS`] requirements are read, and a document VERSION already read
/// is not read again however many requirements name it: the reading is one document parse per
/// entry, which is work a caller-chosen count must not multiply.
///
/// Takes a SHORT read of the store and hands back owned schemas, so the evaluation itself runs
/// with no guard held ([`configuration_content_rejection`]).
#[must_use]
pub fn required_configuration_schemas(
    store: &ComAmazonawsSsmAmazonssmState,
    region: &str,
    requires: Option<&[DocumentRequires]>,
) -> Vec<RequiredSchema> {
    let Some(requires) = requires else {
        return Vec::new();
    };
    if requires.len() > MAX_REQUIRED_SCHEMAS {
        tracing::warn!(
            requirements = requires.len(),
            "a write names more required documents than this emulator reads a schema off, so \
             its content is held to the first of them"
        );
    }
    let mut resolved: Vec<RequiredSchema> = Vec::new();
    for entry in requires.iter().take(MAX_REQUIRED_SCHEMAS) {
        let Some(query) =
            parse_document_query(&entry.name).filter(|query| query.names_this_endpoint(region))
        else {
            continue;
        };
        // Only a document this account CREATED can be the schema a configuration is validated
        // against: the catalogue Systems Manager publishes carries no
        // `ApplicationConfigurationSchema` document. Read by reference, so no requirement
        // copies a stored record.
        let Some(record) = store.document(region, query.name) else {
            continue;
        };
        if record.document_type != APPLICATION_CONFIGURATION_SCHEMA_DOCUMENT_TYPE {
            continue;
        }
        // "The document version required by the current document"
        // (`DocumentRequires$Version`); a requirement that names none is against the version in
        // force for that document, which is its default one.
        let selected = match entry.version.as_deref().filter(|named| !named.is_empty()) {
            Some(selector) => record.select(selector),
            None => record.version(record.default_version),
        };
        let Some(version) = selected else {
            continue;
        };
        // The same document version named twice is one schema: de-duplicated BEFORE its
        // content is read, so a repeated requirement costs neither a parse nor an evaluation.
        if resolved
            .iter()
            .any(|held| held.document == record.name && held.version == version.version)
        {
            continue;
        }
        let Some(schema) = document_json(&version.content, &version.document_format) else {
            continue;
        };
        resolved.push(RequiredSchema {
            document: record.name.clone(),
            version: version.version,
            schema,
        });
    }
    resolved
}

/// Why `content`, written in `format`, is no configuration the schemas it is validated
/// against admit — the report the refusal carries — or `None` when every one of them admits
/// it.
///
/// The content is applied to the schemas as the document tree it is: a `JSON` or `YAML` body
/// is the document it parses to, while a `TEXT` body carries no document tree at all
/// ([`parse_document_content`]), so there is nothing to apply a JSON Schema to and nothing in
/// such a body is refused here.
///
/// Everything is taken by value and the evaluation runs on a blocking thread under
/// [`SCHEMA_CHECK_BUDGET`]: the caller holds no guard of the document store while this runs, so
/// the critical section its write takes does not span the check, and the async worker serving
/// the request is not occupied by work that has no yield point.
///
/// A check that leaves the content UNCHECKED against one of its schemas — a required document
/// whose content is no schema this evaluator can build, one past the step budget the write has
/// left, or an evaluation that did not answer inside the wall-clock budget — reports nothing
/// about the content for it: nothing was learned, so a refusal would be a verdict no validator
/// gave. The schemas that did answer still decide it.
pub async fn configuration_content_rejection(
    content: String,
    format: String,
    schemas: Vec<RequiredSchema>,
) -> Option<String> {
    if schemas.is_empty() {
        return None;
    }
    // Content the service cannot read as a document tree is not this reading's to refuse: the
    // write parses it against its own document type and reports what that parse found.
    let instance = document_json(&content, &format)?;
    match ::tokio::time::timeout(
        SCHEMA_CHECK_BUDGET,
        ::tokio::task::spawn_blocking(move || first_violation(&schemas, &instance)),
    )
    .await
    {
        Ok(Ok(report)) => report,
        // The check did not finish inside the budget, or the thread it ran on did not come back
        // with an answer: the content was neither shown to violate a schema nor shown to
        // satisfy one, so this reports nothing about it.
        Ok(Err(_)) | Err(_) => {
            tracing::warn!(
                "a required document's schema was not applied to a document's content inside \
                 the budget this emulator allows, so the content was not checked against it"
            );
            None
        }
    }
}

/// The report of the first violation `schemas` find in `instance`, or `None` when every schema
/// that could be applied admits it.
///
/// Synchronous and borrowing nothing from the request: the caller runs it on a blocking thread
/// ([`configuration_content_rejection`]). [`MAX_EVALUATION_PAIRS`] is spent across the loop, so
/// the whole call considers at most that many node pairs however many schemas it was handed.
fn first_violation(schemas: &[RequiredSchema], instance: &Value) -> Option<String> {
    let instance_nodes = measured(instance).nodes;
    let mut budget = MAX_EVALUATION_PAIRS;
    for required in schemas {
        let shape = measured(&required.schema);
        // A reference lets one subschema be reached by several paths, so the schema's node
        // count enters the step bound multiplied by the paths its references can unfold into.
        let unfolded = shape.nodes.saturating_mul(1 << shape.refs.min(MAX_SCHEMA_REFS));
        let pairs = unfolded.saturating_mul(instance_nodes);
        if shape.refs > MAX_SCHEMA_REFS || pairs > budget {
            tracing::warn!(
                schema_nodes = shape.nodes,
                schema_refs = shape.refs,
                instance_nodes,
                "a required document's schema would be applied in more steps than this write \
                 has left, so the content was not checked against it"
            );
            continue;
        }
        budget -= pairs;
        match evaluate(
            required.schema.clone(),
            instance.clone(),
            required_schema_url(required),
            REQUIRED_SCHEMA_DRAFT,
        ) {
            SchemaVerdict::Compliant => {}
            SchemaVerdict::Violation { finding, node } => {
                return Some(violation_report(&finding, &node))
            }
            // The required document's own content is no schema, so nothing was applied to
            // this content and nothing about it is known from this requirement.
            SchemaVerdict::Unbuildable { original } => tracing::warn!(
                original,
                "a required document's content is no JSON Schema this emulator can build, \
                 so the content was not checked against it"
            ),
        }
    }
    None
}

/// The resource identifier a required document's schema is compiled under, which is the only
/// resource the evaluation resolves ([`service_common::json_schema_check::NoSchemaResources`]):
/// the document version that carries the schema.
fn required_schema_url(required: &RequiredSchema) -> String {
    format!(
        "https://ssm.amazonaws.com/documents/{}/versions/{}",
        required.document, required.version
    )
}

/// The document tree `content` holds as the JSON value that renders it, or `None` when it
/// holds no document tree — a `TEXT` body, or content this service cannot read as one
/// document.
///
/// The ONE reading both halves of this module do: the schema a required document carries and
/// the content that schema is applied to are each read out of a stored or submitted body the
/// same way, through the reader that bounds the untrusted bytes before a tree exists to
/// measure ([`load_single_document`]).
fn document_json(content: &str, format: &str) -> Option<Value> {
    if format == DOCUMENT_FORMAT_TEXT {
        return None;
    }
    let tree = load_single_document(content).ok()?;
    document_as_json(&tree, MAX_DOCUMENT_DEPTH)
}
