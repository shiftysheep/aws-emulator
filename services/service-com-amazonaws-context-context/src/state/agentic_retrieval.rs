// SPDX-License-Identifier: CC0-1.0

//! The agentic retrieval an agent context answers a natural-language question with.
//!
//! An agent context holds no second copy of its graph: the entities it carries ARE the
//! items its applied change sets wrote — the ones a `CreateChangeSet` call proposed and
//! the ones a connected data source's sync published — so this module folds those writes
//! into the entities they leave behind, ranks them against the question, and composes the
//! answer the retrieval reports from the entities it found. `AgenticRetrieveStream` serves
//! that answer as an event stream; anything else that retrieves from an agent context
//! reads the same fold, so two reads of one agent context cannot disagree about what it
//! holds.
//!
//! NO LANGUAGE MODEL RUNS IN THIS EMULATOR. The answer is therefore composed from the
//! entities the retrieval found, led by a sentence saying so, and every passage of it is
//! cited to the entity it was quoted from — so a client can tell a quoted passage from a
//! sentence a model would have written, and nothing in it is text no stored entity
//! carries.

use std::collections::{BTreeMap, HashMap};

use super::*;
use crate::ops::types::{
    AnyValue, ChangeSetOperation, Citation, EdgeIdentifier, Entity, Message, Reference,
    RetrievedContext, RetrievedContextContent,
};

/// `RetrievedContextEntityType`: "The result is a node."
pub const ENTITY_TYPE_NODE: &str = "NODE";

/// `RetrievedContextEntityType`: "The result is an edge."
pub const ENTITY_TYPE_EDGE: &str = "EDGE";

/// `MessageRole`'s value for the turn a retrieval is run for: the question the caller asked
/// (`smithy_query(query="shape", shape="MessageRole")` -> USER, ASSISTANT).
pub const MESSAGE_ROLE_USER: &str = "USER";

/// The `properties` keys a node's IDENTITY is read from, after the one its own node type
/// names ([`node_id_property`]), in precedence order.
///
/// `PutOperation.properties` says AWS Context records "a name under `nodeName`, `name`,
/// `title` or `displayName`" — so those are what a node is CALLED. A `canonicalName` comes
/// ahead of them: a canonical name is a node's settled identity, while a display name is
/// merely what it is shown as, so a node recording both is identified by the canonical one.
const NODE_IDENTITY_KEYS: &[&str] = &[
    CANONICAL_NAME_PROPERTY,
    NODE_NAME_PROPERTY,
    "name",
    "title",
    "displayName",
];

/// The `properties` key carrying a node's canonical name: its settled identity where the
/// node records no id of its own type.
const CANONICAL_NAME_PROPERTY: &str = "canonicalName";

/// What the `properties` key naming a node's own id ends with
/// ([`node_id_property`]).
const ID_PROPERTY_SUFFIX: &str = "Id";

/// The `properties` keys an entity's human-readable SUMMARY is read from.
///
/// `RetrievedContext.summary` is "Human-readable description or summary of the entity",
/// which is what a property under either of these names carries; an entity that records
/// neither is summarised by what it IS instead ([`entity_summary`]).
const SUMMARY_KEYS: &[&str] = &["summary", "description"];

/// The MIME type an entity's retrieved text is reported under: the text the entity's own
/// properties carry, exactly as the write recorded it.
pub const RETRIEVED_TEXT_MIME_TYPE: &str = "text/plain";

/// How many entities one retrieval reports: `RetrievedContextList`'s own
/// `@length(max: 1000)`.
pub const MAX_RETRIEVED_CONTEXT: usize = 1_000;

/// How many characters of an entity's summary travel: `EntitySummary`'s own
/// `@length(max: 1024)`.
const MAX_ENTITY_SUMMARY_CHARS: usize = 1_024;

/// How many characters of an entity's retrieved text travel.
///
/// `RetrievedTextContent` declares no bound, so this is the emulator's OWN ceiling: it is
/// what keeps one answer — which quotes every passage the retrieval found — bounded by the
/// retrieval's page size rather than by how much text a caller wrote onto one entity.
const MAX_ENTITY_TEXT_CHARS: usize = 4_096;

