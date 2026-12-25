// SPDX-License-Identifier: CC0-1.0

//! What this API's answers carry for a COLLECTION it reports NOTHING in, end to end over the
//! wire this service speaks.
//!
//! RULE: a collection member this API has nothing to report in is stated with NULL, never as
//! an empty array: a page that produced no item states the item member its `@paginated` trait
//! binds with null, and the per-item outcome report of a batch mutation — which every answer
//! of such a call carries — is stated with null when every item succeeded. Which form an empty
//! page takes is the OPERATION's own, so the listings named in `PAGES_STATING_AN_EMPTY_ARRAY`
//! carry their item member as the empty array instead (`tests/all/workflow_plane_page_items.rs`
//! and `tests/all/upload_page_empty_arrays.rs` own that side). Nothing else
//! changes: a map with no entries is still carried as `{}`, and a collection a response echoes
//! back is carried as it was stated.
//!
//! The rows differ along what the rule generalises over: WHICH collection the answer reports
//! (each listing's item member — required and optional, account-scoped and store-scoped, on
//! the `GET` and the `POST` bindings alike — and a batch delete's error report), whether the
//! collection holds nothing or something, and whether the collection is a list or a map.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_omics_omics::service::collection_members::{
    OUTCOME_REPORT_MEMBERS, PAGES_STATING_AN_EMPTY_ARRAY, PAGE_ITEM_MEMBERS,
};

use crate::private_workflow_runs::{call, create_workflow, created_id, emulator};
use crate::read_set_data_reads::form_read_set;
use crate::reference_stores::{create_reference_store, created_reference_store_id};
use crate::resource_tags::list_tags;
use crate::response_member_wire_form::model;
use crate::sequence_stores::{create_store, created_store_id};

/// One FASTQ read, enough for a read set to be formed out of one uploaded part.
const ONE_READ: &[u8] = b"@one\nACGT\n+\nIIII\n";

/// A read set id no store holds: the modelled `ReadSetId` (len 10..36, `^[0-9]+$`) at its
/// minimum width, so the batch delete that names it is refused per id rather than as a
/// malformed request.
/// Source: `smithy_query(query="shape", shape="ReadSetId")`.
const UNHELD_READ_SET_ID: &str = "9999999999";

/// The error `code` a batch delete reports for an id the store holds no read set for — the
/// identity of the modelled error a per-id read of that id answers with.
const READ_SET_NOT_FOUND_CODE: &str = "ResourceNotFoundException";

/// What a page that produced no item states its item member with: the null this API states a
/// collection it reports nothing in with, or the empty array the listings of
/// [`PAGES_STATING_AN_EMPTY_ARRAY`] carry.
fn stated_by_an_empty_page(output_shape: &str, item_member: &str) -> Value {
    let id = format!("com.amazonaws.omics#{output_shape}${item_member}");
    if PAGES_STATING_AN_EMPTY_ARRAY.contains(&id.as_str()) {
        json!([])
    } else {
        Value::Null
    }
}

/// One listing of this API: how the row is reported in a failure, the request that drives it
/// and the member its page of items is carried in.
///
/// `pub(crate)` with its fields, because `workflow_plane_page_items` drives the workflow
/// plane's listings through this same harness rather than a second copy of it.
pub(crate) struct Listing {
    pub(crate) case: &'static str,
    pub(crate) method: &'static str,
    pub(crate) uri: String,
    /// The request body, for the bindings that carry a filter in one; `None` for the `GET`
    /// bindings, which carry every parameter in the query string.
    pub(crate) body: Option<Value>,
    pub(crate) item_member: &'static str,
    /// The output shape the page is reported in, which with `item_member` names the member
    /// whose empty-page form is asserted.
    pub(crate) output_shape: &'static str,
}

/// The status and the body of one listing, after asserting it answered 200.
pub(crate) async fn listed(router: &MultiServiceRouter, row: &Listing) -> Value {
    let (status, body) = call(router, row.method, &row.uri, row.body.as_ref()).await;
    assert_eq!(
        status, 200,
        "case {:?}: expected HTTP 200 from the listing, got {status} with {body:?}",
        row.case
    );
    body
}

