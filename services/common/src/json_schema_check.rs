// SPDX-License-Identifier: CC0-1.0

//! Applying ONE caller-stored JSON Schema document to ONE caller-supplied document, and
//! reporting the violation the way the json-schema validator AWS embeds reports it.
//!
//! Several services hold a JSON Schema a caller stored and gate a later call on whether
//! another caller-supplied document satisfies it — a configuration validated against the
//! schema a profile carries, a configuration document validated against the schema document
//! it requires. The schema is compiled and applied by the maintained `boon` evaluator; what
//! lives here is everything AROUND that call which the services would otherwise each spell
//! for themselves:
//!
//! * the schema resources a compiled schema may resolve, which are NONE beyond the document
//!   it was handed ([`NoSchemaResources`]);
//! * the SHAPE of a caller-stored document ([`measured`]), from which a caller of this module
//!   decides whether applying it is work it is prepared to do — a schema is a graph rather
//!   than a tree once it carries a reference keyword, so one subschema can be walked once per
//!   path that reaches it;
//! * the one violation a refusal reports ([`SchemaVerdict::Violation`]): the finding about
//!   the DEEPEST node the evaluation failed at, and the JSON pointer of that node;
//! * the wording of that finding and of the bracketed report that carries it
//!   ([`violation_report`]), which is the embedded validator's own and not each service's.
//!
//! The evaluation is synchronous and borrows nothing from the request, so a caller may run it
//! on a blocking thread under a wall-clock budget, or inline where the documents it is handed
//! are already bounded by the members they were stored through.

use ::serde_json::Value;

/// The JSON Schema dialect a caller names as the one to read a schema declaring no `$schema`
/// of its own under. Re-exported so a service names the dialect without depending on the
/// evaluator directly.
pub use ::boon::Draft;

/// What applying one schema to one document reported.
#[derive(Debug)]
pub enum SchemaVerdict {
    /// The document satisfies the schema.
    Compliant,
    /// It does not: the finding about the violating node, and the node itself as a JSON
    /// pointer ([`ROOT_NODE`] for the document as a whole).
    Violation { finding: String, node: String },
    /// The schema document is no JSON Schema this evaluator can build a schema from, so the
    /// document was never checked against anything. Carries the evaluator's own account of
    /// why, which a refusal relays.
    Unbuildable { original: String },
}

/// The node a violation of the checked document as a WHOLE is reported at, written as the
/// root JSON pointer.
pub const ROOT_NODE: &str = "/";

/// The schema resources a compiled schema resolves a `$ref` against: NOTHING but the document
/// the compilation was handed.
///
/// A stored schema is a document any caller supplies and `$ref` is a dynamic resolution
/// mechanism, so a schema could name a resource by any URL — including a `file:` one.
/// Registering this as the compiler's loader REPLACES the one it comes with, so a reference
/// the compiled document does not satisfy resolves to an error instead of reaching the host's
/// filesystem or network.
#[derive(Debug)]
pub struct NoSchemaResources;

impl ::boon::UrlLoader for NoSchemaResources {
    fn load(&self, _url: &str) -> Result<Value, Box<dyn ::std::error::Error>> {
        // The reference itself is part of a caller-stored document, which a service may hold
        // as a sensitive member, so it is not written to the log: that a reference was not
        // resolved is what a developer needs here, and the document that carried it travels
        // only in the refusal the gated call answers with.
        tracing::warn!(
            "a stored JSON Schema references a schema resource outside its own document, \
             which this emulator resolves nothing for"
        );
        Err("this emulator resolves no schema resource outside the stored schema's own \
             document"
            .into())
    }
}

/// What [`measured`] reports about one document.
#[derive(Debug, Default)]
pub struct DocumentShape {
    /// The deepest nesting level in it, the root counting as one.
    pub depth: usize,
    /// How many JSON nodes it holds.
    pub nodes: usize,
    /// How many reference keywords it carries — the ones that make a schema a graph.
    pub refs: usize,
}