/// How many characters of a node's ID travel: `GenericNodeId`'s own `@length(max: 2048)`.
const MAX_NODE_ID_CHARS: usize = 2_048;

/// How many properties an entity is reported with: `Metadata`'s own `@length(max: 50)`.
const MAX_REPORTED_PROPERTIES: usize = 50;

/// How many entities of one agent context's graph a retrieval reads.
///
/// The emulator's OWN ceiling, like the other guards of this store: the graph is folded from
/// every item of every applied change set, and a caller that loops on `CreateChangeSet` can
/// make that arbitrarily large, so this is what bounds the work and the memory one retrieval
/// costs. Set far above any graph an emulator serves, and above the items one change set may
/// carry, so no ordinary agent context reaches it.
const MAX_GRAPH_ENTITIES_READ: usize = 20_000;

/// How many of a question's distinct terms one retrieval matches.
///
/// The emulator's OWN ceiling, for the same reason: a question is caller text of up to the
/// 35,000 characters `MessageContent` admits, and every term it names is matched against
/// every entity read, so the two ceilings together are what bound the comparisons one request
/// asks for. Set far above the terms any question a caller really asks names.
const MAX_QUESTION_TERMS: usize = 64;

/// The `properties` key prefixes AWS Context does not report as an entity's properties.
///
/// `PutOperation.properties`: "AWS Context doesn't list stored keys that aren't customer
/// content (`aws:*`, `~*`, and an edge's identity keys)" — the same rule a read of a change
/// set's own items follows, so the keys a caller reads back on a retrieved entity are the
/// keys it reads back on the item that wrote it.
const NON_CUSTOMER_KEY_PREFIXES: &[&str] = &[AWS_TAG_KEY_PREFIX, "~"];

/// One entity of an agent context's graph, as its applied change sets left it.
#[derive(Debug, Clone)]
pub struct GraphEntity {
    /// `RetrievedContextEntityType`: whether this entity is a node or an edge.
    pub entity_type: String,
    /// The node's ID in the agent context, for a node.
    pub node_id: Option<String>,
    /// The edge's endpoints, for an edge.
    pub edge_id: Option<EdgeIdentifier>,
    /// The properties the writes left on it.
    pub properties: HashMap<String, AnyValue>,
}

/// One entity an agentic retrieval found, with what ranked it there.
#[derive(Debug, Clone)]
pub struct RetrievedEntity {
    /// The entity as the wire reports it.
    pub context: RetrievedContext,
    /// The text the answer quotes for it, which is the content the retrieval found.
    pub passage: String,
    /// The share of the question's distinct terms the entity carries, in `0..=1`.
    pub score: f64,
}

/// The answer a retrieval composed, split into the chunks it is streamed in.
///
/// INVARIANT: `chunks.concat() == text`, because the text is built BY concatenating them —
/// which is what `AgenticRetrieveResponseEvent.text` promises a client ("Concatenate the
/// `text` of every response event, in the order received, to get the complete answer,
/// which the final `result` event also returns").
#[derive(Debug, Clone)]
pub struct ComposedAnswer {
    /// The whole answer.
    pub text: String,
    /// The chunks, in the order a stream carries them.
    pub chunks: Vec<String>,
    /// Each quoted passage, in the order the answer quotes them.
    pub quoted: Vec<QuotedPassage>,
}

/// One passage of a composed answer: where it falls in the answer, and which of the
/// retrieval's own items it was quoted from.
#[derive(Debug, Clone, Copy)]
pub struct QuotedPassage {
    /// `Citation.startIndex`: "The character offset in `answer` where the cited span
    /// begins."
    pub start: usize,
    /// `Citation.endIndex`: "The character offset in `answer` where the cited span ends
    /// (exclusive)."
    pub end: usize,
    /// The position, in the retrieval's own items, of the entity the passage came from.
    pub entity: usize,
}

/// The one sentence this emulator states about generated text, so nothing a client reads
/// back can be mistaken for a model's work.
pub const NO_MODEL_NOTICE: &str = "No language model runs in this emulator, so no model \
                                   generated this answer.";

/// What a `TraceEventId` this service mints reads before its body, so a caller can tell an
/// id of a progress event from an id of a resource.
const TRACE_EVENT_ID_PREFIX: &str = "tr-";

