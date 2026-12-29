// SPDX-License-Identifier: CC0-1.0

//! What `ListChangeSetOperations` reports of one change set's content.
//!
//! The rule, from the operation's own doc: it "Returns what one change set wrote:
//! every operation it holds (the nodes and relationships it adds, updates, or
//! deletes), one page at a time, in order. This is the only read that returns a change
//! set's contents." So the read projects the items the SAME stored record carries,
//! in the order the write carried them, at most `maxResults` of them per page, with a
//! `nextToken` resuming where the previous page stopped — and a node put under the
//! placeholder the member documents, "a placeholder of the form `~operations/<index>`,
//! which isn't the node's ID in the agent context".
//!
//! The rows differ along what the rule generalises over: which member of
//! `ChangeSetOperation` an item sets, whether it names a node or an edge, how many
//! items the change set holds (none included), the page size (both published bounds
//! and the documented default), the form the request addresses the agent context in,
//! the access control the content is readable under, and the form of a token this walk
//! never issued.
//!
//! A change set that holds NO item is a precondition `CreateChangeSet` refuses
//! ("`operations` … from 1 to 1,000"), so that row is seeded into the store through
//! the same accessor the handlers read — the record an activity that writes no item
//! leaves behind.

use std::collections::{BTreeMap, HashMap};
use std::time::SystemTime;

use service_common::page_tokens::AUTHENTICATOR_BYTES;

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    AccessControlConfig, AccessControlEntry, AnyValue, ChangeSetOperation, CreateAgentContextInput,
    CreateAgentContextOutput, CreateChangeSetInput, CreateChangeSetOutput, DeleteOperation,
    EdgeIdentifier, Entity, GetChangeSetInput, GetChangeSetOutput, ListChangeSetOperationsInput,
    ListChangeSetOperationsOutput, PutOperation, UpdateOperation,
    CREATE_AGENT_CONTEXT_INPUT_SCHEMA, CREATE_CHANGE_SET_INPUT_SCHEMA, GET_CHANGE_SET_INPUT_SCHEMA,
    LIST_CHANGE_SET_OPERATIONS_INPUT_SCHEMA,
};

use crate::context_wire::{expected_agent_context_arn, mapping, Wire};

/// `AccessControl`: "Every caller may read the content."
const NO_ACL: &str = "NO_ACL";

/// `AccessControl`: "Some callers can't read the content."
const ACL_RESTRICTED: &str = "ACL_RESTRICTED";

/// The page size the member documents when a request names none: "Defaults to 50."
const DEFAULT_MAX_RESULTS: usize = 50;

/// The largest page `maxResults` admits, from its own `@range(min: 1, max: 100)`.
const MAX_MAX_RESULTS: i32 = 100;

/// An `AgentContextIdentifier` satisfying the member's pattern that names no agent
/// context of this account.
const ABSENT_AGENT_CONTEXT: &str = "ac-11111111111111111111111111111111";

/// A `ChangeSetId` satisfying the member's pattern that names no change set of this
/// account.
const ABSENT_CHANGE_SET: &str = "cs-11111111111111111111111111111111";

/// A property map, written as the pairs an item carries.
fn properties(pairs: &[(&str, &str)]) -> HashMap<String, AnyValue> {
    pairs
        .iter()
        .map(|(key, value)| (key.to_string(), AnyValue::stringValue(value.to_string())))
        .collect()
}

/// A `put` of a NODE: "A node needs no `entity`", and it "requires `nodeType`".
fn put_node(node_type: &str, name: &str) -> ChangeSetOperation {
    ChangeSetOperation::Put(PutOperation {
        entity: None,
        properties: properties(&[("nodeType", node_type), ("nodeName", name)]),
    })
}

/// A `put` of a node that also NAMES one, which the service ignores: "AWS Context …
/// ignores any `entity.nodeId` that you send."
fn put_named_node(node_id: &str, node_type: &str) -> ChangeSetOperation {
    ChangeSetOperation::Put(PutOperation {
        entity: Some(Entity::nodeId(node_id.to_string())),
        properties: properties(&[("nodeType", node_type)]),
    })
}