/// Every keyword a schema names another subschema with, counted by [`measured`] because each
/// of them is what can make the evaluation walk one subschema more than once.
///
/// All of the forms, not just `$ref`: a schema that DECLARES a dialect is read under that
/// dialect, and `$dynamicRef` (2020-12) and `$recursiveRef` (2019-09) re-apply a subschema to
/// the same instance node exactly as `$ref` does — so a bound that counted only `$ref` would
/// be escaped by a schema that declares a newer dialect.
pub const REFERENCE_KEYWORDS: [&str; 3] = ["$ref", "$dynamicRef", "$recursiveRef"];

/// How deep `document` nests, how many JSON nodes it holds and how many `$ref` keywords it
/// carries — what the bounds on one check are decided from.
///
/// Iterative, and bounded by the document itself: every node is visited once, and the
/// document is one the call that stored it had to hold before this runs.
#[must_use]
pub fn measured(document: &Value) -> DocumentShape {
    let mut pending: Vec<(&Value, usize)> = vec![(document, 1)];
    let mut shape = DocumentShape::default();
    while let Some((value, level)) = pending.pop() {
        shape.nodes += 1;
        shape.depth = shape.depth.max(level);
        match value {
            Value::Object(members) => {
                shape.refs += members
                    .keys()
                    .filter(|key| REFERENCE_KEYWORDS.contains(&key.as_str()))
                    .count();
                pending.extend(members.values().map(|member| (member, level + 1)));
            }
            Value::Array(items) => {
                pending.extend(items.iter().map(|item| (item, level + 1)));
            }
            _ => {}
        }
    }
    shape
}

/// Compile `schema` under `default_draft` and apply it to `instance`.
///
/// Synchronous and owned: the caller decides whether to run this on a blocking thread, so it
/// borrows nothing from the request. `url` is the resource identifier the schema is compiled
/// under, which is the only resource the evaluation resolves ([`NoSchemaResources`]).
#[must_use]
pub fn evaluate(schema: Value, instance: Value, url: String, default_draft: Draft) -> SchemaVerdict {
    let mut compiler = ::boon::Compiler::new();
    // The only schema resource is the document the compilation was handed; see
    // [`NoSchemaResources`].
    compiler.use_loader(Box::new(NoSchemaResources));
    compiler.set_default_draft(default_draft);
    if let Err(unbuildable) = compiler.add_resource(&url, schema) {
        return SchemaVerdict::Unbuildable {
            original: unbuildable.to_string(),
        };
    }
    let mut schemas = ::boon::Schemas::new();
    let compiled = match compiler.compile(&url, &mut schemas) {
        Ok(compiled) => compiled,
        Err(unbuildable) => {
            return SchemaVerdict::Unbuildable {
                original: unbuildable.to_string(),
            }
        }
    };
    match schemas.validate(&instance, compiled) {
        Ok(()) => SchemaVerdict::Compliant,
        Err(failed) => {
            let (finding, node) = violation(&failed, &instance);
            SchemaVerdict::Violation { finding, node }
        }
    }
}

/// The bracketed report a refusal carries a violation as: the finding about the violating
/// node, quoted, and the node itself.
///
/// The form the json-schema validator AWS embeds reports one violation in, which is what the
/// services carrying such a report answer with — each around its own preamble, or alone.
#[must_use]
pub fn violation_report(finding: &str, node: &str) -> String {
    format!("[message: \"{finding}\" - parent node: {node}]")
}

/// The one violation a refusal reports: the finding about the node, and the node itself.
///
/// A schema applied to a document can fail in several places at once and a refusal carries
/// one text, so the report is of the DEEPEST first finding — the keyword that was applied to
/// the most specific node — which is the one that names the member a caller has to change.
/// `instance` is the document the schema was applied to, which is where the VALUE a finding
/// reports comes from: the evaluator reports where it failed, and the report names what was
/// there.
fn violation(failed: &::boon::ValidationError, instance: &Value) -> (String, String) {
    let leaf = deepest(failed);
    let node = leaf.instance_location.to_string();
    let offending = instance_value(instance, &leaf.instance_location);
    let node = if node.is_empty() {
        ROOT_NODE.to_string()
    } else {
        node
    };
    (finding(&leaf.kind, offending), node)
}