/// Every account-scoped listing of this API, which an emulator holding nothing reports an
/// empty page from.
///
/// Source: `smithy_query(query="operation", operation="ListSequenceStores,ListReferenceStores,
/// ListWorkflows,ListRuns,ListRunGroups,ListRunCaches")` — the http binding of each and the
/// `@paginated` items member it reports its page in (`sequenceStores`/`referenceStores` are
/// `@required`, the four `items` members are not, so both sides of that annotation are here).
fn account_listings() -> Vec<Listing> {
    vec![
        Listing {
            case: "ListSequenceStores",
            method: "POST",
            uri: "/sequencestores".to_string(),
            body: Some(json!({})),
            item_member: "sequenceStores",
            output_shape: "ListSequenceStoresResponse",
        },
        Listing {
            case: "ListReferenceStores",
            method: "POST",
            uri: "/referencestores".to_string(),
            body: Some(json!({})),
            item_member: "referenceStores",
            output_shape: "ListReferenceStoresResponse",
        },
        Listing {
            case: "ListWorkflows",
            method: "GET",
            uri: "/workflow".to_string(),
            body: None,
            item_member: "items",
            output_shape: "ListWorkflowsResponse",
        },
        Listing {
            case: "ListRuns",
            method: "GET",
            uri: "/run".to_string(),
            body: None,
            item_member: "items",
            output_shape: "ListRunsResponse",
        },
        Listing {
            case: "ListRunGroups",
            method: "GET",
            uri: "/runGroup".to_string(),
            body: None,
            item_member: "items",
            output_shape: "ListRunGroupsResponse",
        },
        Listing {
            case: "ListRunCaches",
            method: "GET",
            uri: "/runCache".to_string(),
            body: None,
            item_member: "items",
            output_shape: "ListRunCachesResponse",
        },
    ]
}

/// Every listing of the read sets, jobs and uploads one sequence store holds.
///
/// Source: `smithy_query(query="operation", operation="ListReadSets,ListReadSetImportJobs,
/// ListReadSetActivationJobs,ListReadSetExportJobs,ListMultipartReadSetUploads")` — each is a
/// `POST` under `/sequencestore/{sequenceStoreId}` and reports its page in the member named
/// here.
fn store_listings(store: &str) -> Vec<Listing> {
    vec![
        Listing {
            case: "ListReadSets",
            method: "POST",
            uri: format!("/sequencestore/{store}/readsets"),
            body: Some(json!({})),
            item_member: "readSets",
            output_shape: "ListReadSetsResponse",
        },
        Listing {
            case: "ListReadSetImportJobs",
            method: "POST",
            uri: format!("/sequencestore/{store}/importjobs"),
            body: Some(json!({})),
            item_member: "importJobs",
            output_shape: "ListReadSetImportJobsResponse",
        },
        Listing {
            case: "ListReadSetActivationJobs",
            method: "POST",
            uri: format!("/sequencestore/{store}/activationjobs"),
            body: Some(json!({})),
            item_member: "activationJobs",
            output_shape: "ListReadSetActivationJobsResponse",
        },
        Listing {
            case: "ListReadSetExportJobs",
            method: "POST",
            uri: format!("/sequencestore/{store}/exportjobs"),
            body: Some(json!({})),
            item_member: "exportJobs",
            output_shape: "ListReadSetExportJobsResponse",
        },
        Listing {
            case: "ListMultipartReadSetUploads",
            method: "POST",
            uri: format!("/sequencestore/{store}/uploads"),
            body: Some(json!({})),
            item_member: "uploads",
            output_shape: "ListMultipartReadSetUploadsResponse",
        },
    ]
}

/// Every listing of what one REFERENCE store holds — the other store-scoped family of the
/// storage plane, whose item members the same convention covers.
///
/// Source: `smithy_query(query="operation", operation="ListReferences,
/// ListReferenceImportJobs")` — each is a `POST` under `/referencestore/{referenceStoreId}`
/// and reports its page in the member named here (`references` is `@required`, `importJobs`
/// is not, so both sides of that annotation are covered for this family too).
fn reference_store_listings(store: &str) -> Vec<Listing> {
    vec![
        Listing {
            case: "ListReferences",
            method: "POST",
            uri: format!("/referencestore/{store}/references"),
            body: Some(json!({})),
            item_member: "references",
            output_shape: "ListReferencesResponse",
        },
        Listing {
            case: "ListReferenceImportJobs",
            method: "POST",
            uri: format!("/referencestore/{store}/importjobs"),
            body: Some(json!({})),
            item_member: "importJobs",
            output_shape: "ListReferenceImportJobsResponse",
        },
    ]
}