/// A fresh `TraceEventId` for one progress event of a retrieval.
///
/// `AgenticRetrieveTraceEvent.id` identifies the event and the model gives it no form
/// beyond `@length(1..256)`, so it is minted the way every other opaque id of this service
/// is: 32 hexadecimal digits of a fresh version-4 UUID behind this service's own prefix.
pub fn mint_trace_event_id() -> String {
    format!("{TRACE_EVENT_ID_PREFIX}{}", fresh_hex32())
}

impl ComAmazonawsContextContextState {
    /// Every entity the APPLIED change sets of the agent context `agent_context_id` left
    /// in its graph, in the order those writes landed.
    ///
    /// Only a change set `ChangeSetStatus` calls applied contributes: PUBLISHED is "AWS
    /// Context applied the change set", while DRAFT and PENDING are changes that have not
    /// been written into the agent context yet, so an entity only one of those names is
    /// not in the graph at all.
    ///
    /// An `ACL_RESTRICTED` change set is left out as well: its content "is readable only by
    /// an allowed end user", and a request carrying no end-user identity is "any other
    /// caller", which is exactly what the read of such a change set's own items refuses.
    ///
    /// The fold is the one the writes define: a `put` "writes a node or edge in full", so
    /// it replaces what the entity held; an `update` "Changes the properties of a node or
    /// edge", so "only the properties that you include change"; and a `delete` removes the
    /// entity it names. An entity written again after a delete is back, once.
    ///
    /// At most [`MAX_GRAPH_ENTITIES_READ`] entities are held, which is what bounds the work
    /// and the memory one retrieval costs.
    pub fn agent_context_entities(&self, agent_context_id: &str) -> Vec<GraphEntity> {
        let mut applied: Vec<&StoredChangeSet> = self
            .change_sets
            .values()
            .filter(|record| record.agent_context_id == agent_context_id)
            .filter(|record| record.is_published())
            .filter(|record| record.access_control != ACCESS_CONTROL_ACL_RESTRICTED)
            .collect();
        // The writes land in the order the activities that made them recorded, the
        // insertion sequence breaking a tie between two recorded in one instant — the same
        // total order a listing of the agent context's change sets is paged by.
        applied.sort_by_key(|record| (record.created_at, record.seq));

        let mut order: Vec<String> = Vec::new();
        let mut held: HashMap<String, GraphEntity> = HashMap::new();
        for change_set in applied {
            let ids_are_built = change_set.node_ids_are_built();
            for operation in &change_set.operations {
                apply_operation(&mut order, &mut held, operation, ids_are_built);
            }
            if held.len() >= MAX_GRAPH_ENTITIES_READ {
                break;
            }
        }
        order
            .into_iter()
            .filter_map(|key| held.remove(&key))
            .collect()
    }

    /// The entities of the agent context `agent_context_id` that answer `question`, the
    /// most relevant first and at most `max_results` of them.
    ///
    /// An entity ANSWERS the question when its own text — the ID it is known by, the name
    /// it records and the text its properties carry — carries one of the question's terms,
    /// and it RANKS by the share of the question's distinct terms it carries, so an entity
    /// carrying every term is reported ahead of one carrying half of them. Both are the
    /// workspace's one free-text search over a stored text
    /// ([`::service_common::document_text_search`]), so this service cannot disagree with
    /// another about what a query names or which text carries it.
    ///
    /// A tie keeps the order the writes landed in, which is the order the fold reports
    /// them; a question naming no term at all — empty, or punctuation alone — names nothing
    /// to retrieve, so nothing is. At most [`MAX_QUESTION_TERMS`] of the question's terms
    /// are matched, so the work one request asks for is bounded by this service's own
    /// ceiling rather than by the characters `MessageContent` admits.
    pub fn agentic_retrieval(
        &self,
        agent_context_id: &str,
        question: &str,
        max_results: usize,
    ) -> Vec<RetrievedEntity> {
        let mut terms = ::service_common::document_text_search::query_terms(question);
        terms.truncate(MAX_QUESTION_TERMS);
        if terms.is_empty() {
            return Vec::new();
        }
        let mut found: Vec<RetrievedEntity> = Vec::new();
        for entity in self.agent_context_entities(agent_context_id) {
            let text = entity_text(&entity);
            let searchable = ::service_common::document_text_search::SearchableText::new(
                &format!("{} {text}", entity_identity(&entity)),
            );
            let carried = searchable.carried(&terms);
            if carried == 0 {
                continue;
            }
            found.push(RetrievedEntity {
                score: carried as f64 / terms.len() as f64,
                passage: text.clone(),
                context: reported_entity(&entity, text),
            });
        }
        // `sort_by` is stable, so two entities carrying the same share of the question stay
        // in the order their writes landed in.
        found.sort_by(|left, right| {
            right
                .score
                .partial_cmp(&left.score)
                .unwrap_or(::std::cmp::Ordering::Equal)
        });
        found.truncate(max_results.min(MAX_RETRIEVED_CONTEXT));
        found
    }
}

