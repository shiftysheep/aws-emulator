// SPDX-License-Identifier: CC0-1.0

//! The tools a gateway target configured with an OPENAPI SCHEMA contributes to the gateway's
//! MCP surface, and the request a call of one of them makes at the api that schema describes.
//!
//! # Where the tools come from
//!
//! Such a target carries the schema itself: `targetConfiguration.mcp.openApiSchema` is "the
//! OpenAPI schema for the Model Context Protocol target. This schema defines the API
//! structure of the target" (`smithy_query doc shape=McpTargetConfiguration
//! member=openApiSchema`), carried either as an Amazon S3 object or as an
//! `inlinePayload`, "the inline payload containing the API schema definition"
//! (`smithy_query shape=ApiSchemaConfiguration`).
//!
//! So the tools of such a target are the OPERATIONS THAT DOCUMENT DECLARES, and nothing is
//! invented for them:
//!
//! * one tool per operation of the document — a `paths` entry's operation under one of the
//!   HTTP methods a Path Item declares operations under ([`OPERATION_VERBS`]);
//! * its tool NAME is the `operationId` the document carries for that operation, aggregated
//!   under the name a gateway reports a target's tool as
//!   ([`crate::state::qualified_tool_name`]). An operation the document names no
//!   `operationId` for contributes NO tool: there is no name a caller could call it by, and
//!   one invented here would name a tool the document does not;
//! * its `inputSchema` is the operation's own schema: the `parameters` it declares — the
//!   ones on the operation and the ones the Path Item declares for every operation under it
//!   — each as the schema the document gives it, and the properties of the JSON request body
//!   it declares, each as that body schema declares it. A property is REQUIRED where the
//!   document declares it required: a parameter by its own `required`, a body property by
//!   the body schema's `required` list. A local `$ref` into the document's own components is
//!   followed ([`resolved`]), bounded, so a document that factors its schemas out declares
//!   the same properties as one that writes them inline;
//! * its `description` is the operation's own `description`, else its `summary`, and is
//!   absent for an operation that describes itself with neither, as MCP leaves a tool's
//!   description optional.
//!
//! Nothing of this is stored on the target: the tools are projected from the schema the
//! target CARRIES whenever the gateway is asked, so an update that rewrites the schema is
//! reflected by the next `tools/list`. The projection is a READ and writes nothing.
//!
//! WHERE the document is read from is the configuration's own choice of the two spellings of
//! one api schema definition, and both describe the same api, so a target configured either
//! way advertises the same operations ([`schema_payload`]): an `inlinePayload` carries the
//! document in the request, while the `s3` variant names the OBJECT the document is stored
//! as, whose bytes are fetched from this emulator's own object storage over the one
//! in-process hop every emulated service reaches it through
//! ([`::service_common::s3_object_read`]) — the same store a caller stages the document in,
//! and the same store the create that accepted the target resolved that address against
//! ([`crate::state::unresolved_target_s3_objects`]).
//!
//! It is also BOUNDED, because the document is a caller's: a payload past
//! [`MAX_SCHEMA_BYTES`] is not read at all — an inline one is measured before it is parsed
//! and a stored one is fetched under that same bound, so neither spelling reads more than
//! the other — the YAML spelling's nesting is bounded before any
//! parser sees it ([`MAX_YAML_NESTING`]) and the JSON spelling by the reader's own depth
//! limit, the references one schema is followed through are bounded in number
//! ([`MAX_REF_DEPTH`]) and what following them may add to what this reader holds is spent
//! from one budget per projection ([`MAX_RESOLVED_NODES`]) — so the memory and the time one
//! `tools/list` costs stay linear in the bounded size of the payload, whatever a document
//! refers to. The projection runs with no store guard held.
//!
//! A schema nothing was READ from declares no tool here — a payload written in neither
//! spelling an API schema definition is written in (JSON, and the YAML of which JSON is a
//! subset), one declaring no `paths`, and an Amazon S3 address the object store served
//! nothing from: nothing is known about the operations behind it without reading it, and a
//! tool list invented for it would name operations no target serves.
//!
//! # What a call of one of them does
//!
//! A `tools/call` on such a tool is THE REQUEST THAT OPERATION DESCRIBES, made at the server
//! the document declares ([`invoke`]): the operation's own HTTP method, its path with the
//! call's arguments filling the path template, the query-string and header parameters it
//! declares, and whatever the call carried beside them as the JSON request body.
//!
//! It is made with what the TARGET is configured to authenticate to its endpoint with
//! ([`crate::state::FetchCredential`]), through the one in-process caller every call a
//! gateway makes on a target's behalf goes out by ([`super::role_signed_call`]) — so which
//! requests such a call may make is the called endpoint's own authorization decision, and
//! its refusal is what the tool reports. A target configured with a provider this emulator
//! presents nothing for carries no credential at all, and then the call observes what the
//! endpoint serves to everyone.
//!
//! The destination is NOT the document's value as written: it is reached only when the
//! server addresses an endpoint THIS EMULATOR publishes and serves
//! ([`crate::state::endpoint_this_emulator_serves`]), and then over the in-process
//! transport, which dispatches the request back into this process without opening a socket
//! or resolving a name. Every other address is reported as the endpoint that answered
//! nothing.

use ::std::collections::BTreeMap;

use ::serde_json::{json, Map, Value};
use ::smithy_server_runtime::OperationContext;

use crate::ops::types::ApiSchemaConfiguration;
use crate::state;

use super::rest_api_stage::{encoded, filled_path, text_of, QUERY_VALUE};
use super::role_signed_call::{self, Answer};

/// The HTTP methods a Path Item Object declares operations under: "get, put, post, delete,
/// options, head, patch, trace" (OpenAPI 3 Path Item Object), which is the set of keys of a
/// `paths` entry that are operations rather than metadata (`summary`, `description`,
/// `servers`, `parameters`).
const OPERATION_VERBS: [&str; 8] = [
    "get", "put", "post", "delete", "options", "head", "patch", "trace",
];

/// The media type an operation's JSON request body is declared under, which is the body a
/// tool call carries: a tool's arguments are a JSON object, so the body the gateway composes
/// from them is a JSON document.
const JSON_MEDIA_TYPE: &str = "application/json";