/// A `put` of an EDGE: "Names the edge to write in `entity.edgeId`", with its type in
/// `properties.edgeType`.
fn put_edge(from: &str, to: &str, edge_type: &str) -> ChangeSetOperation {
    ChangeSetOperation::Put(PutOperation {
        entity: Some(Entity::edgeId(EdgeIdentifier {
            from: from.to_string(),
            to: to.to_string(),
        })),
        properties: properties(&[("edgeType", edge_type)]),
    })
}

/// An `update` of a node, which "merges into the stored node".
fn update_node(node_id: &str, pairs: &[(&str, &str)]) -> ChangeSetOperation {
    ChangeSetOperation::Update(UpdateOperation {
        entity: Entity::nodeId(node_id.to_string()),
        properties: properties(pairs),
    })
}

/// An `update` of an edge, whose keys "mean what they mean on `PutOperation`".
fn update_edge(from: &str, to: &str, edge_type: &str) -> ChangeSetOperation {
    ChangeSetOperation::Update(UpdateOperation {
        entity: Entity::edgeId(EdgeIdentifier {
            from: from.to_string(),
            to: to.to_string(),
        }),
        properties: properties(&[("edgeType", edge_type)]),
    })
}

/// A `delete` of a node, whose `properties` the service "ignores … on input".
fn delete_node(node_id: &str) -> ChangeSetOperation {
    ChangeSetOperation::Delete(DeleteOperation {
        entity: Entity::nodeId(node_id.to_string()),
        properties: None,
    })
}

/// A `delete` of an edge, which "requires `edgeType`, which with the two node IDs
/// names the edge".
fn delete_edge(from: &str, to: &str, edge_type: &str) -> ChangeSetOperation {
    ChangeSetOperation::Delete(DeleteOperation {
        entity: Entity::edgeId(EdgeIdentifier {
            from: from.to_string(),
            to: to.to_string(),
        }),
        properties: Some(properties(&[("edgeType", edge_type)])),
    })
}

/// One item of every kind the union admits, over both kinds of entity — each naming
/// a DIFFERENT entity, since "a change set can name each node or edge once".
fn every_kind_of_item() -> Vec<ChangeSetOperation> {
    vec![
        put_node("concept", "active-customer"),
        put_edge("concept:a", "concept:b", "RELATES_TO"),
        update_node("concept:a", &[("summary", "churn risk")]),
        update_edge("concept:a", "concept:c", "RELATES_TO"),
        delete_node("concept:c"),
        delete_edge("concept:c", "concept:d", "RELATES_TO"),
    ]
}

/// `count` node puts, each naming a different node: the write a page size is measured
/// against.
fn node_puts(count: usize) -> Vec<ChangeSetOperation> {
    (0..count)
        .map(|index| put_node("concept", &format!("concept-{index}")))
        .collect()
}

/// An `accessControlConfig` carrying `entries`, or one carrying no list at all.
fn access_control(entries: Option<Vec<(&str, &str)>>) -> AccessControlConfig {
    AccessControlConfig {
        access_control_list: entries.map(|entries| {
            entries
                .into_iter()
                .map(|(access, principal_id)| AccessControlEntry {
                    access: access.to_string(),
                    principal_id: principal_id.to_string(),
                    principal_type: (principal_id != "*").then(|| "USER".to_string()),
                })
                .collect()
        }),
    }
}

/// An agent context this account holds, created over the same wire. The read
/// addresses the change set rather than waiting on the agent context, so no case here
/// needs it ACTIVE.
async fn agent_context(wire: &Wire, case: &str, name: &str) -> String {
    let connection = wire.create_connection(case, &format!("{name}-source")).await;
    let created: CreateAgentContextOutput = wire
        .served(
            case,
            "CreateAgentContext",
            CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
            &CreateAgentContextInput {
                name: Some(name.to_string()),
                connection_mappings: vec![mapping(&connection.id)],
                ..Default::default()
            },
            200,
        )
        .await;
    created.id
}