/// Fold one item of a change set into the entities the graph holds.
fn apply_operation(
    order: &mut Vec<String>,
    held: &mut HashMap<String, GraphEntity>,
    operation: &ChangeSetOperation,
    ids_are_built: bool,
) {
    match operation {
        ChangeSetOperation::Put(put) => {
            let entity = entity_written(put.entity.as_ref(), &put.properties, ids_are_built);
            let key = entity_key(&entity);
            if held.insert(key.clone(), entity).is_none() {
                order.push(key);
            }
        }
        ChangeSetOperation::Update(update) => {
            let entity = entity_written(Some(&update.entity), &update.properties, true);
            let key = entity_key(&entity);
            match held.get_mut(&key) {
                // "Only the properties that you include change", so the update merges into
                // what the entity already holds.
                Some(stored) => {
                    for (name, value) in &update.properties {
                        stored.properties.insert(name.clone(), value.clone());
                    }
                }
                // An update of an entity no applied write left in the graph records that
                // entity with the properties the update carried: there is nothing to merge
                // into, and the write still happened.
                None => {
                    held.insert(key.clone(), entity);
                    order.push(key);
                }
            }
        }
        ChangeSetOperation::Delete(delete) => {
            let named = delete.properties.clone().unwrap_or_default();
            let entity = entity_written(Some(&delete.entity), &named, true);
            held.remove(&entity_key(&entity));
        }
    }
}

/// The entity one item of a change set writes: a node under the ID the agent context knows
/// it by, or the edge its endpoints name.
///
/// `ids_are_built` is [`StoredChangeSet::node_ids_are_built`]: a change set AWS Context
/// wrote itself names each node by the ID IT built, so that ID is the node's; a node a
/// CALLER put carries an `entity.nodeId` the service "ignores", so its ID is built from its
/// properties instead ([`built_node_id`]).
fn entity_written(
    entity: Option<&Entity>,
    properties: &HashMap<String, AnyValue>,
    ids_are_built: bool,
) -> GraphEntity {
    match entity {
        Some(Entity::edgeId(edge)) => GraphEntity {
            entity_type: ENTITY_TYPE_EDGE.to_string(),
            node_id: None,
            edge_id: Some(edge.clone()),
            properties: properties.clone(),
        },
        Some(Entity::nodeId(node)) if ids_are_built => GraphEntity {
            entity_type: ENTITY_TYPE_NODE.to_string(),
            node_id: Some(node.clone()),
            edge_id: None,
            properties: properties.clone(),
        },
        // "Omit it to write a node": every other item writes a node, whatever
        // `entity.nodeId` it carried.
        _ => GraphEntity {
            entity_type: ENTITY_TYPE_NODE.to_string(),
            node_id: Some(built_node_id(properties)),
            edge_id: None,
            properties: properties.clone(),
        },
    }
}

/// The value two items of the graph naming ONE entity compare equal by.
///
/// A node is its ID. An edge is its endpoints together with its type, because "An edge
/// delete requires `edgeType`, which with the two node IDs names the edge": two edges
/// between the same pair of nodes are two entities when their types differ.
fn entity_key(entity: &GraphEntity) -> String {
    match (&entity.node_id, &entity.edge_id) {
        (_, Some(edge)) => format!(
            "edge:{}:{}->{}",
            property_text(&entity.properties, EDGE_TYPE_PROPERTY).unwrap_or_default(),
            edge.from,
            edge.to
        ),
        (Some(node), None) => format!("node:{node}"),
        (None, None) => String::from("node:"),
    }
}