/// The JSON Schema type a tool's `inputSchema` is: an object of the operation's properties.
const OBJECT_SCHEMA_TYPE: &str = "object";

/// The schema a property the document gives none for is advertised as: a parameter declared
/// without a `schema` is a value the request carries as text, which is what a parameter
/// travels as on the wire.
const STRING_SCHEMA_TYPE: &str = "string";

/// How many local `$ref` hops one schema is followed through before it is read as it stands.
///
/// A document may factor a schema out and refer to it from another factored schema; the
/// bound is what keeps a document whose components refer to each other in a cycle from
/// walking forever.
const MAX_REF_DEPTH: usize = 8;

/// How many bytes of a schema payload are READ at all.
///
/// The projection below holds a few copies of what the document declares (the parsed
/// document, and the properties each advertised tool carries), so the memory and the time one
/// `tools/list` costs are linear in the size of the payload this bound admits — and a payload
/// past it is not read at all, rather than read into whatever the transport happened to
/// accept. `InlinePayload` carries no modelled length (`smithy_query shape=InlinePayload`),
/// so this is the bound a reader of it states: an API schema definition that describes an
/// api's operations is a document of kilobytes, and this is far past the largest such
/// document while keeping one request's work small.
const MAX_SCHEMA_BYTES: usize = 2 * 1024 * 1024;

/// How many JSON nodes ONE projection may gain by FOLLOWING local references.
///
/// Following a reference is the one place a document can make this reader hold more than the
/// document itself: every property whose schema is a `$ref` holds a copy of the node that
/// reference lands on, so N properties referring to one large node would hold N copies of it.
/// This is the budget those copies are spent from, across the whole of one target's
/// projection, which caps that gain at a constant whatever a document refers to; a property
/// whose resolved schema does not fit in what is left advertises the reference AS WRITTEN,
/// which is the document's own text and costs nothing to carry.
///
/// A node written inline is not spent from it: inline schemas are parts of the document, so
/// what all of them hold together is the document itself.
const MAX_RESOLVED_NODES: usize = 4096;

/// What one projection has left of [`MAX_RESOLVED_NODES`].
#[derive(Debug)]
struct Expansion {
    remaining: usize,
}

impl Expansion {
    /// A projection's whole budget.
    fn new() -> Self {
        Self {
            remaining: MAX_RESOLVED_NODES,
        }
    }

    /// Whether a resolved schema of `nodes` nodes fits in what is left, spending it when it
    /// does.
    fn admits(&mut self, nodes: usize) -> bool {
        match nodes <= self.remaining {
            true => {
                self.remaining -= nodes;
                true
            }
            false => false,
        }
    }
}

/// How many JSON nodes `node` holds, counted no further than `limit` plus one — so the size
/// of a node a budget cannot afford is decided without walking the whole of it.
fn node_count(node: &Value, limit: usize) -> usize {
    let mut counted = 0usize;
    let mut pending = vec![node];
    while let Some(node) = pending.pop() {
        counted += 1;
        if counted > limit {
            return counted;
        }
        match node {
            Value::Array(items) => pending.extend(items.iter()),
            Value::Object(members) => pending.extend(members.values()),
            _ => {}
        }
    }
    counted
}

/// The prefix a reference INTO THIS DOCUMENT carries: "#" is the document itself, and what
/// follows is the JSON Pointer to the schema inside it (OpenAPI Reference Object, whose
/// `$ref` is a URI reference). A reference to another document names a document this reader
/// does not hold, so it is not followed at all.
const LOCAL_REF_PREFIX: &str = "#";

/// How deeply the YAML spelling of a schema may NEST before it is not read at all, taken as
/// a scan of the text before any parser sees it
/// ([`::service_common::yaml_nesting::nesting_depth_bound`]).
///
/// An OpenAPI document nests a handful of levels — a path, an operation, its request body's
/// content, a media type's schema, that schema's properties and a property's own members —
/// so this is far past any document describing an api, and it is here so a caller's text
/// cannot choose how deep a parse recurses.
const MAX_YAML_NESTING: usize = 64;

/// Where one property of a tool call travels on the request it makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Location {
    /// A segment of the operation's path, filling that path template's own expression.
    Path,
    /// One query-string parameter.
    Query,
    /// One request header.
    Header,
    /// A member of the JSON request body.
    Body,
}

/// One property an operation's schema declares, as the tool advertises it.
#[derive(Debug, Clone)]
struct Property {
    /// The property's name, which is the member of the tool's input the call carries it in.
    name: String,
    /// The schema the document gives it, which is what the tool advertises for it.
    schema: Value,
    /// Whether the document declares it required, which is what the tool's `inputSchema`
    /// requires of a call.
    required: bool,
    /// Where it travels on the request the call makes.
    location: Location,
}

/// One tool an OpenAPI-schema target contributes to its gateway's MCP surface.
#[derive(Debug, Clone)]
pub(super) struct OpenApiTool {
    /// `<targetName>___<operationId>`, the name the gateway reports and a caller calls.
    pub(super) qualified_name: String,
    /// The tool's `description`: the operation's own, for an operation that describes
    /// itself; absent otherwise.
    pub(super) description: Option<String>,
    /// The server the document declares the api at, which is where a call is made.
    server: String,
    /// The operation's own HTTP method, which is the method a call makes.
    verb: String,
    /// The operation's path, as the document declares it — a path template whose
    /// expressions a call's own arguments fill.
    path: String,
    /// The properties the operation's schema declares, in the order they were read: the
    /// parameters first, then the members of its JSON request body.
    properties: Vec<Property>,
    /// What the gateway presents when it reaches this target's api.
    credential: state::FetchCredential,
}

impl OpenApiTool {
    /// The tool's `inputSchema`: one property per declared property, under the schema the
    /// document gives it, and the required ones listed in the order the document declares
    /// them.
    pub(super) fn input_schema(&self) -> Value {
        let mut properties = Map::new();
        for property in &self.properties {
            properties.insert(property.name.clone(), property.schema.clone());
        }
        let required: Vec<&str> = self
            .properties
            .iter()
            .filter(|property| property.required)
            .map(|property| property.name.as_str())
            .collect();
        json!({
            "type": OBJECT_SCHEMA_TYPE,
            "properties": Value::Object(properties),
            "required": required,
        })
    }