/// A change set this account holds, written over the same wire with `operations` and
/// `access_control_config`.
async fn write(
    wire: &Wire,
    case: &str,
    agent_context_id: &str,
    operations: Vec<ChangeSetOperation>,
    access_control_config: Option<AccessControlConfig>,
) -> CreateChangeSetOutput {
    wire.served(
        case,
        "CreateChangeSet",
        CREATE_CHANGE_SET_INPUT_SCHEMA,
        &CreateChangeSetInput {
            agent_context_id: agent_context_id.to_string(),
            operations,
            access_control_config,
            ..Default::default()
        },
        200,
    )
    .await
}

/// One `ListChangeSetOperations` page, which must be served.
async fn page(
    wire: &Wire,
    case: &str,
    agent_context_id: &str,
    change_set_id: &str,
    max_results: Option<i32>,
    next_token: Option<String>,
) -> ListChangeSetOperationsOutput {
    wire.served(
        case,
        "ListChangeSetOperations",
        LIST_CHANGE_SET_OPERATIONS_INPUT_SCHEMA,
        &ListChangeSetOperationsInput {
            agent_context_id: agent_context_id.to_string(),
            change_set_id: change_set_id.to_string(),
            max_results,
            next_token,
        },
        200,
    )
    .await
}

/// Every item the read reports for one change set, walked page by page, asserting on
/// the way that no page is longer than the page size in force.
async fn walked(
    wire: &Wire,
    case: &str,
    agent_context_id: &str,
    change_set_id: &str,
    max_results: Option<i32>,
) -> Vec<String> {
    let page_size = max_results.map_or(DEFAULT_MAX_RESULTS, |size| {
        usize::try_from(size).unwrap_or(DEFAULT_MAX_RESULTS)
    });
    let mut seen = Vec::new();
    let mut token = None;
    // A bound on the loop so a token that failed to advance cannot spin: every page
    // that offers a further page carries at least one item.
    for _ in 0..=64 {
        let answered = page(wire, case, agent_context_id, change_set_id, max_results, token).await;
        assert!(
            answered.items.len() <= page_size,
            "case {case:?}: expected at most {page_size} items in a page, got {}",
            answered.items.len()
        );
        assert!(
            answered.next_token.is_none() || !answered.items.is_empty(),
            "case {case:?}: a page that offers a further page must report items"
        );
        seen.extend(answered.items.iter().map(rendered));
        token = answered.next_token;
        if token.is_none() {
            return seen;
        }
    }
    panic!("case {case:?}: the walk never ran out of pages");
}

/// One item as a value two reads of it can be compared by: which member of the union
/// it sets, the entity it names, and its properties in key order (a property map's own
/// iteration order says nothing about the item).
fn rendered(operation: &ChangeSetOperation) -> String {
    let (kind, entity, properties) = match operation {
        ChangeSetOperation::Put(put) => (
            "put",
            put.entity.as_ref().map(entity_text),
            Some(&put.properties),
        ),
        ChangeSetOperation::Update(update) => (
            "update",
            Some(entity_text(&update.entity)),
            Some(&update.properties),
        ),
        ChangeSetOperation::Delete(delete) => (
            "delete",
            Some(entity_text(&delete.entity)),
            delete.properties.as_ref(),
        ),
    };
    let ordered: BTreeMap<&str, String> = properties
        .map(|properties| {
            properties
                .iter()
                .map(|(key, value)| (key.as_str(), format!("{value:?}")))
                .collect()
        })
        .unwrap_or_default();
    format!("{kind}|{entity:?}|{ordered:?}")
}

/// The entity one item names.
fn entity_text(entity: &Entity) -> String {
    match entity {
        Entity::nodeId(node_id) => format!("node={node_id}"),
        Entity::edgeId(edge) => format!("edge={}->{}", edge.from, edge.to),
    }
}

