// SPDX-License-Identifier: CC0-1.0

//! `ListIntermediateTables`: the intermediate tables one membership holds.
//!
//! The rules under test:
//!
//! * the listing reports one summary per stored intermediate table of the membership in the
//!   path, in creation order, projected from the SAME record `GetIntermediateTable` returns and
//!   narrowed to the members `IntermediateTableSummary` declares;
//! * it pages on `maxResults`/`nextToken`, so a page never carries more rows than asked and
//!   resuming on the returned token yields every table exactly once;
//! * it follows state: a membership holding none reports an empty list, a create adds exactly
//!   its own row, and a delete removes it — and a table of another membership is never in it;
//! * a membership nothing was minted for is refused with the sentence this service states a
//!   missing membership in, a `maxResults` outside the declared range and a `nextToken` the
//!   service never handed out are refused with the modelled error for that failure, and a
//!   listing changes nothing a later caller sees.
//!
//! The tables vary what those rules generalise over: tables created with and without a
//! description, a KMS key and a retention, page sizes that divide the set evenly and unevenly
//! plus each published bound of `maxResults`, and memberships holding zero, one and several
//! tables. Every request goes over the wire through the same `MultiServiceRouter` the
//! production router uses.

use serde_json::{json, Value};

use super::cleanrooms_analysis_templates::membership_id;
use super::cleanrooms_collaboration_lifecycle::{account_id, error_code, error_message, Emulator};

/// The published bounds of `ListIntermediateTablesInput$maxResults` (model shape `MaxResults`,
/// range 1..100, from
/// `smithy_query(query="operation",operation="ListIntermediateTables")`).
const MAX_RESULTS_MIN: i64 = 1;
const MAX_RESULTS_MAX: i64 = 100;

/// The members `IntermediateTableSummary` declares (model shape `IntermediateTableSummary`),
/// each of which the full `IntermediateTable` carries under the same name.
const SUMMARY_MEMBERS: [&str; 13] = [
    "id",
    "arn",
    "name",
    "description",
    "membershipArn",
    "membershipId",
    "collaborationArn",
    "collaborationId",
    "createTime",
    "updateTime",
    "status",
    "retentionInDays",
    "analysisRuleTypes",
];

/// Members of the full `IntermediateTable` that `IntermediateTableSummary` does NOT declare
/// (model shapes `IntermediateTable` and `IntermediateTableSummary`).
const MEMBERS_NOT_IN_SUMMARY: [&str; 7] = [
    "kmsKeyArn",
    "populationAnalysisConfiguration",
    "childResources",
    "tableDependencies",
    "intermediateTableVersion",
    "schema",
    "statusReason",
];

/// A membership identifier in the modelled form that no create minted.
const UNMINTED_MEMBERSHIP: &str = "00000000-0000-0000-0000-000000000000";

/// The rows the set below is created from: the name, and whatever optional members of
/// `CreateIntermediateTable` that row states. They differ along what the summary generalises
/// over — whether a description, a KMS key and a retention were stated at all, and where in the
/// published `@range` of `retentionInDays` (1..365) a stated retention sits.
fn create_rows() -> Vec<(&'static str, Value)> {
    vec![
        ("plain table", json!({})),
        (
            "described table",
            json!({ "description": "a table the listing reports" }),
        ),
        (
            "encrypted table",
            json!({
                "description": "",
                "kmsKeyArn": "arn:aws:kms:us-east-1:111122223333:key/listed-key",
            }),
        ),
        ("short retention table", json!({ "retentionInDays": 1 })),
        ("long retention table", json!({ "retentionInDays": 365 })),
    ]
}

impl Emulator {
    async fn post_intermediate_table(&self, membership: &str, body: Value) -> (u16, Value) {
        self.call(
            "POST",
            &format!("/memberships/{membership}/intermediateTables"),
            Some(body),
        )
        .await
    }

    async fn read_intermediate_table(&self, membership: &str, id: &str) -> (u16, Value) {
        self.call(
            "GET",
            &format!("/memberships/{membership}/intermediateTables/{id}"),
            None,
        )
        .await
    }