/// The ID AWS Context builds for a node a CALLER wrote.
///
/// `PutOperation.entity`: "a node's ID comes from its properties, so AWS Context ignores
/// `entity.nodeId`", and that ID "comes from the ID rules of the node type's ontology"
/// (`StoredChangeSet::node_ids_are_built`). So the ID names two things: the KIND of node,
/// which is the node type's own name ([`node_type_name`]), and the node's own IDENTITY —
/// the id property that node type names ([`node_id_property`]), then the identity keys
/// [`NODE_IDENTITY_KEYS`] states. The two are joined in the `<kind>:<percent-encoded
/// identity>` form every node AWS Context already builds an ID for carries ([`node_id`]), so
/// there is one value per kind and identity and writing the same node twice names one entity
/// rather than two.
///
/// A node whose properties record no identity at all has nothing to be identified by, so it
/// is identified by the digest of the properties themselves, through the workspace's one
/// stable derived id. The same digest identifies a node whose identity is too long for
/// `GenericNodeId` to carry the ID built from it.
pub fn built_node_id(properties: &HashMap<String, AnyValue>) -> String {
    let node_type = property_text(properties, NODE_TYPE_PROPERTY).unwrap_or_default();
    let kind = node_type_name(node_type);
    let digest = identity_digest(properties);
    if let Some(identity) = node_identity_of_type(node_type, properties) {
        let built = node_id(&kind, identity);
        if built.chars().count() <= MAX_NODE_ID_CHARS {
            return built;
        }
    }
    let typed = node_id(&kind, &digest);
    if typed.chars().count() <= MAX_NODE_ID_CHARS {
        return typed;
    }
    digest
}

/// The KIND of node a node ID names, read from the node's type.
///
/// A node type is written as a `::`-qualified name (`AWS::CONTEXT::CONCEPT`), so the type's
/// OWN name is its last segment — and an ID names that kind in the lower case every kind an
/// ID of this service names is written in, the levels a connected catalog's projection names
/// included.
fn node_type_name(node_type: &str) -> String {
    node_type
        .rsplit("::")
        .next()
        .unwrap_or(node_type)
        .to_lowercase()
}

/// The `properties` key a node of `node_type` records its OWN id under.
///
/// Every identifier of this API is named for what it identifies followed by `Id`, in
/// lowerCamelCase — `agentContextId`, `connectionId`, `changeSetId`, `curationPolicyId`,
/// `ontologyId`, `taskId` — and an ontology's ID rules name a node's id the same way: the
/// node type's own name, lowerCamelCased, then `Id`. So a node of `AWS::CONTEXT::CONCEPT`
/// records its id under `conceptId`, and one of a type written with several words under that
/// type's words camel-cased.
fn node_id_property(node_type: &str) -> String {
    let name = node_type.rsplit("::").next().unwrap_or(node_type);
    let mut property = String::new();
    for word in name.split('_').filter(|word| !word.is_empty()) {
        let lowered = word.to_lowercase();
        let mut characters = lowered.chars();
        match characters.next() {
            None => {}
            Some(first) if property.is_empty() => {
                property.push(first);
                property.push_str(characters.as_str());
            }
            Some(first) => {
                property.extend(first.to_uppercase());
                property.push_str(characters.as_str());
            }
        }
    }
    property.push_str(ID_PROPERTY_SUFFIX);
    property
}

/// The identity a node of `node_type` records: the id its own type names, then the identity
/// keys [`NODE_IDENTITY_KEYS`] states.
fn node_identity_of_type<'a>(
    node_type: &str,
    properties: &'a HashMap<String, AnyValue>,
) -> Option<&'a str> {
    property_text(properties, &node_id_property(node_type))
        .filter(|identity| !identity.is_empty())
        .or_else(|| node_identity(properties))
}