/// What a read must report for `written`: every item as it was written, each node put
/// under "a placeholder of the form `~operations/<index>`" naming its position in the
/// change set.
fn expected(written: &[ChangeSetOperation]) -> Vec<String> {
    written
        .iter()
        .enumerate()
        .map(|(index, operation)| match operation {
            ChangeSetOperation::Put(put)
                if !matches!(put.entity, Some(Entity::edgeId(_))) =>
            {
                rendered(&ChangeSetOperation::Put(PutOperation {
                    entity: Some(Entity::nodeId(format!("~operations/{index}"))),
                    properties: put.properties.clone(),
                }))
            }
            reported => rendered(reported),
        })
        .collect()
}

/// The items a change set holds are paged back in the order they were written,
/// whatever kinds they are, however many there are and whatever page size the request
/// names.
#[tokio::test]
async fn a_change_sets_items_page_back_in_the_order_they_were_written() {
    let wire = Wire::new();
    let case = "a stored change set";
    let agent_context_id = agent_context(&wire, case, "operations-context").await;

    for (case, written, max_results) in [
        ("one node put, the default page size", node_puts(1), None),
        ("one node put, the smallest page", node_puts(1), Some(1)),
        (
            "a node put that also named a node",
            vec![
                put_named_node("concept:sent-by-the-caller", "concept"),
                put_edge("concept:a", "concept:b", "RELATES_TO"),
            ],
            Some(1),
        ),
        ("every kind of item", every_kind_of_item(), Some(2)),
        (
            "every kind of item, the default page size",
            every_kind_of_item(),
            None,
        ),
        ("the page size equal to the count", node_puts(3), Some(3)),
        ("more items than one page holds", node_puts(7), Some(3)),
        (
            "the largest page",
            node_puts(7),
            Some(MAX_MAX_RESULTS),
        ),
        ("a page of one over many items", node_puts(7), Some(1)),
    ] {
        let created = write(&wire, case, &agent_context_id, written.clone(), None).await;
        let reported = walked(&wire, case, &agent_context_id, &created.id, max_results).await;
        assert_eq!(
            reported,
            expected(&written),
            "case {case:?}: expected the change set's own items in the order they were \
             written, got {reported:?}"
        );
    }
}

/// A change set that holds no item reports the required `items` member, empty, and
/// offers no further page.
#[tokio::test]
async fn a_change_set_that_holds_no_item_reports_an_empty_page() {
    let wire = Wire::new();
    let case = "a change set an activity wrote no item into";
    let agent_context_id = agent_context(&wire, case, "empty-content-context").await;

    // `CreateChangeSet` refuses an empty `operations`, so the record is written
    // through the SAME accessor the handlers read.
    let change_set_id = {
        let state = wire.store();
        let mut store = state.lock();
        let id = store.mint_change_set_id();
        let seq = store.next_seq();
        let record = context::state::StoredChangeSet::drafted(
            &id,
            &agent_context_id,
            "IMPORT_ONTOLOGY_TASK",
            SystemTime::now(),
            seq,
        );
        store.change_sets.insert(id.clone(), record);
        id
    };

    let answered = page(&wire, case, &agent_context_id, &change_set_id, None, None).await;
    assert_eq!(
        (answered.items.len(), answered.next_token.clone()),
        (0, None),
        "case {case:?}: expected the required items member present and empty with no \
         further page, got {:?}",
        answered.items
    );
}

/// The agent context can be addressed by either form its identifier admits, and the
/// read reports the same content under both.
#[tokio::test]
async fn either_form_of_the_agent_context_identifier_reads_the_same_content() {
    let wire = Wire::new();
    let case = "an agent context addressed by ID and by ARN";
    let agent_context_id = agent_context(&wire, case, "identifier-form-context").await;
    let written = every_kind_of_item();
    let created = write(&wire, case, &agent_context_id, written.clone(), None).await;

    for (case, identifier) in [
        ("the ID", agent_context_id.clone()),
        ("the ARN", expected_agent_context_arn(&agent_context_id)),
    ] {
        let reported = walked(&wire, case, &identifier, &created.id, Some(2)).await;
        assert_eq!(
            reported,
            expected(&written),
            "case {case:?}: expected the same content under either identifier form, got \
             {reported:?}"
        );
    }
}

