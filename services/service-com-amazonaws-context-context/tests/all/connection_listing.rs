// SPDX-License-Identifier: CC0-1.0

//! How `ListConnections` pages over the stored collection.
//!
//! The rule: the listing projects the SAME stored collection every read of a single
//! connection reads, reports it "most recently updated first" as the operation's own
//! doc says, honours `maxResults` as an upper bound, and a `nextToken` RESUMES where
//! the previous page stopped — it never restarts and never repeats an entry. A token
//! this listing did not mint, including one another listing of the same account
//! minted, names no position and is refused.
//!
//! The rows differ along what the rule generalises over: the stored count, the page
//! size (each published bound of `maxResults`' `@range(min: 1, max: 100)`, one value
//! inside it, and the documented default), the kind of data source behind each
//! connection, whether a scope narrows it, and whether the record's cleanup is still
//! outstanding.

use std::collections::BTreeSet;

use service_common::page_tokens::AUTHENTICATOR_BYTES;

use crate::context_wire::{
    connection_input, expected_connection_arn, glue_connection_input, seconds, Wire,
};

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    ConnectionSummary, CreateConnectionInput, CreateConnectionOutput, DataSourceScope,
    DeleteConnectionInput, GetConnectionInput, GetConnectionOutput, ListConnectionsInput,
    PathSegment, ResourceSelector, CREATE_CONNECTION_INPUT_SCHEMA, DELETE_CONNECTION_INPUT_SCHEMA,
    GET_CONNECTION_INPUT_SCHEMA, LIST_CONNECTIONS_INPUT_SCHEMA,
};

/// How many connections the paging rows walk. Small enough to keep the suite fast,
/// more than any single page size it asks for.
const STORED: usize = 5;

/// The page sizes the rows span: the two published bounds of `maxResults`'
/// `@range(min: 1, max: 100)`, one value inside it, and the documented default.
///
/// Source: `smithy_query(query="operation", operation="ListConnections")` — input
/// member `maxResults`, `range {min: 1, max: 100}`.
const PAGE_SIZES: &[Option<i32>] = &[Some(1), Some(2), Some(100), None];

/// Every kind of external data source a connection can bind to.
///
/// Source: `smithy_query(query="shape", shape="DataSourceReference")` — every value
/// of `ConnectionType`.
const CONNECTION_TYPES: &[&str] = &[
    "GLUE_DATA_CATALOG",
    "BEDROCK_KNOWLEDGE_BASE",
    "DATABRICKS",
    "SNOWFLAKE",
];

/// The connection types AWS Context provisions connectivity resources behind, so a
/// delete leaves the record DELETING until the cleanup finishes.
///
/// Source: `deletionMode`'s doc — it "has no effect on `GLUE_DATA_CATALOG` and
/// `BEDROCK_KNOWLEDGE_BASE` connections".
const CONNECTIVITY_BACKED_TYPE: &str = "DATABRICKS";

#[tokio::test]
async fn an_empty_account_lists_no_connection_and_hands_back_no_token() {
    let wire = Wire::new();
    let case = "no connection stored";
    let page = wire.list_connections(case, None, None).await;
    assert_eq!(
        (page.items.len(), page.next_token),
        (0, None),
        "case {case:?}: the required items member is present and empty, with no further page"
    );
}

#[tokio::test]
async fn every_page_size_walks_the_whole_stored_collection_exactly_once() {
    let wire = Wire::new();

    let mut stored = BTreeSet::new();
    for index in 0..STORED {
        // The stored collection spans the data source kinds, so the walk is not
        // keyed on one of them.
        let connection_type = CONNECTION_TYPES[index % CONNECTION_TYPES.len()];
        let created = create(&wire, "stored", connection_type, index).await;
        stored.insert(created.id);
    }

    for page_size in PAGE_SIZES {
        let case = format!("maxResults {page_size:?}");
        let mut seen = Vec::new();
        let mut token = None;
        // A bound on the loop so a token that failed to advance cannot spin: every
        // page carries at least one entry here, so the walk cannot need more pages
        // than there are records.
        for _ in 0..=STORED {
            let page = wire.list_connections(&case, *page_size, token.clone()).await;
            if let Some(limit) = page_size {
                assert!(
                    i32::try_from(page.items.len()).unwrap_or(i32::MAX) <= *limit,
                    "case {case:?}: a page must hold at most maxResults entries, got {}",
                    page.items.len()
                );
            }
            for item in &page.items {
                assert_eq!(
                    item.arn.clone(),
                    Some(expected_connection_arn(&item.id)),
                    "case {case:?}: a summary carries the stored ARN"
                );
                seen.push(item.id.clone());
            }
            token = page.next_token;
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            token, None,
            "case {case:?}: the walk must end with no further token"
        );
        let unique: BTreeSet<String> = seen.iter().cloned().collect();
        assert_eq!(
            (seen.len(), unique.clone()),
            (STORED, stored.clone()),
            "case {case:?}: the walk must report every stored connection exactly once, got {seen:?}"
        );
    }
}