    async fn remove_intermediate_table(&self, membership: &str, id: &str) -> (u16, Value) {
        self.call(
            "DELETE",
            &format!("/memberships/{membership}/intermediateTables/{id}"),
            None,
        )
        .await
    }

    /// `ListIntermediateTables`, with `query` appended to the path as given.
    async fn list_intermediate_tables(&self, membership: &str, query: &str) -> (u16, Value) {
        self.call(
            "GET",
            &format!("/memberships/{membership}/intermediateTables{query}"),
            None,
        )
        .await
    }
}

/// A `CreateIntermediateTable` body naming `name` and the inline SQL that populates the table,
/// plus whatever `extra` members the row under test carries.
fn create_body(name: &str, extra: Value) -> Value {
    let mut body = json!({
        "name": name,
        "populationAnalysisConfiguration": {
            "sqlParameters": { "queryString": "SELECT a FROM people" }
        },
    });
    if let Value::Object(members) = extra {
        for (key, value) in members {
            body[key] = value;
        }
    }
    body
}

/// Create one intermediate table per row of [`create_rows`] under `membership`, answering the
/// ids in creation order.
async fn create_table_set(emulator: &Emulator, membership: &str) -> Vec<String> {
    let mut created = Vec::new();
    for (name, extra) in create_rows() {
        let (status, body) = emulator
            .post_intermediate_table(membership, create_body(name, extra))
            .await;
        assert_eq!(
            status, 200,
            "setup {name:?}: expected CreateIntermediateTable 200, got {status} with {body}"
        );
        created.push(
            body["intermediateTable"]["id"]
                .as_str()
                .unwrap_or_else(|| panic!("setup {name:?}: no intermediateTable.id in {body}"))
                .to_string(),
        );
    }
    created
}