/// A change set this account does not hold under the agent context the request named
/// is the modelled 404, naming the change set the request addressed.
#[tokio::test]
async fn a_change_set_this_account_does_not_hold_is_not_found() {
    let wire = Wire::new();
    let case = "a stored change set";
    let agent_context_id = agent_context(&wire, case, "not-found-context").await;
    let other_agent_context = agent_context(&wire, case, "not-found-context-two").await;
    let created = write(&wire, case, &agent_context_id, node_puts(2), None).await;

    for (case, agent_context, change_set_id) in [
        (
            "a change set no agent context of this account holds",
            agent_context_id.clone(),
            ABSENT_CHANGE_SET.to_string(),
        ),
        (
            "a change set of another agent context",
            other_agent_context,
            created.id.clone(),
        ),
        (
            "an agent context this account does not hold",
            ABSENT_AGENT_CONTEXT.to_string(),
            created.id.clone(),
        ),
    ] {
        let (status, code, message) = wire
            .refused(
                case,
                "ListChangeSetOperations",
                LIST_CHANGE_SET_OPERATIONS_INPUT_SCHEMA,
                &ListChangeSetOperationsInput {
                    agent_context_id: agent_context.clone(),
                    change_set_id: change_set_id.clone(),
                    ..Default::default()
                },
            )
            .await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (
                404,
                "ResourceNotFoundException",
                format!("ChangeSet not found: {change_set_id}").as_str()
            ),
            "case {case:?}: expected the modelled 404, got ({status}, {code:?}, {message:?})"
        );
    }
}

/// A `nextToken` this walk did not issue names no position to resume from, and is
/// refused rather than served as a first page — including a token the same operation
/// really issued for ANOTHER change set.
#[tokio::test]
async fn a_token_outside_this_walk_is_refused() {
    let wire = Wire::new();
    let case = "two stored change sets";
    let agent_context_id = agent_context(&wire, case, "token-context").await;
    let walked_change_set = write(&wire, case, &agent_context_id, node_puts(3), None).await;
    let other_change_set = write(&wire, case, &agent_context_id, node_puts(3), None).await;

    // A value with exactly the SHAPE of a minted token, carrying a cursor this walk
    // really issues behind an authenticator the caller made up.
    let shaped = |authenticator: u8, cursor: &str| {
        let mut bytes = vec![authenticator; AUTHENTICATOR_BYTES];
        bytes.extend_from_slice(cursor.as_bytes());
        ::aws_smithy_types::base64::encode(bytes)
    };
    // The token the read of the OTHER change set really issued: authentic, but a
    // position in another sequence.
    let foreign = page(
        &wire,
        "another change set's token",
        &agent_context_id,
        &other_change_set.id,
        Some(1),
        None,
    )
    .await
    .next_token
    .unwrap_or_else(|| panic!("the other change set's read must offer a further page"));

    for (case, token) in [
        ("not a token at all", "next-page".to_string()),
        ("the longest token", "a".repeat(4096)),
        (
            "base64 too short to carry an authenticator",
            ::aws_smithy_types::base64::encode([0_u8; 8]),
        ),
        (
            "a minted token's shape over a real cursor",
            shaped(0, "change-set-operations:0:1"),
        ),
        ("another change set's token", foreign),
    ] {
        let (status, code, message) = wire
            .refused(
                case,
                "ListChangeSetOperations",
                LIST_CHANGE_SET_OPERATIONS_INPUT_SCHEMA,
                &ListChangeSetOperationsInput {
                    agent_context_id: agent_context_id.clone(),
                    change_set_id: walked_change_set.id.clone(),
                    max_results: Some(1),
                    next_token: Some(token.clone()),
                },
            )
            .await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (
                400,
                "ValidationException",
                "The nextToken value is not a pagination cursor this change set's \
                 operations were paged with. Start again without a token."
            ),
            "case {case:?}: expected the modelled 400, got ({status}, {code:?}, {message:?})"
        );
    }

    // And the token this walk DID issue resumes it, so the rule above refuses the
    // forged values rather than every value.
    let case = "the issued token";
    let first = page(
        &wire,
        case,
        &agent_context_id,
        &walked_change_set.id,
        Some(1),
        None,
    )
    .await;
    let issued = first
        .next_token
        .clone()
        .unwrap_or_else(|| panic!("case {case:?}: a further page must be offered"));
    let second = page(
        &wire,
        case,
        &agent_context_id,
        &walked_change_set.id,
        Some(1),
        Some(issued),
    )
    .await;
    assert_eq!(
        (
            second.items.len(),
            second.items.first().map(rendered),
            first.items.first().map(rendered)
        ),
        (
            1,
            Some(expected(&node_puts(3))[1].clone()),
            Some(expected(&node_puts(3))[0].clone())
        ),
        "case {case:?}: expected the issued token to resume the walk at the second item"
    );
}