/// The value `location` names in `document`, which is the instance value a finding about that
/// node reports; `None` when the location names nothing in it.
///
/// Walked over the location's own tokens rather than over its rendering, so a member whose
/// name carries a JSON-pointer metacharacter resolves to the member it names.
fn instance_value<'v>(
    document: &'v Value,
    location: &::boon::InstanceLocation<'_>,
) -> Option<&'v Value> {
    let mut value = document;
    for token in &location.tokens {
        value = match token {
            ::boon::InstanceToken::Prop(name) => value.get(name.as_ref())?,
            ::boon::InstanceToken::Item(index) => value.get(*index)?,
        };
    }
    Some(value)
}

/// The deepest cause of `failed`: a schema that fails through a reference or a subschema
/// reports the keyword that actually failed under the keyword that led to it.
///
/// Iterative rather than recursive: the depth of the report follows the nesting of the stored
/// schema, so walking it must not grow the stack with it.
fn deepest<'a>(failed: &'a ::boon::ValidationError) -> &'a ::boon::ValidationError<'a, 'a> {
    let mut leaf = failed;
    while let Some(cause) = leaf.causes.first() {
        leaf = cause;
    }
    leaf
}

/// The finding about the violating node, as the json-schema validator AWS embeds reports it:
/// the fixed text of the keyword that failed, then the instance value that failed it and what
/// the keyword required, each rendered as the JSON value it is ([`reported_value`]).
///
/// Three keyword classes have recorded wording — a type mismatch, which names the instance's
/// own primitive type beside the ones the schema allows, an `enum` violation, which names the
/// instance value that was rejected beside the possibilities the schema lists, and a numeric
/// lower bound, which names the bound the schema declares beside the number the document
/// carries. Every other keyword is reported with the evaluator's own finding, which names the
/// keyword that failed and what it wanted — a template invented per keyword here would be
/// wording no validator produced.
fn finding(kind: &::boon::ErrorKind, offending: Option<&Value>) -> String {
    match (kind, offending) {
        (::boon::ErrorKind::Type { got, want }, offending) => format!(
            "instance type ({}) does not match any allowed primitive type (allowed: [{}])",
            instance_type(got, offending),
            want.iter()
                .map(|allowed| reported_value(&Value::String(allowed.to_string())))
                .collect::<Vec<String>>()
                .join(",")
        ),
        // The value the schema's `enum` did not admit, then that `enum`'s own entries: both
        // come from the documents the evaluation ran over, the first from the checked
        // document and the second from the schema.
        (::boon::ErrorKind::Enum { want }, Some(got)) => format!(
            "instance value ({}) not found in enum (possible values: [{}])",
            reported_value(got),
            want.iter()
                .map(reported_value)
                .collect::<Vec<String>>()
                .join(",")
        ),
        // The bound the schema declares, then the number the checked document carries: both
        // are read off the evaluation rather than off either document's text.
        (::boon::ErrorKind::Minimum { got, want }, _) => format!(
            "numeric instance is lower than the required minimum (minimum: {want}, found: \
             {got})"
        ),
        (other, _) => other.to_string(),
    }
}

/// The primitive type a report names the instance by.
///
/// JSON Schema's own type vocabulary draws `integer` apart from `number` — both are primitive
/// types a schema's `type` may name — so a whole number is reported as an `integer`, which is
/// the type a schema names it by, while the evaluator classes every number alike. Every other
/// value is reported by the type the evaluation itself read.
fn instance_type(got: &impl ::std::fmt::Display, offending: Option<&Value>) -> String {
    match offending {
        Some(Value::Number(number)) if number.is_i64() || number.is_u64() => {
            "integer".to_string()
        }
        _ => got.to_string(),
    }
}

/// One JSON value as the embedded validator's report carries it: the value's own JSON text,
/// with its quotes and backslashes ESCAPED, because the report is a document that was quoted
/// once already by the time it reaches the message it travels in.
///
/// So a string value appears in quotes and a number, array or object as the JSON it is — what
/// the report names is the value, not a sentence about it.
fn reported_value(value: &Value) -> String {
    value
        .to_string()
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
}