#[tokio::test]
async fn a_summary_reports_what_the_full_read_of_the_same_connection_reports() {
    // `ConnectionSummary`'s members are the stored record's: `type` is "The kind of
    // external data source", and `dataSource` and `scope` come "in the same form as
    // the … that GetConnection returns". The rows span the data source kinds and
    // whether a scope narrows the source.
    let wire = Wire::new();

    let mut requests = Vec::new();
    for (index, connection_type) in CONNECTION_TYPES.iter().enumerate() {
        requests.push((
            format!("a {connection_type} connection"),
            request(connection_type, index),
        ));
    }
    requests.push((
        "a scoped connection".to_string(),
        CreateConnectionInput {
            name: "scoped-source".to_string(),
            scope: Some(DataSourceScope {
                selectors: Some(vec![ResourceSelector {
                    path: vec![PathSegment {
                        level: "glueCatalog".to_string(),
                        id: "sales".to_string(),
                    }],
                }]),
            }),
            ..glue_connection_input("scoped-source")
        },
    ));

    let mut expected: Vec<(String, GetConnectionOutput)> = Vec::new();
    for (case, input) in &requests {
        let created: CreateConnectionOutput = wire
            .served(case, "CreateConnection", CREATE_CONNECTION_INPUT_SCHEMA, input, 200)
            .await;
        let read: GetConnectionOutput = wire
            .served(
                case,
                "GetConnection",
                GET_CONNECTION_INPUT_SCHEMA,
                &GetConnectionInput {
                    connection_id: created.id.clone(),
                },
                200,
            )
            .await;
        expected.push((case.clone(), read));
    }

    let page = wire.list_connections("every stored connection", None, None).await;
    for (case, read) in &expected {
        let listed = page
            .items
            .iter()
            .find(|item| item.id == read.id)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the listing must report the stored connection {:?}, got {:?}",
                    read.id,
                    page.items.iter().map(|item| &item.id).collect::<Vec<_>>()
                )
            });
        assert_eq!(
            projection(listed),
            (
                read.id.clone(),
                Some(read.arn.clone()),
                Some(read.name.clone()),
                Some(read.data_source.r#type.clone()),
                Some(read.status.clone()),
                Some(seconds(read.created_at)),
                Some(seconds(read.updated_at)),
                Some(read.data_source.location.arn.clone()),
                scope_levels(read.scope.as_ref()),
            ),
            "case {case:?}: the summary must report what the full read reports, got {listed:?}"
        );
    }
}

#[tokio::test]
async fn the_listing_reports_the_most_recently_updated_first() {
    // The operation's own doc: "Lists the connections in your account, most recently
    // updated first." Nothing has updated these yet, so the order is the reverse of
    // the order they were created in, and every reported `updatedAt` descends.
    let wire = Wire::new();
    let mut ids = Vec::new();
    for index in 0..3 {
        ids.push(create(&wire, "created in order", CONNECTION_TYPES[0], index).await.id);
    }

    let case = "created in order";
    let page = wire.list_connections(case, None, None).await;
    let listed: Vec<String> = page.items.iter().map(|item| item.id.clone()).collect();
    let mut newest_first = ids.clone();
    newest_first.reverse();
    assert_eq!(
        listed, newest_first,
        "case {case:?}: the newest write comes first"
    );
    let stamps: Vec<f64> = page.items.iter().filter_map(|item| item.updated_at.map(seconds)).collect();
    assert!(
        stamps.windows(2).all(|pair| pair[0] >= pair[1]),
        "case {case:?}: every reported updatedAt must descend, got {stamps:?}"
    );

    // The order is read from the stored `updatedAt` rather than from insertion: the
    // oldest record, written later than the others, comes first. The write goes
    // through the store this emulator serves every read from, because the operation
    // that updates a connection is still a scaffold.
    const MOVED_ON: u64 = 60;
    let touched = ids[0].clone();
    let reported_before = page
        .items
        .iter()
        .find(|item| item.id == touched)
        .and_then(|item| item.updated_at)
        .map(seconds)
        .unwrap_or_else(|| panic!("case {case:?}: the listing reports the record's updatedAt"));
    {
        let state = wire.store();
        let mut store = state.lock();
        let record = store
            .connections
            .get_mut(&touched)
            .unwrap_or_else(|| panic!("case {case:?}: the store holds the connection it created"));
        record.updated_at += std::time::Duration::from_secs(MOVED_ON);
    }

    let case = "the oldest record written last";
    let page = wire.list_connections(case, None, None).await;
    let listed: Vec<String> = page.items.iter().map(|item| item.id.clone()).collect();
    assert_eq!(
        listed.first().cloned(),
        Some(touched.clone()),
        "case {case:?}: the record written last must come first, got {listed:?}"
    );
    assert_eq!(
        page.items.first().and_then(|item| item.updated_at).map(seconds),
        Some(reported_before + MOVED_ON as f64),
        "case {case:?}: the summary reports the stored updatedAt"
    );
}