    /// The members `arguments` leaves out of the ones this tool's schema REQUIRES, in the
    /// order the schema declares them.
    pub(super) fn missing_required(&self, arguments: &Value) -> Vec<String> {
        let carried = arguments.as_object();
        self.properties
            .iter()
            .filter(|property| property.required)
            .filter(|property| carried.is_none_or(|carried| !carried.contains_key(&property.name)))
            .map(|property| property.name.clone())
            .collect()
    }

    /// The request a call carrying `arguments` makes at the api: the operation's method, its
    /// path with the path template filled, the declared query-string and header parameters,
    /// and every remaining member of the call as the JSON request body.
    pub(super) fn call(&self, arguments: &Value) -> OpenApiCall {
        let carried = arguments.as_object().cloned().unwrap_or_default();
        let mut query: BTreeMap<String, String> = BTreeMap::new();
        let mut headers: BTreeMap<String, String> = BTreeMap::new();
        let mut path_values: BTreeMap<&str, String> = BTreeMap::new();
        let mut body = carried.clone();
        for property in &self.properties {
            let Some(value) = carried.get(&property.name) else {
                continue;
            };
            match property.location {
                // A value that travels on the request LINE is not a member of the body as
                // well: the operation declares where it goes.
                Location::Path => {
                    body.remove(&property.name);
                    path_values.insert(property.name.as_str(), text_of(value));
                }
                Location::Query => {
                    body.remove(&property.name);
                    query.insert(property.name.clone(), text_of(value));
                }
                Location::Header => {
                    body.remove(&property.name);
                    headers.insert(property.name.clone(), text_of(value));
                }
                // A body member stays in the body, under the name the schema declares it.
                Location::Body => {}
            }
        }
        OpenApiCall {
            server: self.server.clone(),
            verb: self.verb.clone(),
            path: filled_path(&self.path, &path_values),
            query,
            headers,
            // An operation the call carried nothing for beside its request-line parameters
            // is reached with no body at all, rather than with an empty object the caller
            // did not send.
            body: match body.is_empty() {
                true => Vec::new(),
                false => Value::Object(body).to_string().into_bytes(),
            },
            credential: self.credential.clone(),
        }
    }
}

/// The ONE request a `tools/call` on an OpenAPI-schema tool makes.
#[derive(Debug, Clone)]
pub(super) struct OpenApiCall {
    /// The server the document declares the api at.
    server: String,
    verb: String,
    /// The operation's path, with every path template expression filled from the call.
    path: String,
    query: BTreeMap<String, String>,
    headers: BTreeMap<String, String>,
    /// The JSON request body, empty for a call that carried nothing beside the parameters
    /// the operation declares.
    body: Vec<u8>,
    /// What the gateway presents when it makes the call.
    credential: state::FetchCredential,
}

/// The tools the target `target_name` contributes, for a target configured with the OpenAPI
/// schema `schema` and reaching its api with `credential`.
///
/// The document is read from wherever `schema` holds it — carried in the configuration, or
/// held as an object of this emulator's own object storage in `region` ([`schema_payload`]) —
/// so the same definition declares the same operations in either spelling.
///
/// Empty for a schema nothing was read from, and for one whose operations name no tool:
/// nothing is listed that a call could not name.
pub(super) async fn projected_tools(
    ctx: &OperationContext<'_>,
    region: &str,
    target_name: &str,
    schema: &ApiSchemaConfiguration,
    credential: &state::FetchCredential,
) -> Vec<OpenApiTool> {
    let Some(payload) = schema_payload(ctx, region, schema).await else {
        return Vec::new();
    };
    tools_from_payload(target_name, &payload, credential)
}

/// The API schema definition the configuration `schema` HOLDS, in whichever of the two
/// spellings of one definition it holds it: the document an `inlinePayload` carries in the
/// request, and the bytes of the object the `s3` variant names, read from this emulator's own
/// object storage over the in-process hop ([`::service_common::s3_object_read::read_object`]),
/// under the same [`MAX_SCHEMA_BYTES`] bound an inline payload is read under.
///
/// `None` when no document was read: an address that names no object at all, and every answer
/// the object store gave other than the object itself — an address it holds nothing at, a read
/// it would not permit, an object past what this reader buffers, or no object store to ask —
/// and bytes that are no text. Nothing is invented for a document nothing was read from.
///
/// The address is read the one way this tree reads an `s3://` URI
/// ([`::service_common::s3_uri::object_address`]), which is the same reading the create that
/// accepted the target resolved it by, so the object a gateway projects from is the object the
/// control plane established was there.
async fn schema_payload(
    ctx: &OperationContext<'_>,
    region: &str,
    schema: &ApiSchemaConfiguration,
) -> Option<String> {
    let stored = match schema {
        ApiSchemaConfiguration::inlinePayload(payload) => return Some(payload.clone()),
        ApiSchemaConfiguration::S3(stored) => stored,
    };
    let (bucket, key) = ::service_common::s3_uri::object_address(stored.uri.as_deref()?)?;
    let read = ::service_common::s3_object_read::read_object(
        ctx.callback(),
        region,
        &bucket,
        &key,
        None,
        MAX_SCHEMA_BYTES,
    )
    .await;
    match read {
        ::service_common::s3_object_read::ObjectRead::Served(bytes) => String::from_utf8(bytes).ok(),
        _ => None,
    }
}

/// The tools the API schema definition `payload` declares for the target `target_name`; see
/// [`projected_tools`], whose reading of a document this is whichever spelling of its location
/// the target carried.
fn tools_from_payload(
    target_name: &str,
    payload: &str,
    credential: &state::FetchCredential,
) -> Vec<OpenApiTool> {
    // The one caller-chosen size on this path, bounded before anything reads it.
    if payload.len() > MAX_SCHEMA_BYTES {
        return Vec::new();
    }
    let Some(document) = document_of(payload) else {
        return Vec::new();
    };
    tools_of(target_name, &document, credential)
}