/// RULE (the other side of the convention): a listing of [`PAGES_STATING_AN_EMPTY_ARRAY`]
/// carries its item member as the EMPTY ARRAY for a page that produced nothing, so a client
/// paging it reads a page of no items rather than a member that is not there.
///
/// The rows differ along what the rule generalises over: WHICH of those listings answers,
/// whether the page is empty because the collection is or because a filter narrowed it to
/// nothing, and whether anything is held at the time.
#[tokio::test]
async fn a_workflow_plane_listing_carries_an_empty_array_for_a_page_of_nothing() {
    let router = emulator();

    // An account holding no workflow at all.
    let body = listed(
        &router,
        &Listing {
            case: "ListWorkflows over an account holding none",
            method: "GET",
            uri: "/workflow".to_string(),
            body: None,
            item_member: "items",
            output_shape: "ListWorkflowsResponse",
        },
    )
    .await;
    assert_eq!(
        body.get("items"),
        Some(&json!([])),
        "case \"ListWorkflows over an account holding none\": expected an empty items array, \
         got {body:?}"
    );

    let (status, created) = create_workflow(
        &router,
        &json!({
            "requestId": "empty-array-pages",
            "name": "the one workflow",
            "definitionUri": "s3://omics-emulator-bucket/workflow.zip",
        }),
    )
    .await;
    let workflow_id = created_id("the one workflow", status, &created);

    // A name filter nothing matches, while the account does hold a workflow: what the member
    // carries follows the PAGE and not the account.
    let body = listed(
        &router,
        &Listing {
            case: "ListWorkflows narrowed to nothing",
            method: "GET",
            uri: "/workflow?name=no-workflow-carries-this-name".to_string(),
            body: None,
            item_member: "items",
            output_shape: "ListWorkflowsResponse",
        },
    )
    .await;
    assert_eq!(
        body.get("items"),
        Some(&json!([])),
        "case \"ListWorkflows narrowed to nothing\": expected an empty items array, got {body:?}"
    );

    // A workflow holding no version of its own.
    let body = listed(
        &router,
        &Listing {
            case: "ListWorkflowVersions of a workflow holding none",
            method: "GET",
            uri: format!("/workflow/{workflow_id}/version"),
            body: None,
            item_member: "items",
            output_shape: "ListWorkflowVersionsResponse",
        },
    )
    .await;
    assert_eq!(
        body.get("items"),
        Some(&json!([])),
        "case \"ListWorkflowVersions of a workflow holding none\": expected an empty items \
         array, got {body:?}"
    );

    // And a page that DOES produce items still carries them.
    let body = listed(
        &router,
        &Listing {
            case: "ListWorkflows holding one",
            method: "GET",
            uri: "/workflow".to_string(),
            body: None,
            item_member: "items",
            output_shape: "ListWorkflowsResponse",
        },
    )
    .await;
    assert_eq!(
        body.get("items").and_then(Value::as_array).map(Vec::len),
        Some(1),
        "case \"ListWorkflows holding one\": expected the one workflow listed, got {body:?}"
    );
}