#[tokio::test]
async fn a_deleted_connection_leaves_the_listing_and_an_outstanding_cleanup_still_shows() {
    let wire = Wire::new();
    // A connection with nothing behind it is gone with the call that deletes it,
    // while one with connectivity resources behind it reads DELETING until the
    // cleanup finishes — and the listing reports whatever the store still holds.
    let gone = create(&wire, "nothing behind it", CONNECTION_TYPES[0], 0).await;
    let deleting = create(&wire, "connectivity behind it", CONNECTIVITY_BACKED_TYPE, 1).await;
    let kept = create(&wire, "untouched", CONNECTION_TYPES[1], 2).await;

    for id in [&gone.id, &deleting.id] {
        let (status, body) = wire
            .call(
                "DeleteConnection",
                DELETE_CONNECTION_INPUT_SCHEMA,
                &DeleteConnectionInput {
                    connection_id: id.clone(),
                    deletion_mode: None,
                },
            )
            .await;
        assert_eq!(
            status,
            200,
            "case {id:?}: DeleteConnection must serve the setup, got {status}: {:?}",
            String::from_utf8_lossy(&body)
        );
    }

    let case = "one gone, one still being cleaned up";
    let page = wire.list_connections(case, None, None).await;
    let reported: Vec<(String, Option<String>)> = page
        .items
        .iter()
        .map(|item| (item.id.clone(), item.status.clone()))
        .collect();
    assert_eq!(
        reported,
        vec![
            (deleting.id.clone(), Some("DELETING".to_string())),
            (kept.id.clone(), Some("ACTIVE".to_string())),
        ],
        "case {case:?}: the listing reports only what the store still holds, each in the status \
         it reads"
    );
}