/// The content of an `ACL_RESTRICTED` change set is readable "only by an allowed end
/// user", so a caller that carries no end-user identity is refused — while its
/// metadata stays readable, and a `NO_ACL` change set's content is served to every
/// caller.
#[tokio::test]
async fn the_content_of_a_restricted_change_set_is_refused() {
    let wire = Wire::new();
    let case = "a change set written under an access control list";
    let agent_context_id = agent_context(&wire, case, "access-control-context").await;
    let written = vec![put_node("concept", "restricted-concept")];

    for (case, entries, access_control_value) in [
        ("no accessControlConfig at all", None, NO_ACL),
        (
            "a list allowing every reader",
            Some(access_control(Some(vec![("ALLOW", "*")]))),
            NO_ACL,
        ),
        (
            "a list allowing one end user",
            Some(access_control(Some(vec![("ALLOW", "user-1")]))),
            ACL_RESTRICTED,
        ),
        (
            "a list allowing every reader and denying one",
            Some(access_control(Some(vec![
                ("ALLOW", "*"),
                ("DENY", "user-1"),
            ]))),
            ACL_RESTRICTED,
        ),
        (
            "a list denying every reader",
            Some(access_control(Some(vec![("DENY", "*")]))),
            ACL_RESTRICTED,
        ),
        (
            "an empty list",
            Some(access_control(Some(Vec::new()))),
            ACL_RESTRICTED,
        ),
        ("a config carrying no list", Some(access_control(None)), ACL_RESTRICTED),
    ] {
        let created = write(
            &wire,
            case,
            &agent_context_id,
            written.clone(),
            entries.clone(),
        )
        .await;
        assert_eq!(
            created.access_control.as_deref(),
            Some(access_control_value),
            "case {case:?}: expected the change set to be written under \
             {access_control_value}, got {:?}",
            created.access_control
        );

        if access_control_value == NO_ACL {
            let reported = walked(&wire, case, &agent_context_id, &created.id, None).await;
            assert_eq!(
                reported,
                expected(&written),
                "case {case:?}: expected every caller to read the content, got {reported:?}"
            );
            continue;
        }

        let (status, code, message) = wire
            .refused(
                case,
                "ListChangeSetOperations",
                LIST_CHANGE_SET_OPERATIONS_INPUT_SCHEMA,
                &ListChangeSetOperationsInput {
                    agent_context_id: agent_context_id.clone(),
                    change_set_id: created.id.clone(),
                    ..Default::default()
                },
            )
            .await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (
                403,
                "AccessDeniedException",
                "You don't have sufficient access to perform this operation. Verify that \
                 you have permission to perform the operation on the resource."
            ),
            "case {case:?}: expected the modelled 403, got ({status}, {code:?}, {message:?})"
        );

        // "Every caller can read its metadata": the refusal is about the content
        // alone, so the same caller still reads the change set itself.
        let read: GetChangeSetOutput = wire
            .served(
                case,
                "GetChangeSet",
                GET_CHANGE_SET_INPUT_SCHEMA,
                &GetChangeSetInput {
                    agent_context_id: agent_context_id.clone(),
                    change_set_id: created.id.clone(),
                },
                200,
            )
            .await;
        assert_eq!(
            (read.id.as_str(), read.access_control.as_deref()),
            (created.id.as_str(), Some(ACL_RESTRICTED)),
            "case {case:?}: expected the metadata of the restricted change set to stay \
             readable, got {read:?}"
        );
    }
}