/// The ids the listing reports for `membership`, walking every page at `max_results`.
async fn listed_ids(emulator: &Emulator, membership: &str, max_results: Option<i64>) -> Vec<String> {
    let case = format!("maxResults={max_results:?}");
    let mut seen: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0;
    loop {
        let query = match (&token, max_results) {
            (Some(t), Some(max)) => format!("?maxResults={max}&nextToken={t}"),
            (Some(t), None) => format!("?nextToken={t}"),
            (None, Some(max)) => format!("?maxResults={max}"),
            (None, None) => String::new(),
        };
        let (status, body) = emulator.list_intermediate_tables(membership, &query).await;
        assert_eq!(
            status, 200,
            "case {case}: expected ListIntermediateTables 200, got {status} with {body}"
        );
        let page = body["intermediateTableSummaries"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case}: no intermediateTableSummaries in {body}"));
        if let Some(max) = max_results {
            assert!(
                page.len() as i64 <= max,
                "case {case}: page carried {} rows, more than asked",
                page.len()
            );
        }
        for summary in page {
            seen.push(
                summary["id"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case}: a summary carried no id: {summary}"))
                    .to_string(),
            );
        }
        token = body
            .get("nextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        pages += 1;
        assert!(
            pages <= 50,
            "case {case}: pagination did not terminate, saw {seen:?}"
        );
        if token.is_none() {
            break;
        }
    }
    seen
}

#[tokio::test]
async fn the_listing_pages_every_stored_table_exactly_once() {
    let emulator = Emulator::new();
    let membership = membership_id(&emulator, "intermediate-table-listing-pages").await;

    // A membership holding none: the required member is present and carries no rows, and a
    // complete page carries no token.
    let (status, body) = emulator.list_intermediate_tables(&membership, "").await;
    assert_eq!(status, 200, "case empty: expected 200, got {status}: {body}");
    assert_eq!(
        body["intermediateTableSummaries"].as_array().map(Vec::len),
        Some(0),
        "case empty: expected an empty intermediateTableSummaries array, got {body}"
    );
    assert!(
        body.get("nextToken").is_none(),
        "case empty: a complete page must carry no nextToken, got {:?}",
        body.get("nextToken")
    );

    let created = create_table_set(&emulator, &membership).await;

    // Rows differ in page size: both published bounds of `maxResults`, a size that divides the
    // set evenly, one that does not, and unpaged.
    for max_results in [
        Some(MAX_RESULTS_MIN),
        Some(2),
        Some(3),
        Some(MAX_RESULTS_MAX),
        None,
    ] {
        let seen = listed_ids(&emulator, &membership, max_results).await;
        assert_eq!(
            seen, created,
            "case maxResults={max_results:?}: paging must yield every intermediate table once, \
             in creation order"
        );
    }
}

#[tokio::test]
async fn each_listed_summary_is_the_stored_table_narrowed_to_the_summary_shape() {
    let emulator = Emulator::new();
    let membership = membership_id(&emulator, "intermediate-table-listing-summary").await;
    let created = create_table_set(&emulator, &membership).await;

    let (status, listed) = emulator.list_intermediate_tables(&membership, "").await;
    assert_eq!(status, 200, "listing failed with {status}: {listed}");
    let summaries = listed["intermediateTableSummaries"]
        .as_array()
        .unwrap_or_else(|| panic!("no intermediateTableSummaries in {listed}"))
        .clone();
    assert_eq!(
        summaries.len(),
        created.len(),
        "expected one summary per created table, got {listed}"
    );

    for summary in &summaries {
        let id = summary["id"]
            .as_str()
            .unwrap_or_else(|| panic!("a summary carried no id: {summary}"));
        let (status, read) = emulator.read_intermediate_table(&membership, id).await;
        assert_eq!(
            status, 200,
            "case {id:?}: the listed table must be readable, got {status} with {read}"
        );
        let stored = &read["intermediateTable"];
        for member in SUMMARY_MEMBERS {
            assert_eq!(
                summary.get(member),
                stored.get(member),
                "case {id:?}: summary {member} must be the stored table's, got {:?} vs {:?}",
                summary.get(member),
                stored.get(member)
            );
        }
        for member in MEMBERS_NOT_IN_SUMMARY {
            assert!(
                summary.get(member).is_none(),
                "case {id:?}: the summary shape declares no {member}, got {:?}",
                summary.get(member)
            );
        }
    }
}

#[tokio::test]
async fn the_listing_follows_every_create_and_delete() {
    let emulator = Emulator::new();
    let membership = membership_id(&emulator, "intermediate-table-listing-follows").await;

    let seen = listed_ids(&emulator, &membership, None).await;
    assert!(
        seen.is_empty(),
        "before any create the listing must be empty, got {seen:?}"
    );

    // Rows: a create at a time, so the reported order is the order the creates happened in.
    let mut expected: Vec<String> = Vec::new();
    for (name, extra) in create_rows() {
        let (status, created) = emulator
            .post_intermediate_table(&membership, create_body(name, extra))
            .await;
        assert_eq!(
            status, 200,
            "case {name:?}: create failed with {status}: {created}"
        );
        expected.push(
            created["intermediateTable"]["id"]
                .as_str()
                .unwrap_or_else(|| panic!("case {name:?}: no intermediateTable.id in {created}"))
                .to_string(),
        );
        let seen = listed_ids(&emulator, &membership, None).await;
        assert_eq!(
            seen, expected,
            "case {name:?}: the listing must report exactly the created tables"
        );
    }

    // A delete removes exactly its own row, and the rest keep their order. Deleting from the
    // middle outwards, so no row is privileged.
    while !expected.is_empty() {
        let gone = expected.remove(expected.len() / 2);
        let (status, body) = emulator
            .remove_intermediate_table(&membership, &gone)
            .await;
        assert_eq!(
            status, 204,
            "case {gone:?}: delete failed with {status}: {body}"
        );
        let seen = listed_ids(&emulator, &membership, None).await;
        assert_eq!(
            seen, expected,
            "case {gone:?}: a deleted intermediate table must leave the listing"
        );
    }
}

#[tokio::test]
async fn the_listing_reports_only_the_tables_of_the_membership_in_the_path() {
    let emulator = Emulator::new();

    // Two memberships of this account, each holding its own tables: a table is a sub-resource of
    // exactly ONE membership, so neither listing reaches the other's rows. The second membership
    // holds fewer tables, so a shared store cannot pass by coincidence.
    let first = membership_id(&emulator, "intermediate-table-listing-scope-a").await;
    let second = membership_id(&emulator, "intermediate-table-listing-scope-b").await;

    let under_first = create_table_set(&emulator, &first).await;
    let mut under_second = Vec::new();
    for name in ["other membership's table", "and another"] {
        let (status, created) = emulator
            .post_intermediate_table(&second, create_body(name, json!({})))
            .await;
        assert_eq!(
            status, 200,
            "setup {name:?}: create failed with {status}: {created}"
        );
        under_second.push(
            created["intermediateTable"]["id"]
                .as_str()
                .unwrap_or_else(|| panic!("setup {name:?}: no intermediateTable.id in {created}"))
                .to_string(),
        );
    }

    for (label, membership, expected) in [
        ("the first membership", &first, &under_first),
        ("the second membership", &second, &under_second),
    ] {
        let seen = listed_ids(&emulator, membership, None).await;
        assert_eq!(
            &seen, expected,
            "case {label:?}: the listing must report exactly that membership's tables"
        );
    }
}

#[tokio::test]
async fn the_listing_refuses_input_the_model_or_the_state_cannot_satisfy() {
    let emulator = Emulator::new();
    let membership = membership_id(&emulator, "intermediate-table-listing-refusals").await;
    let created = create_table_set(&emulator, &membership).await;

    // A membership nothing was minted for reaches no table at all.
    let (status, refused) = emulator
        .list_intermediate_tables(UNMINTED_MEMBERSHIP, "")
        .await;
    assert_eq!(
        status, 404,
        "case an unminted membership: expected HTTP 404, got {status} with {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "ResourceNotFoundException",
        "case an unminted membership: expected a not-found refusal, got {refused}"
    );
    assert_eq!(
        error_message(&refused),
        format!("No such membership: {UNMINTED_MEMBERSHIP} for account {}", account_id()),
        "case an unminted membership: the refusal must name the membership and the account, got \
         {refused}"
    );

    // One past each published bound of `maxResults`.
    for max_results in [MAX_RESULTS_MIN - 1, MAX_RESULTS_MAX + 1] {
        let (status, refused) = emulator
            .list_intermediate_tables(&membership, &format!("?maxResults={max_results}"))
            .await;
        assert_eq!(
            status, 400,
            "case maxResults={max_results}: expected a 400 refusal, got {status} with {refused}"
        );
    }
    // And each bound itself is accepted.
    for max_results in [MAX_RESULTS_MIN, MAX_RESULTS_MAX] {
        let (status, body) = emulator
            .list_intermediate_tables(&membership, &format!("?maxResults={max_results}"))
            .await;
        assert_eq!(
            status, 200,
            "case maxResults={max_results}: a published bound must be accepted, got {status} \
             with {body}"
        );
    }

    // A token the service never handed out: not hex at all, hex of an id no create minted, and
    // the empty token.
    for token in ["not-hex", "6e6f742d612d6b6e6f776e2d6964", ""] {
        let (status, refused) = emulator
            .list_intermediate_tables(&membership, &format!("?nextToken={token}"))
            .await;
        assert_eq!(
            status, 400,
            "case nextToken={token:?}: expected a 400 refusal, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case nextToken={token:?}: expected ValidationException, got {refused}"
        );
    }

    // The refusals left the store exactly where it was, and a listing is a read: repeating it,
    // and paging through it, answers the same rows every time.
    for max_results in [Some(MAX_RESULTS_MIN), Some(2), Some(MAX_RESULTS_MAX), None] {
        let query = match max_results {
            Some(max) => format!("?maxResults={max}"),
            None => String::new(),
        };
        let (_, first) = emulator.list_intermediate_tables(&membership, &query).await;
        let (_, again) = emulator.list_intermediate_tables(&membership, &query).await;
        assert_eq!(
            first, again,
            "case maxResults={max_results:?}: a read must answer the same twice"
        );
        let seen = listed_ids(&emulator, &membership, max_results).await;
        assert_eq!(
            seen, created,
            "case maxResults={max_results:?}: paging through the listing must neither consume it \
             nor change what it holds"
        );
    }
}