#[tokio::test]
async fn a_token_this_listing_did_not_mint_is_refused() {
    // The rows span the forms a token a caller did not get from this listing can
    // take: text that is not the encoding at all, a value at the member's published
    // maximum length, a well-formed base64 value too short to carry an
    // authenticator, a value with exactly the SHAPE of a minted token carrying a
    // cursor this listing really issues behind an authenticator the caller made up,
    // and a cursor of ANOTHER collection of the same account.
    let shaped = |authenticator: u8, cursor: &str| {
        let mut bytes = vec![authenticator; AUTHENTICATOR_BYTES];
        bytes.extend_from_slice(cursor.as_bytes());
        ::aws_smithy_types::base64::encode(bytes)
    };
    let rows: &[(&str, String)] = &[
        ("not a token at all", "next-page".to_string()),
        ("the longest token", "a".repeat(4096)),
        (
            "base64 too short to carry an authenticator",
            ::aws_smithy_types::base64::encode([0_u8; 8]),
        ),
        (
            "a minted token's shape over a real cursor",
            shaped(0, "connections:0:1"),
        ),
        (
            "the same cursor behind another authenticator",
            shaped(0xff, "connections:0:1"),
        ),
    ];

    let wire = Wire::new();
    // Something IS stored, so a token that was honoured would be served a page: the
    // refusal cannot be mistaken for an empty account.
    for index in 0..2 {
        create(&wire, "stored", CONNECTION_TYPES[0], index).await;
    }

    let mut cases: Vec<(String, String)> = rows
        .iter()
        .map(|(case, token)| ((*case).to_string(), token.clone()))
        .collect();
    // A cursor the agent-context listing of this same account minted names a
    // position in ANOTHER collection, so it resumes nothing here.
    let agent_context_token = {
        let connection = wire.create_connection("a mapped connection", "mapped-source").await;
        for index in 0..2 {
            let _: context::ops::types::CreateAgentContextOutput = wire
                .served(
                    "stored",
                    "CreateAgentContext",
                    context::ops::types::CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
                    &context::ops::types::CreateAgentContextInput {
                        name: Some(format!("other-collection-{index}")),
                        connection_mappings: vec![crate::context_wire::mapping(&connection.id)],
                        ..Default::default()
                    },
                    200,
                )
                .await;
        }
        wire.list_agent_contexts("another collection", Some(1), None)
            .await
            .next_token
            .unwrap_or_else(|| panic!("case \"another collection\": a further page must be offered"))
    };
    cases.push((
        "a cursor another listing of this account minted".to_string(),
        agent_context_token,
    ));

    for (case, token) in &cases {
        let (status, code, message) = wire
            .refused(
                case,
                "ListConnections",
                LIST_CONNECTIONS_INPUT_SCHEMA,
                &ListConnectionsInput {
                    max_results: None,
                    next_token: Some(token.clone()),
                },
            )
            .await;
        assert_eq!(
            (status, code, message),
            (
                400,
                "ValidationException".to_string(),
                "The nextToken value is not a pagination cursor this operation issued.".to_string()
            ),
            "case {case:?}: a token the listing did not mint names no position to resume from"
        );
    }

    // And the token the listing DID mint is honoured, so the rule above refuses the
    // forged values rather than every value.
    let first = wire.list_connections("the minted token", Some(1), None).await;
    let minted = first
        .next_token
        .clone()
        .unwrap_or_else(|| panic!("case \"the minted token\": a further page must be offered"));
    let second = wire
        .list_connections("the minted token", Some(1), Some(minted))
        .await;
    assert_eq!(
        second.items.len(),
        1,
        "case \"the minted token\": the token this listing issued must resume the walk, got {:?}",
        second.items
    );
    assert!(
        second.items.first().map(|item| item.id.clone())
            != first.items.first().map(|item| item.id.clone()),
        "case \"the minted token\": the second page must not repeat the first entry"
    );
}

/// One stored connection of `connection_type`, named apart from its neighbours.
async fn create(
    wire: &Wire,
    case: &str,
    connection_type: &str,
    index: usize,
) -> CreateConnectionOutput {
    wire.served(
        case,
        "CreateConnection",
        CREATE_CONNECTION_INPUT_SCHEMA,
        &request(connection_type, index),
        200,
    )
    .await
}

/// A `CreateConnection` request for `connection_type` whose name no sibling of the
/// same store shares — `ResourceName`'s pattern is `^[a-zA-Z][a-zA-Z0-9-]*$`.
fn request(connection_type: &str, index: usize) -> CreateConnectionInput {
    CreateConnectionInput {
        name: format!("source-{index}"),
        ..connection_input(connection_type)
    }
}

/// Every member of a summary, as values comparable with the full read's.
#[allow(clippy::type_complexity)]
fn projection(
    summary: &ConnectionSummary,
) -> (
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<f64>,
    Option<f64>,
    Option<String>,
    Vec<Vec<(String, String)>>,
) {
    (
        summary.id.clone(),
        summary.arn.clone(),
        summary.name.clone(),
        summary.r#type.clone(),
        summary.status.clone(),
        summary.created_at.map(seconds),
        summary.updated_at.map(seconds),
        summary
            .data_source
            .as_ref()
            .map(|source| source.location.arn.clone()),
        scope_levels(summary.scope.as_ref()),
    )
}

/// A scope as its selectors' path segments, which is what makes two scopes
/// comparable without the shapes deriving equality.
fn scope_levels(scope: Option<&DataSourceScope>) -> Vec<Vec<(String, String)>> {
    scope
        .and_then(|scope| scope.selectors.clone())
        .unwrap_or_default()
        .iter()
        .map(|selector| {
            selector
                .path
                .iter()
                .map(|segment| (segment.level.clone(), segment.id.clone()))
                .collect()
        })
        .collect()
}