/// The digest that identifies a node its own properties record no name for: the properties
/// rendered in KEY order, so a map's own iteration order is no part of the node's identity,
/// mixed by `service_common`'s one stable derived id.
fn identity_digest(properties: &HashMap<String, AnyValue>) -> String {
    let rendered: Vec<String> = ordered(properties)
        .into_iter()
        .map(|(key, value)| format!("{key}={value:?}"))
        .collect();
    let parts: Vec<&str> = rendered.iter().map(String::as_str).collect();
    ::service_common::stable_hex_id(&parts)
}

/// The identity a node's properties record, by the precedence [`NODE_IDENTITY_KEYS`] states.
pub fn node_identity(properties: &HashMap<String, AnyValue>) -> Option<&str> {
    NODE_IDENTITY_KEYS
        .iter()
        .find_map(|key| property_text(properties, key))
        .filter(|identity| !identity.is_empty())
}

/// How an entity is IDENTIFIED, as text a question is matched against: a node by its ID, an
/// edge by the pair of nodes it runs between.
fn entity_identity(entity: &GraphEntity) -> String {
    match (&entity.node_id, &entity.edge_id) {
        (_, Some(edge)) => format!("{} {}", edge.from, edge.to),
        (Some(node), None) => node.clone(),
        (None, None) => String::new(),
    }
}

/// The TEXT content of one entity: every text-valued property it carries, as
/// `<key>: <value>` in key order.
///
/// `RetrievedContextContent.text` is "The text content of the retrieved entity", and an
/// entity of an agent context's graph is its properties — so its text is the text those
/// properties hold, rendered in an order a map's own iteration cannot change and bounded by
/// [`MAX_ENTITY_TEXT_CHARS`].
fn entity_text(entity: &GraphEntity) -> String {
    let mut lines: Vec<String> = Vec::new();
    for (key, value) in ordered(&entity.properties) {
        if let AnyValue::stringValue(text) = value {
            if !text.is_empty() {
                lines.push(format!("{key}: {text}"));
            }
        }
    }
    bounded(&lines.join("\n"), MAX_ENTITY_TEXT_CHARS)
}

/// The entity as one item of a retrieval reports it.
fn reported_entity(entity: &GraphEntity, text: String) -> RetrievedContext {
    RetrievedContext {
        node_id: entity.node_id.clone(),
        edge_id: entity.edge_id.clone(),
        // Every entity of an agent context's graph is a node or an edge: a DOCUMENT is
        // content a retrieval read outside the graph, which this agent context holds none
        // of.
        document_id: None,
        entity_type: entity.entity_type.clone(),
        summary: Some(entity_summary(entity)),
        content: Some(RetrievedContextContent {
            byte_content: None,
            text: (!text.is_empty()).then_some(text),
            mime_type: Some(RETRIEVED_TEXT_MIME_TYPE.to_string()),
        }),
        properties: Some(reported_properties(&entity.properties)),
    }
}

/// How an entity is SUMMARISED: the summary or description it records, the name it records,
/// or — recording neither — what it is, which is its type.
fn entity_summary(entity: &GraphEntity) -> String {
    let recorded = SUMMARY_KEYS
        .iter()
        .find_map(|key| property_text(&entity.properties, key))
        .filter(|summary| !summary.is_empty())
        .map(str::to_string)
        .or_else(|| node_identity(&entity.properties).map(str::to_string));
    let summary = recorded.unwrap_or_else(|| match (&entity.node_id, &entity.edge_id) {
        (_, Some(edge)) => format!(
            "{} edge from {} to {}",
            property_text(&entity.properties, EDGE_TYPE_PROPERTY).unwrap_or_default(),
            edge.from,
            edge.to
        ),
        _ => format!(
            "{} node",
            property_text(&entity.properties, NODE_TYPE_PROPERTY).unwrap_or_default()
        ),
    });
    bounded(&summary, MAX_ENTITY_SUMMARY_CHARS)
}

/// The properties an entity is reported with: the keys that are customer content
/// ([`NON_CUSTOMER_KEY_PREFIXES`]), at most [`MAX_REPORTED_PROPERTIES`] of them, chosen in
/// key order so which ones travel does not depend on how a map iterates.
fn reported_properties(properties: &HashMap<String, AnyValue>) -> HashMap<String, AnyValue> {
    ordered(properties)
        .into_iter()
        .filter(|(key, _)| {
            !NON_CUSTOMER_KEY_PREFIXES
                .iter()
                .any(|prefix| key.starts_with(prefix))
        })
        .take(MAX_REPORTED_PROPERTIES)
        .map(|(key, value)| (key.to_string(), value.clone()))
        .collect()
}