#[tokio::test]
async fn a_listing_states_its_item_member_with_nothing_when_its_page_produced_none() {
    let router = emulator();
    // An emulator holding nothing: every account-scoped listing produces a page of nothing.
    for row in account_listings() {
        let body = listed(&router, &row).await;
        assert_eq!(
            body.get(row.item_member),
            Some(&stated_by_an_empty_page(row.output_shape, row.item_member)),
            "case {:?}: a page that produced no item states {} as this operation does, got \
             {body:?}",
            row.case,
            row.item_member
        );
    }

    // A store holds no read set, no job and no upload of its own when it is created, so each
    // store-scoped listing produces a page of nothing as well.
    let (status, body) = create_store(&router, &json!({ "name": "empty collections" })).await;
    let store = created_store_id("a store for the store-scoped listings", status, &body);
    for row in store_listings(&store) {
        let body = listed(&router, &row).await;
        assert_eq!(
            body.get(row.item_member),
            Some(&stated_by_an_empty_page(row.output_shape, row.item_member)),
            "case {:?}: a page that produced no item states {} as this operation does, got \
             {body:?}",
            row.case,
            row.item_member
        );
    }

    // A freshly created REFERENCE store holds neither a reference nor an import job of its
    // own, so each listing of that family produces a page of nothing too.
    let (status, body) =
        create_reference_store(&router, &json!({ "name": "empty reference collections" })).await;
    let reference_store = created_reference_store_id(
        "a reference store for the store-scoped listings",
        status,
        &body,
    );
    for row in reference_store_listings(&reference_store) {
        let body = listed(&router, &row).await;
        assert_eq!(
            body.get(row.item_member),
            Some(&stated_by_an_empty_page(row.output_shape, row.item_member)),
            "case {:?}: a page that produced no item states {} as this operation does, got \
             {body:?}",
            row.case,
            row.item_member
        );
    }
}

#[tokio::test]
async fn a_listing_states_the_items_of_a_page_that_holds_some() {
    let router = emulator();
    let (status, body) = create_store(&router, &json!({ "name": "held collections" })).await;
    let store = created_store_id("a store to list", status, &body);
    let (status, body) =
        create_reference_store(&router, &json!({ "name": "held reference store" })).await;
    created_reference_store_id("a reference store to list", status, &body);
    let read_set = form_read_set(
        &router,
        "a read set to list",
        &store,
        &[("SOURCE1", 1, ONE_READ.to_vec())],
    )
    .await;

    // The same members, now that each collection holds something: present, an array, and
    // carrying every record created above — the two account-scoped stores and the one read
    // set the store holds.
    let rows: Vec<Listing> = account_listings()
        .into_iter()
        .filter(|row| matches!(row.case, "ListSequenceStores" | "ListReferenceStores"))
        .chain(std::iter::once(Listing {
            case: "ListReadSets",
            method: "POST",
            uri: format!("/sequencestore/{store}/readsets"),
            body: Some(json!({})),
            item_member: "readSets",
            output_shape: "ListReadSetsResponse",
        }))
        .collect();
    for row in rows {
        let body = listed(&router, &row).await;
        let items = body
            .get(row.item_member)
            .and_then(Value::as_array)
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: a page that holds something states its {} member, got {body:?}",
                    row.case, row.item_member
                )
            });
        assert_eq!(
            items.len(),
            1,
            "case {:?}: expected the one record created, got {body:?}",
            row.case
        );
    }

    // A filter that matches no read set the store holds produces a page of nothing again, so
    // what the member carries follows the PAGE and not the store.
    let body = listed(
        &router,
        &Listing {
            case: "ListReadSets filtered to nothing",
            method: "POST",
            uri: format!("/sequencestore/{store}/readsets"),
            body: Some(json!({ "filter": { "name": "no read set carries this name" } })),
            item_member: "readSets",
            output_shape: "ListReadSetsResponse",
        },
    )
    .await;
    assert_eq!(
        body.get("readSets"),
        Some(&Value::Null),
        "case \"ListReadSets filtered to nothing\": a filtered-out page states readSets with \
         nothing, got {body:?}"
    );
    assert!(
        !read_set.is_empty(),
        "case \"a read set to list\": the read set formed above carries an id, got {read_set:?}"
    );
}

/// One account-scoped listing of the reference stores, narrowed by the `filter` the request
/// carries in its body.
///
/// Source: `smithy_query(query="operation", operation="ListReferenceStores")` — `POST
/// /referencestores`, whose page is reported in the `@required` `referenceStores` member and
/// whose `filter` (`ReferenceStoreFilter`: name, createdAfter, createdBefore) rides in the
/// request body.
fn filtered_reference_stores(case: &'static str, filter: Value) -> Listing {
    Listing {
        case,
        method: "POST",
        uri: "/referencestores".to_string(),
        body: Some(json!({ "filter": filter })),
        item_member: "referenceStores",
        output_shape: "ListReferenceStoresResponse",
    }
}