/// The API schema definition `payload` carries, in either spelling it may be written in: JSON,
/// read by `serde_json`, and YAML, read by the maintained YAML implementation this tree reads
/// a caller's YAML with ([`yaml_document`]).
///
/// `None` for a payload neither reader reads as a document, and for one that is not a document
/// at all — a bare scalar names no api.
fn document_of(payload: &str) -> Option<Value> {
    let document = match ::serde_json::from_str::<Value>(payload) {
        Ok(document) => document,
        // YAML 1.2 is a superset of JSON, so this is reached only for a payload the JSON
        // reader refused — the YAML spelling of the same definition.
        Err(_) => yaml_document(payload)?,
    };
    document.is_object().then_some(document)
}

/// The YAML spelling of a schema payload as the document it describes.
///
/// How deeply the text nests is bounded BEFORE the parse, through the tree's one bound on a
/// caller-supplied YAML document's nesting, so the caller's text cannot choose how deep the
/// parse recurses. A payload carrying several documents names one api by its first, and a node
/// the loader did not read — an alias, which it resolves nothing of, or a node it could not
/// read at all — carries no value.
fn yaml_document(payload: &str) -> Option<Value> {
    if ::service_common::yaml_nesting::nesting_depth_bound(payload, MAX_YAML_NESTING)
        > MAX_YAML_NESTING
    {
        return None;
    }
    let documents = ::yaml_rust2::YamlLoader::load_from_str(payload).ok()?;
    Some(json_node(documents.first()?))
}

/// One YAML node as the JSON value it carries, the way every other reader of a caller's YAML
/// document in this tree carries one over: a mapping key that is not a scalar names no member,
/// so that entry is passed over, and a node the parser did not read carries no value at all.
fn json_node(node: &::yaml_rust2::Yaml) -> Value {
    match node {
        ::yaml_rust2::Yaml::Integer(number) => Value::from(*number),
        ::yaml_rust2::Yaml::Boolean(flag) => Value::from(*flag),
        ::yaml_rust2::Yaml::Real(_) => node
            .as_f64()
            .and_then(::serde_json::Number::from_f64)
            .map_or_else(
                || Value::String(node.as_str().unwrap_or_default().to_string()),
                Value::Number,
            ),
        ::yaml_rust2::Yaml::String(text) => Value::String(text.clone()),
        ::yaml_rust2::Yaml::Array(items) => Value::Array(items.iter().map(json_node).collect()),
        ::yaml_rust2::Yaml::Hash(entries) => Value::Object(
            entries
                .iter()
                .filter_map(|(key, held)| {
                    Some((key.as_str()?.to_string(), json_node(held)))
                })
                .collect(),
        ),
        _ => Value::Null,
    }
}

/// The tools `document` declares for the target `target_name`; see [`projected_tools`].
fn tools_of(
    target_name: &str,
    document: &Value,
    credential: &state::FetchCredential,
) -> Vec<OpenApiTool> {
    let server = declared_server(document);
    let Some(paths) = document.get("paths").and_then(Value::as_object) else {
        return Vec::new();
    };
    // What the whole of this projection may gain by following the document's own references.
    let mut expansion = Expansion::new();
    let mut tools = Vec::new();
    for (path, item) in paths {
        let Some(item) = item.as_object() else {
            continue;
        };
        for verb in OPERATION_VERBS {
            let Some(operation) = item.get(verb).and_then(Value::as_object) else {
                continue;
            };
            // The one thing an operation has to carry to be a tool at all: the name a
            // caller calls it by.
            let Some(operation_id) = operation
                .get("operationId")
                .and_then(Value::as_str)
                .filter(|name| !name.is_empty())
            else {
                continue;
            };
            // An `operationId` is unique across a document ("the id MUST be unique among all
            // operations described in the API", OpenAPI 3 Operation Object), so the first
            // operation to claim a name keeps it: a document repeating one would otherwise
            // advertise two tools under one name, of which a call could reach only one.
            let qualified_name = state::qualified_tool_name(target_name, operation_id);
            if tools
                .iter()
                .any(|held: &OpenApiTool| held.qualified_name == qualified_name)
            {
                continue;
            }
            tools.push(OpenApiTool {
                qualified_name,
                description: described(operation),
                server: server.clone(),
                // The method a request is made with is the method the operation stands
                // under, which the wire spells in upper case.
                verb: verb.to_ascii_uppercase(),
                path: path.clone(),
                properties: declared_properties(document, item, operation, &mut expansion),
                credential: credential.clone(),
            });
        }
    }
    tools
}