/// `properties` in key order, so nothing derived from a property map depends on how that
/// map happens to iterate.
fn ordered(properties: &HashMap<String, AnyValue>) -> Vec<(&str, &AnyValue)> {
    properties
        .iter()
        .map(|(key, value)| (key.as_str(), value))
        .collect::<BTreeMap<&str, &AnyValue>>()
        .into_iter()
        .collect()
}

/// `text` cut to at most `max` CHARACTERS, which is the unit every length this model bounds
/// a string by is counted in.
fn bounded(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// The answer a retrieval over `found` composes, and the chunks it is streamed in.
///
/// NO LANGUAGE MODEL RUNS IN THIS EMULATOR: the answer opens with the sentence that says
/// so, and everything after it is the text of the entities the retrieval found, quoted most
/// relevant first and each cited to its entity. An answer that quotes nothing says that
/// too, rather than carrying text no entity supports.
pub fn compose_answer(found: &[RetrievedEntity]) -> ComposedAnswer {
    let opening = if found.iter().any(|entity| !entity.passage.is_empty()) {
        format!(
            "{NO_MODEL_NOTICE} The context the agent context retrieved for this question \
             follows, each passage cited to the entity it was retrieved from."
        )
    } else {
        format!(
            "{NO_MODEL_NOTICE} The agent context retrieved no context for this question, so \
             this answer quotes no entity."
        )
    };
    let mut characters = opening.chars().count();
    let mut chunks = vec![opening];
    let mut quoted: Vec<QuotedPassage> = Vec::new();
    for (index, entity) in found.iter().enumerate() {
        if entity.passage.is_empty() {
            continue;
        }
        let chunk = format!(" {}", entity.passage);
        // The separator the passage is quoted after is not part of the cited span.
        let start = characters + 1;
        let end = start + entity.passage.chars().count();
        characters += chunk.chars().count();
        chunks.push(chunk);
        quoted.push(QuotedPassage {
            start,
            end,
            entity: index,
        });
    }
    ComposedAnswer {
        text: chunks.concat(),
        chunks,
        quoted,
    }
}

/// The citations of a composed answer: one per quoted passage, mapping its span of the
/// answer to the entity it was quoted from.
///
/// `Citation.references` is "The entities in retrievedContext that support the span,
/// referenced by identity", so each reference names the entity the passage came from by the
/// same identity the item reports it under.
pub fn answer_citations(answer: &ComposedAnswer, found: &[RetrievedEntity]) -> Vec<Citation> {
    answer
        .quoted
        .iter()
        .filter_map(|passage| {
            let entity = found.get(passage.entity)?;
            Some(Citation {
                start_index: span_index(passage.start),
                end_index: span_index(passage.end),
                references: vec![Reference {
                    node_id: entity.context.node_id.clone(),
                    edge_id: entity.context.edge_id.clone(),
                    document_id: entity.context.document_id.clone(),
                }],
            })
        })
        .collect()
}

/// One character offset as the modelled `Integer` members carry it. An answer long enough
/// to overflow it cannot be composed — what bounds it is the retrieval's own page size and
/// [`MAX_ENTITY_TEXT_CHARS`] per entity — so the saturation is the unreachable arm of a
/// total conversion.
fn span_index(offset: usize) -> i32 {
    i32::try_from(offset).unwrap_or(i32::MAX)
}

/// The question a conversation asks: the content of its LAST user turn.
///
/// `messages` is "The conversation, as an ordered list of turns. A single-question caller
/// sends one user message. The list carries multi-turn history so a follow-up resolves
/// against earlier turns" — so the turn the retrieval is RUN for is the most recent one the
/// user sent, and the earlier turns are the history it resolves against. A conversation
/// that carries no user turn asks nothing, which is `None`.
pub fn asked_question(messages: &[Message]) -> Option<&str> {
    messages
        .iter()
        .rev()
        .find(|message| message.role == MESSAGE_ROLE_USER)
        .map(|message| message.content.as_str())
}