/// What one page carried in its item member: the `id` of every item it produced, in order,
/// and nothing at all for a page that produced none.
fn assert_page_items(case: &str, member: &str, expected: &[&str], body: &Value) {
    if expected.is_empty() {
        assert_eq!(
            body.get(member),
            Some(&Value::Null),
            "case {case:?}: a page that produced no item states {member} with nothing, got \
             {body:?}"
        );
        return;
    }
    let items = body
        .get(member)
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!("case {case:?}: a page that produced items states {member}, got {body:?}")
        });
    let ids: Vec<&str> = items
        .iter()
        .map(|item| item.get("id").and_then(Value::as_str).unwrap_or("<no id>"))
        .collect();
    assert_eq!(
        ids, expected,
        "case {case:?}: expected the items {expected:?}, got {body:?}"
    );
}

/// RULE: what a listing's item member carries follows the PAGE and not the registry — a page
/// a filter produced no item for states the member with nothing even while the registry holds
/// stores, and a page that produced items states them.
///
/// The rows differ along what the rule generalises over: which filter member narrows the page
/// (a name, an instant bound, no filter at all), whether the filter matches, and what the
/// registry holds at the time (nothing, two stores, one left after a delete).
#[tokio::test]
async fn a_filtered_listing_states_its_item_member_by_what_the_page_produced() {
    let router = emulator();
    // A name no store is ever created under, so the filter naming it matches nothing whatever
    // the registry holds.
    let unheld_name = "no reference store carries this name";
    // An instant no stored store's creation time can fall after, so the bound filters the
    // whole registry out without naming any store.
    let after_everything = "2100-01-01T00:00:00Z";

    // An account holding nothing: the filtered page produces no item.
    let body = listed(
        &router,
        &filtered_reference_stores(
            "a filtered listing of an account holding nothing",
            json!({ "name": unheld_name }),
        ),
    )
    .await;
    assert_page_items(
        "a filtered listing of an account holding nothing",
        "referenceStores",
        &[],
        &body,
    );

    // Two stores, each under its own name.
    let first_name = "the filtered cohort";
    let second_name = "another cohort";
    let (status, body) = create_reference_store(
        &router,
        &json!({ "name": first_name, "clientToken": "presence-first" }),
    )
    .await;
    let first = created_reference_store_id("the store the filter selects", status, &body);
    let (status, body) = create_reference_store(
        &router,
        &json!({ "name": second_name, "clientToken": "presence-second" }),
    )
    .await;
    let second = created_reference_store_id("the store the filter leaves out", status, &body);

    // (the row, the filter, the ids the page produces)
    let rows: Vec<(&'static str, Value, Vec<&str>)> = vec![
        (
            "a name the registry holds",
            json!({ "name": first_name }),
            vec![first.as_str()],
        ),
        (
            "the other name the registry holds",
            json!({ "name": second_name }),
            vec![second.as_str()],
        ),
        (
            "a name no store carries, with stores held",
            json!({ "name": unheld_name }),
            vec![],
        ),
        (
            "an instant bound no store falls inside",
            json!({ "createdAfter": after_everything }),
            vec![],
        ),
        (
            "a filter naming no member",
            json!({}),
            vec![first.as_str(), second.as_str()],
        ),
    ];
    for (case, filter, expected) in rows {
        let body = listed(&router, &filtered_reference_stores(case, filter)).await;
        assert_page_items(case, "referenceStores", &expected, &body);
    }

    // The store the name filter selected is deleted: the SAME filter now produces no item,
    // while the listing the other store still answers carries it.
    let (status, body) = call(
        &router,
        "DELETE",
        &format!("/referencestore/{first}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"delete the selected store\": expected HTTP 200 from DeleteReferenceStore, got \
         {status} with {body:?}"
    );
    let body = listed(
        &router,
        &filtered_reference_stores(
            "the name of a deleted store",
            json!({ "name": first_name }),
        ),
    )
    .await;
    assert_page_items(
        "the name of a deleted store",
        "referenceStores",
        &[],
        &body,
    );
    let body = listed(
        &router,
        &filtered_reference_stores("the store that is left", json!({})),
    )
    .await;
    assert_page_items(
        "the store that is left",
        "referenceStores",
        &[second.as_str()],
        &body,
    );
}

#[tokio::test]
async fn a_batch_delete_states_its_error_report_with_nothing_when_every_id_was_deleted() {
    let router = emulator();
    let (status, body) = create_store(&router, &json!({ "name": "batch deleted" })).await;
    let store = created_store_id("a store to delete read sets from", status, &body);

    // (the row, the ids the delete names, the per-id failures the report carries)
    let rows: &[(&str, bool, bool, &[&str])] = &[
        // Every id named was deleted: the report is stated, holding nothing.
        ("one id, deleted", true, false, &[]),
        // An id the store holds no read set for is the one failure a delete reports.
        ("one id nothing holds", false, true, &[UNHELD_READ_SET_ID]),
        // A partial delete reports exactly the id it could not delete.
        (
            "one deleted and one nothing holds",
            true,
            true,
            &[UNHELD_READ_SET_ID],
        ),
    ];
    for (case, holds_a_read_set, names_an_unheld_id, expected_failures) in rows {
        let mut ids: Vec<String> = Vec::new();
        if *holds_a_read_set {
            ids.push(
                form_read_set(
                    &router,
                    case,
                    &store,
                    &[("SOURCE1", 1, ONE_READ.to_vec())],
                )
                .await,
            );
        }
        if *names_an_unheld_id {
            ids.push(UNHELD_READ_SET_ID.to_string());
        }
        let (status, body) = call(
            &router,
            "POST",
            &format!("/sequencestore/{store}/readset/batch/delete"),
            Some(&json!({ "ids": ids })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from BatchDeleteReadSet, got {status} with {body:?}"
        );
        let reported = body
            .as_object()
            .unwrap_or_else(|| panic!("case {case:?}: expected a JSON object, got {body:?}"));
        assert!(
            reported.contains_key("errors"),
            "case {case:?}: every answer states the errors member, got {body:?}"
        );
        if expected_failures.is_empty() {
            assert_eq!(
                reported.get("errors"),
                Some(&Value::Null),
                "case {case:?}: a report holding nothing is stated with nothing, got {body:?}"
            );
            continue;
        }
        let failures = reported
            .get("errors")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: expected an errors array, got {body:?}"));
        let failed_ids: Vec<&str> = failures
            .iter()
            .map(|failure| {
                failure
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| panic!("case {case:?}: a failure carried no id: {failure:?}"))
            })
            .collect();
        assert_eq!(
            failed_ids, *expected_failures,
            "case {case:?}: expected the ids {expected_failures:?} reported, got {body:?}"
        );
        for failure in failures {
            assert_eq!(
                failure.get("code").and_then(Value::as_str),
                Some(READ_SET_NOT_FOUND_CODE),
                "case {case:?}: expected the not-found code on each failure, got {failure:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_collection_this_api_is_not_reporting_nothing_in_is_carried_as_it_is() {
    let router = emulator();
    // A resource created with no tags: the tag map is a MAP the service holds, so it is
    // carried with no entries rather than with null — which is what tells this rule from one
    // about every empty collection.
    let (status, body) = create_store(&router, &json!({ "name": "untagged" })).await;
    created_store_id("an untagged store", status, &body);
    let arn = body
        .get("arn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the created store carried no arn, got {body:?}"))
        .to_string();

    let (status, body) =
        create_reference_store(&router, &json!({ "name": "untagged reference store" })).await;
    created_reference_store_id("an untagged reference store", status, &body);
    let reference_arn = body
        .get("arn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the created reference store carried no arn, got {body:?}"))
        .to_string();

    // (the row, the resource whose tags are read) — two resource kinds, each created with no
    // tag at all.
    let rows: &[(&str, &str)] = &[
        ("a sequence store", &arn),
        ("a reference store", &reference_arn),
    ];
    for (case, resource) in rows {
        let (status, body) = list_tags(&router, resource).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from ListTagsForResource, got {status} with \
             {body:?}"
        );
        assert_eq!(
            body.get("tags"),
            Some(&json!({})),
            "case {case:?}: a resource carrying no tag reports an empty map, got {body:?}"
        );
    }

    // A LIST the request itself stated, echoed back by the answer: the caller stated the
    // empty list, so the answer carries that list rather than the null a collection the
    // service reports nothing in is stated with.
    // Source: the `propagatedSetLevelTags` member of `CreateSequenceStoreRequest`
    // (`TagKeyList`, len 0..50 — the empty list is a value of it).
    let rows: &[(&str, Value)] = &[
        ("no key at all", json!([])),
        ("one key", json!(["cohort"])),
    ];
    for (case, stated) in rows {
        let (status, body) = create_store(
            &router,
            &json!({ "name": format!("echoed {case}"), "propagatedSetLevelTags": stated }),
        )
        .await;
        created_store_id(case, status, &body);
        assert_eq!(
            body.get("propagatedSetLevelTags"),
            Some(stated),
            "case {case:?}: a stated collection is echoed as it was stated, got {body:?}"
        );
    }
}

/// Every `@paginated` `items` binding the shipped model declares, as the absolute member id
/// of the output shape's member: `"<output shape>$<items>"`.
///
/// `served_under` narrows the walk to the operations the model gives that `@endpoint` host
/// prefix — the PLANE a listing is served on, which is what decides the convention its empty
/// page follows (`workflow_plane_page_items` reads the workflow plane's own side of it).
pub(crate) fn paginated_item_members_of_the_model(served_under: Option<&str>) -> Vec<String> {
    let model = model();
    let shapes = model
        .get("shapes")
        .and_then(Value::as_object)
        .expect("the model declares shapes");
    let mut members: Vec<String> = Vec::new();
    for shape in shapes.values() {
        if shape.get("type") != Some(&json!("operation")) {
            continue;
        }
        if let Some(host_prefix) = served_under {
            let served_here = shape
                .get("traits")
                .and_then(|traits| traits.get("smithy.api#endpoint"))
                .and_then(|endpoint| endpoint.get("hostPrefix"))
                .and_then(Value::as_str)
                == Some(host_prefix);
            if !served_here {
                continue;
            }
        }
        let Some(items) = shape
            .get("traits")
            .and_then(|traits| traits.get("smithy.api#paginated"))
            .and_then(|paginated| paginated.get("items"))
            .and_then(Value::as_str)
        else {
            continue;
        };
        let output = shape
            .get("output")
            .and_then(|output| output.get("target"))
            .and_then(Value::as_str)
            .expect("a paginated operation declares an output shape");
        members.push(format!("{output}${items}"));
    }
    members.sort();
    members.dedup();
    members
}

#[test]
fn the_page_item_members_are_the_models_own_paginated_item_bindings() {
    let declared = paginated_item_members_of_the_model(None);
    let mut taken: Vec<String> = PAGE_ITEM_MEMBERS.iter().map(|id| (*id).to_string()).collect();
    taken.sort();
    assert_eq!(
        taken, declared,
        "the member ids the codec keys on are the model's own @paginated items bindings: \
         expected {declared:?}, got {taken:?}"
    );
}

#[test]
fn every_member_stated_with_nothing_is_a_list_this_model_declares() {
    let model = model();
    let shapes = model
        .get("shapes")
        .and_then(Value::as_object)
        .expect("the model declares shapes");
    for id in PAGE_ITEM_MEMBERS.iter().chain(OUTCOME_REPORT_MEMBERS) {
        let (shape_id, member_name) = id
            .split_once('$')
            .unwrap_or_else(|| panic!("case {id:?}: an absolute member id names its shape"));
        let member = shapes
            .get(shape_id)
            .and_then(|shape| shape.get("members"))
            .and_then(|members| members.get(member_name))
            .unwrap_or_else(|| panic!("case {id:?}: the model declares this member"));
        let target = member
            .get("target")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {id:?}: the member names a target shape"));
        assert_eq!(
            shapes.get(target).and_then(|shape| shape.get("type")),
            Some(&json!("list")),
            "case {id:?}: a member stated with nothing targets a list, got {target:?}"
        );
    }
}