/// The server the document declares the api at: the first entry of its `servers` list, whose
/// `url` is "a URL to the target host" (OpenAPI 3 Server Object).
///
/// Empty for a document that declares none, which names no address a call could be made at.
fn declared_server(document: &Value) -> String {
    document
        .get("servers")
        .and_then(Value::as_array)
        .and_then(|servers| servers.first())
        .and_then(|server| server.get("url"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// How an operation describes itself: its own `description`, else its `summary`, and `None`
/// for an operation that carries neither.
fn described(operation: &Map<String, Value>) -> Option<String> {
    ["description", "summary"]
        .into_iter()
        .filter_map(|member| operation.get(member).and_then(Value::as_str))
        .find(|text| !text.is_empty())
        .map(ToString::to_string)
}

/// Every property an operation's schema declares: the parameters the Path Item declares for
/// every operation under it, the parameters the operation declares itself, then the members
/// of its JSON request body.
///
/// A parameter the operation declares again is the operation's own: "a unique parameter is
/// defined by a combination of a name and location", and an operation-level parameter
/// "overrides" the Path Item's for that name and location (OpenAPI 3 Path Item Object).
fn declared_properties(
    document: &Value,
    item: &Map<String, Value>,
    operation: &Map<String, Value>,
    expansion: &mut Expansion,
) -> Vec<Property> {
    let mut properties: Vec<Property> = Vec::new();
    for source in [item, operation] {
        for declared in source.get("parameters").and_then(Value::as_array).into_iter().flatten() {
            let Some(parameter) = parameter_property(document, declared, expansion) else {
                continue;
            };
            match properties
                .iter_mut()
                .find(|held| held.name == parameter.name && held.location == parameter.location)
            {
                Some(held) => *held = parameter,
                None => properties.push(parameter),
            }
        }
    }
    properties.extend(body_properties(document, operation, expansion));
    properties
}

/// One parameter of an operation as the property a tool advertises for it, and `None` for a
/// parameter that names nothing, or that travels somewhere this request cannot carry it.
///
/// A Parameter Object is `name` + `in` + `required` + `schema` (OpenAPI 3), and `in` is
/// "path", "query", "header" or "cookie". A path parameter "MUST" be required, and is
/// advertised as required whatever the document says, because the path template cannot be
/// filled without it.
fn parameter_property(
    document: &Value,
    declared: &Value,
    expansion: &mut Expansion,
) -> Option<Property> {
    let declared = affordable(document, declared, expansion);
    let name = declared.get("name").and_then(Value::as_str)?;
    if name.is_empty() {
        return None;
    }
    let location = match declared.get("in").and_then(Value::as_str)? {
        "path" => Location::Path,
        "query" => Location::Query,
        "header" => Location::Header,
        // A cookie parameter travels on a cookie this gateway composes nothing of, so it is
        // not advertised: a tool advertising it would take a value the call could not carry.
        _ => return None,
    };
    let required = location == Location::Path
        || declared
            .get("required")
            .and_then(Value::as_bool)
            .unwrap_or(false);
    Some(Property {
        name: name.to_string(),
        schema: property_schema(document, declared.get("schema"), expansion),
        required,
        location,
    })
}

/// The members of an operation's JSON request body, each as the body schema declares it.
///
/// A Request Body Object carries its schema per media type (`content`), so the schema read
/// is the JSON one the gateway composes a body under ([`JSON_MEDIA_TYPE`]), else the single
/// media type the body declares when it declares only one — a body declared as one document
/// under another media type still describes the same members. A body whose schema is not an
/// object declares no member to name: its value is not a set of properties a tool's
/// arguments could carry.
fn body_properties(
    document: &Value,
    operation: &Map<String, Value>,
    expansion: &mut Expansion,
) -> Vec<Property> {
    let body = match operation.get("requestBody") {
        Some(body) => affordable(document, body, expansion),
        None => return Vec::new(),
    };
    let Some(content) = body.get("content").and_then(Value::as_object) else {
        return Vec::new();
    };
    let media = content
        .get(JSON_MEDIA_TYPE)
        .or_else(|| (content.len() == 1).then(|| content.values().next()).flatten());
    let Some(schema) = media.and_then(|media| media.get("schema")) else {
        return Vec::new();
    };
    let schema = affordable(document, schema, expansion);
    let Some(declared) = schema.get("properties").and_then(Value::as_object) else {
        return Vec::new();
    };
    let required: Vec<&str> = schema
        .get("required")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    declared
        .iter()
        .map(|(name, member)| Property {
            name: name.clone(),
            schema: property_schema(document, Some(member), expansion),
            required: required.contains(&name.as_str()),
            location: Location::Body,
        })
        .collect()
}

/// The schema a tool advertises for one property: the one the document gives it, with its
/// local references followed where this projection can still afford to carry what they name
/// ([`affordable`]), and the type a value carried as text has for a property the document
/// gives no schema at all.
fn property_schema(
    document: &Value,
    declared: Option<&Value>,
    expansion: &mut Expansion,
) -> Value {
    let Some(declared) = declared else {
        return json!({"type": STRING_SCHEMA_TYPE});
    };
    affordable(document, declared, expansion).clone()
}

/// The node `node`'s local reference names, where what it names still fits in what this
/// projection has left to carry ([`Expansion`]), and `node` AS WRITTEN otherwise.
///
/// This is the ONE place a reference is followed, so every copy a document's references could
/// make this reader hold is spent from the one budget: a document cannot make it hold more
/// than that budget however many of its properties, parameters and bodies refer to one node.
/// A node that is not a reference is itself, and costs nothing — it is part of the document
/// rather than a copy of another part of it.
fn affordable<'a>(document: &'a Value, node: &'a Value, expansion: &mut Expansion) -> &'a Value {
    let resolved = resolved(document, node);
    if ::std::ptr::eq(resolved, node) {
        return node;
    }
    match expansion.admits(node_count(resolved, expansion.remaining)) {
        true => resolved,
        false => node,
    }
}

/// `node` with its local `$ref` followed to the schema it names INSIDE `document`, bounded
/// by [`MAX_REF_DEPTH`].
///
/// A node that is not a reference is itself. A reference to another document, one to a pointer
/// this document holds nothing at, and one naming the DOCUMENT ITSELF (`#`, the empty JSON
/// Pointer — a whole api definition is not a schema of one property) are left as written:
/// nothing here invents the schema such a reference names.
fn resolved<'a>(document: &'a Value, node: &'a Value) -> &'a Value {
    let mut node = node;
    for _ in 0..MAX_REF_DEPTH {
        let Some(reference) = node.get("$ref").and_then(Value::as_str) else {
            return node;
        };
        let Some(pointer) = reference
            .strip_prefix(LOCAL_REF_PREFIX)
            .filter(|pointer| !pointer.is_empty())
        else {
            return node;
        };
        let Some(target) = document.pointer(pointer) else {
            return node;
        };
        node = target;
    }
    node
}

/// Make the request `call` describes at the api the document declares, and report what
/// answered.
pub(super) async fn invoke<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    call: &OpenApiCall,
    interceptor_headers: &::serde_json::Map<String, ::serde_json::Value>,
) -> Answer {
    let Some(url) = request_url(call) else {
        return Answer::Unreached(
            "the target's schema declares no server this emulator serves".to_string(),
        );
    };
    let mut builder = ::http::Request::builder()
        .method(call.verb.as_str())
        .uri(&url);
    for (name, value) in &call.headers {
        builder = builder.header(name, value);
    }
    if !call.body.is_empty() {
        builder = builder.header(::http::header::CONTENT_TYPE, JSON_MEDIA_TYPE);
    }
    // Last, so a header a REQUEST interceptor set on the transformed gateway request is what
    // the target observes for that field — the one reading of that hand-over, shared by every
    // target a gateway reaches over a request
    // ([`super::interceptors::set_interceptor_headers`]).
    builder = super::interceptors::set_interceptor_headers(builder, interceptor_headers);
    let request = match builder.body(call.body.clone()) {
        Ok(request) => request,
        Err(error) => {
            return Answer::Unreached(format!("the call does not render a request ({error})"))
        }
    };
    // Made with what the TARGET is configured to authenticate to its endpoint with, through
    // the one in-process caller every target shape's call goes out by: the called endpoint's
    // own authorization decides the call.
    match call.credential.sigv4_scope_at(engine, &url) {
        Some((signing_name, region)) => {
            role_signed_call::send(
                engine,
                ctx,
                &signing_name,
                &region,
                &call.credential.gateway_role_arn,
                request,
                role_signed_call::CALL_TIMEOUT,
            )
            .await
        }
        None => role_signed_call::send_unsigned(ctx, request, role_signed_call::CALL_TIMEOUT).await,
    }
}

/// WHERE one call goes: the server the document declares, the operation's path under it, and
/// the query the call carries.
///
/// `None` when that server is not an endpoint this emulator publishes and serves, which is
/// the one destination check every call a gateway makes on a target's behalf is held to
/// ([`crate::state::endpoint_this_emulator_serves`]): the address is rebuilt from the parsed
/// parts, so what is reached is the address that reading resolved and not the text around
/// it.
fn request_url(call: &OpenApiCall) -> Option<String> {
    let served = state::endpoint_this_emulator_serves(&call.server)?;
    let uri = served.parse::<::http::Uri>().ok()?;
    let authority = uri.authority()?.as_str();
    // The server's own path with no trailing separator, so the operation's path follows it
    // as one path rather than as two.
    let base = uri.path().trim_end_matches('/');
    let mut url = format!("https://{authority}{base}{}", call.path);
    if !call.query.is_empty() {
        let pairs: Vec<String> = call
            .query
            .iter()
            .map(|(name, value)| {
                format!(
                    "{}={}",
                    encoded(name, QUERY_VALUE),
                    encoded(value, QUERY_VALUE)
                )
            })
            .collect();
        url.push('?');
        url.push_str(&pairs.join("&"));
    }
    Some(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A credential presenting nothing, for the rows that only read what a document
    /// declares.
    fn credential() -> state::FetchCredential {
        state::FetchCredential {
            gateway_role_arn: String::new(),
            gateway_region: "us-west-2".to_string(),
            configurations: Vec::new(),
        }
    }

    /// The tools `payload` declares for the target `target_name`.
    fn tools(target_name: &str, payload: &Value) -> Vec<OpenApiTool> {
        tools_from_payload(target_name, &payload.to_string(), &credential())
    }

    /// The property names a tool advertises, sorted, so a row states a SET of properties
    /// rather than the order one document happens to write them in.
    fn advertised(tool: &OpenApiTool) -> Vec<String> {
        let mut names: Vec<String> = tool
            .input_schema()
            .get("properties")
            .and_then(Value::as_object)
            .map(|properties| properties.keys().cloned().collect())
            .unwrap_or_default();
        names.sort();
        names
    }

    /// RULE: a target carrying an OpenAPI document advertises one tool per operation that
    /// document declares an `operationId` for, named `<targetName>___<operationId>`, and
    /// nothing for an operation that names none.
    ///
    /// The rows span what the rule generalises over: how many operations one document
    /// declares, which HTTP methods they stand under, several paths, and an operation
    /// carrying no `operationId`.
    #[test]
    fn every_operation_the_document_names_is_advertised_under_its_operation_id() {
        /// One row: the case, the document, and the qualified names it must advertise.
        type NameRow = (&'static str, Value, Vec<&'static str>);
        let rows: Vec<NameRow> = vec![
            (
                "one post operation",
                json!({"paths": {"/visits": {"post": {"operationId": "logVisit"}}}}),
                vec!["visits___logVisit"],
            ),
            (
                "two methods on one path",
                json!({"paths": {"/items": {
                    "get": {"operationId": "listItems"},
                    "delete": {"operationId": "dropItems"}
                }}}),
                vec!["visits___dropItems", "visits___listItems"],
            ),
            (
                "two paths",
                json!({"paths": {
                    "/a": {"put": {"operationId": "putA"}},
                    "/b": {"patch": {"operationId": "patchB"}}
                }}),
                vec!["visits___putA", "visits___patchB"],
            ),
            (
                "an operation naming no operationId",
                json!({"paths": {"/anonymous": {"get": {"summary": "unnamed"}}}}),
                vec![],
            ),
            (
                // "The id MUST be unique among all operations described in the API"
                // (OpenAPI 3 Operation Object), so one name names one tool.
                "one operationId repeated on two paths",
                json!({"paths": {
                    "/a": {"get": {"operationId": "readIt"}},
                    "/b": {"get": {"operationId": "readIt"}}
                }}),
                vec!["visits___readIt"],
            ),
            (
                "a document declaring no paths at all",
                json!({"openapi": "3.0.0", "info": {"title": "none", "version": "1"}}),
                vec![],
            ),
        ];
        for (case, document, expected) in rows {
            let mut names: Vec<String> = tools("visits", &document)
                .iter()
                .map(|tool| tool.qualified_name.clone())
                .collect();
            names.sort();
            let mut expected: Vec<String> = expected.iter().map(ToString::to_string).collect();
            expected.sort();
            assert_eq!(
                names, expected,
                "case {case:?}: expected {expected:?}, got {names:?}"
            );
        }
    }

    /// RULE: a tool's `inputSchema` advertises exactly the properties its operation's schema
    /// declares — the parameters, and the members of its JSON request body — each required
    /// where the document declares it required.
    ///
    /// The rows span what the rule generalises over: a body-only operation, a
    /// parameters-only one, both together, a body schema factored out behind a local `$ref`,
    /// and a Path-Item-level parameter that applies to the operation under it.
    #[test]
    fn a_tools_input_schema_is_the_operations_own_schema() {
        /// One row: the case, the document, the properties advertised, and the required
        /// ones.
        type SchemaRow = (&'static str, Value, Vec<&'static str>, Vec<&'static str>);
        let rows: Vec<SchemaRow> = vec![
            (
                "an inline request body",
                json!({"paths": {"/visits": {"post": {
                    "operationId": "logVisit",
                    "requestBody": {"content": {"application/json": {"schema": {
                        "type": "object",
                        "properties": {"visitor_note": {"type": "string"}},
                        "required": ["visitor_note"]
                    }}}}
                }}}}),
                vec!["visitor_note"],
                vec!["visitor_note"],
            ),
            (
                "parameters only",
                json!({"paths": {"/visits/{visitId}": {"get": {
                    "operationId": "getVisit",
                    "parameters": [
                        {"name": "visitId", "in": "path", "schema": {"type": "string"}},
                        {"name": "verbose", "in": "query", "schema": {"type": "boolean"}}
                    ]
                }}}}),
                vec!["verbose", "visitId"],
                vec!["visitId"],
            ),
            (
                "parameters and a body together",
                json!({"paths": {"/visits/{visitId}": {"put": {
                    "operationId": "amendVisit",
                    "parameters": [{"name": "visitId", "in": "path"}],
                    "requestBody": {"content": {"application/json": {"schema": {
                        "type": "object",
                        "properties": {"visitor_note": {"type": "string"}}
                    }}}}
                }}}}),
                vec!["visitId", "visitor_note"],
                vec!["visitId"],
            ),
            (
                "a body schema behind a local reference",
                json!({
                    "paths": {"/visits": {"post": {
                        "operationId": "logVisit",
                        "requestBody": {"content": {"application/json": {
                            "schema": {"$ref": "#/components/schemas/Visit"}
                        }}}
                    }}},
                    "components": {"schemas": {"Visit": {
                        "type": "object",
                        "properties": {"visitor_note": {"type": "string"}},
                        "required": ["visitor_note"]
                    }}}
                }),
                vec!["visitor_note"],
                vec!["visitor_note"],
            ),
            (
                "a parameter the path item declares for every operation under it",
                json!({"paths": {"/visits/{visitId}": {
                    "parameters": [{"name": "visitId", "in": "path"}],
                    "delete": {"operationId": "dropVisit"}
                }}}),
                vec!["visitId"],
                vec!["visitId"],
            ),
        ];
        for (case, document, properties, required) in rows {
            let tools = tools("visits", &document);
            assert_eq!(
                tools.len(),
                1,
                "case {case:?}: expected one tool, got {:?}",
                tools.len()
            );
            let advertised = advertised(&tools[0]);
            let mut properties: Vec<String> = properties.iter().map(ToString::to_string).collect();
            properties.sort();
            assert_eq!(
                advertised, properties,
                "case {case:?}: expected properties {properties:?}, got {advertised:?}"
            );
            let schema = tools[0].input_schema();
            let actual: Vec<String> = schema
                .get("required")
                .and_then(Value::as_array)
                .map(|names| {
                    names
                        .iter()
                        .filter_map(Value::as_str)
                        .map(ToString::to_string)
                        .collect()
                })
                .unwrap_or_default();
            assert_eq!(
                actual, required,
                "case {case:?}: expected required {required:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the request a call makes is the one its operation describes — its method, its
    /// path with the call's own path parameters filling the template, its declared
    /// query-string parameters, and every remaining member as the JSON request body.
    #[test]
    fn a_call_is_the_request_the_operation_describes() {
        let document = json!({
            "servers": [{"url": "https://lambda.us-west-2.amazonaws.com/visits"}],
            "paths": {"/visits/{visitId}": {"post": {
                "operationId": "logVisit",
                "parameters": [
                    {"name": "visitId", "in": "path"},
                    {"name": "verbose", "in": "query"},
                    {"name": "x-trace", "in": "header"}
                ],
                "requestBody": {"content": {"application/json": {"schema": {
                    "type": "object",
                    "properties": {"visitor_note": {"type": "string"}}
                }}}}
            }}}
        });
        let tools = tools("visits", &document);
        assert_eq!(tools.len(), 1, "expected one tool, got {}", tools.len());
        let call = tools[0].call(&json!({
            "visitId": "v-1",
            "verbose": true,
            "x-trace": "abc",
            "visitor_note": "hello"
        }));
        assert_eq!(call.verb, "POST", "expected POST, got {:?}", call.verb);
        assert_eq!(
            call.path, "/visits/v-1",
            "expected the filled path, got {:?}",
            call.path
        );
        assert_eq!(
            call.query.get("verbose").map(String::as_str),
            Some("true"),
            "expected the query parameter, got {:?}",
            call.query
        );
        assert_eq!(
            call.headers.get("x-trace").map(String::as_str),
            Some("abc"),
            "expected the header parameter, got {:?}",
            call.headers
        );
        assert_eq!(
            String::from_utf8_lossy(&call.body),
            json!({"visitor_note": "hello"}).to_string(),
            "expected only the body member in the body, got {:?}",
            String::from_utf8_lossy(&call.body)
        );
        let url = request_url(&call);
        assert_eq!(
            url.as_deref(),
            Some("https://lambda.us-west-2.amazonaws.com/visits/visits/v-1?verbose=true"),
            "expected the request at the declared server, got {url:?}"
        );
    }

    /// RULE: a document this reader cannot read declares no tool at all — nothing is invented
    /// for a schema nothing was read from, whichever spelling of its location the target
    /// carried.
    #[test]
    fn a_schema_that_was_not_read_declares_no_tool() {
        /// One row: the case and the payload under test.
        type UnreadRow = (&'static str, String);
        let rows: Vec<UnreadRow> = vec![
            (
                "a payload written in neither spelling of a document",
                "paths: [unclosed".to_string(),
            ),
            ("an empty payload", String::new()),
            (
                "a payload that is a JSON scalar",
                "\"a schema\"".to_string(),
            ),
            (
                "a payload that is a JSON array",
                "[{\"paths\": {}}]".to_string(),
            ),
            (
                "a document declaring no paths at all",
                json!({"openapi": "3.0.0", "info": {"title": "visits"}}).to_string(),
            ),
        ];
        for (case, payload) in rows {
            let projected = tools_from_payload("visits", &payload, &credential());
            assert!(
                projected.is_empty(),
                "case {case:?}: expected no tool, got {:?}",
                projected
                    .iter()
                    .map(|tool| tool.qualified_name.clone())
                    .collect::<Vec<_>>()
            );
        }
    }

    /// RULE: the YAML spelling of an API schema definition declares the same operations as the
    /// JSON spelling of the same document — the two are one definition written two ways.
    #[test]
    fn the_yaml_spelling_of_a_document_declares_the_same_operations() {
        let yaml = "\
openapi: 3.0.0
info:
  title: visit ledger
  version: '1.0.0'
servers:
  - url: https://lambda.us-west-2.amazonaws.com/visits
paths:
  /visits:
    post:
      operationId: logVisit
      description: log a visit
      requestBody:
        content:
          application/json:
            schema:
              type: object
              properties:
                visitor_note:
                  type: string
              required:
                - visitor_note
";
        let projected = tools_from_payload("visits", yaml, &credential());
        assert_eq!(
            projected.len(),
            1,
            "expected one tool, got {:?}",
            projected
                .iter()
                .map(|tool| tool.qualified_name.clone())
                .collect::<Vec<_>>()
        );
        assert_eq!(
            projected[0].qualified_name, "visits___logVisit",
            "expected the qualified name, got {:?}",
            projected[0].qualified_name
        );
        assert_eq!(
            projected[0].description.as_deref(),
            Some("log a visit"),
            "expected the operation's own description, got {:?}",
            projected[0].description
        );
        let advertised = advertised(&projected[0]);
        assert_eq!(
            advertised,
            vec!["visitor_note".to_string()],
            "expected the body's property, got {advertised:?}"
        );
        let url = request_url(&projected[0].call(&json!({"visitor_note": "hello"})));
        assert_eq!(
            url.as_deref(),
            Some("https://lambda.us-west-2.amazonaws.com/visits/visits"),
            "expected the request at the declared server, got {url:?}"
        );
    }

    /// RULE: what a projection may hold is BOUNDED whatever the document refers to — the
    /// reference a property's schema names is followed only while the projection can still
    /// afford to carry what it names, and a reference naming the document itself is never
    /// followed at all, so no document makes this reader hold a copy of itself per property.
    ///
    /// The rows span what the rule generalises over: a reference to the document itself, a
    /// reference to a node past what one projection may carry, a reference the projection can
    /// afford, and a reference the document holds nothing at.
    #[test]
    fn what_following_a_reference_may_add_is_bounded() {
        /// One row: the case, the `$ref` a property's schema is written as, the node the
        /// document holds under `components`, and whether that reference is followed.
        type RefRow = (&'static str, &'static str, Value, bool);
        /// A `components` entry far larger than one projection may carry: an object of
        /// `MAX_RESOLVED_NODES` members, so following it once would already spend the whole
        /// budget and following it per property would multiply it.
        fn oversized() -> Value {
            let mut members = Map::new();
            for index in 0..MAX_RESOLVED_NODES {
                members.insert(format!("member{index}"), json!({"type": "string"}));
            }
            json!({"type": "object", "properties": Value::Object(members)})
        }
        let rows: Vec<RefRow> = vec![
            (
                "a reference naming the document itself",
                "#",
                json!({"type": "string"}),
                false,
            ),
            (
                "a reference to a node past what one projection may carry",
                "#/components/schemas/Held",
                oversized(),
                false,
            ),
            (
                "a reference the projection can afford",
                "#/components/schemas/Held",
                json!({"type": "integer", "description": "a held schema"}),
                true,
            ),
            (
                "a reference the document holds nothing at",
                "#/components/schemas/Absent",
                json!({"type": "string"}),
                false,
            ),
        ];
        for (case, reference, held, followed) in rows {
            let document = json!({
                "paths": {"/visits": {"post": {
                    "operationId": "logVisit",
                    "requestBody": {"content": {"application/json": {"schema": {
                        "type": "object",
                        "properties": {"visitor_note": {"$ref": reference}}
                    }}}}
                }}},
                "components": {"schemas": {"Held": held}}
            });
            let tools = tools("visits", &document);
            assert_eq!(tools.len(), 1, "case {case:?}: expected one tool");
            let schema = tools[0]
                .input_schema()
                .pointer("/properties/visitor_note")
                .cloned()
                .unwrap_or(Value::Null);
            let reads_as_written = schema.get("$ref").and_then(Value::as_str) == Some(reference);
            assert_eq!(
                !reads_as_written,
                followed,
                "case {case:?}: expected followed={followed}, got {schema}"
            );
        }
    }

    /// RULE: a payload past the bound on how much of a schema is read declares no tool at all
    /// — the caller's document is read under a stated size, not under whatever the transport
    /// accepted.
    #[test]
    fn a_payload_past_the_read_bound_declares_no_tool() {
        let document = json!({"paths": {"/visits": {"post": {
            "operationId": "logVisit",
            "description": "x".repeat(MAX_SCHEMA_BYTES)
        }}}});
        let payload = document.to_string();
        assert!(
            payload.len() > MAX_SCHEMA_BYTES,
            "the case needs a payload past the bound, got {} bytes",
            payload.len()
        );
        let projected = tools_from_payload("visits", &payload, &credential());
        assert!(
            projected.is_empty(),
            "expected no tool for a payload past the read bound, got {:?}",
            projected
                .iter()
                .map(|tool| tool.qualified_name.clone())
                .collect::<Vec<_>>()
        );
    }

    /// RULE: a call is made only at a server this emulator publishes and serves; every other
    /// address is reached by nothing.
    #[test]
    fn only_a_server_this_emulator_serves_is_reached() {
        // (case, the server the document declares, whether a call is made at it)
        //
        // The rows differ along what the rule generalises over: an AWS host this emulator
        // answers for, an address on a socket of this process, a host on the developer's
        // network, a scheme the member does not admit, and a document declaring no server.
        let rows: Vec<(&str, &str, bool)> = vec![
            ("an AWS endpoint host", "https://lambda.us-west-2.amazonaws.com/fn", true),
            ("a socket of this process", "https://127.0.0.1:9297/_aws/plane", true),
            ("a host on the network", "https://internal.example.com/api", false),
            ("a scheme the member does not admit", "http://127.0.0.1:9297/api", false),
            ("no server at all", "", false),
        ];
        for (case, server, reachable) in rows {
            let mut document = json!({"paths": {"/visits": {"get": {"operationId": "listVisits"}}}});
            if !server.is_empty() {
                document["servers"] = json!([{"url": server}]);
            }
            let tools = tools("visits", &document);
            assert_eq!(tools.len(), 1, "case {case:?}: expected one tool");
            let call = tools[0].call(&json!({}));
            let url = request_url(&call);
            assert_eq!(
                url.is_some(),
                reachable,
                "case {case:?}: expected reachable={reachable}, got {url:?}"
            );
        }
    }
}
