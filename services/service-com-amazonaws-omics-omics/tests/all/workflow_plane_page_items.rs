// SPDX-License-Identifier: CC0-1.0

//! What a listing of this service's WORKFLOW PLANE answers for a page that produced no item,
//! end to end over the wire this service speaks.
//!
//! RULE: a listing served by the workflow plane — the operations this model gives the
//! `workflows-` `@endpoint` host prefix — states the item member its `@paginated` trait binds
//! as the EMPTY ARRAY for a page that produced nothing, so a client paging one of them reads a
//! page of no items rather than a member that is not there. The planes served under another
//! host prefix keep this API's other convention, stating such a member with nothing
//! (`tests/all/collection_member_presence.rs` owns that side).
//!
//! The rows differ along what the rule generalises over: WHICH workflow-plane listing answers
//! (every one this crate serves — account-scoped and resource-scoped, the item member named
//! `items` and the one named `runs`), and WHY the page is empty (nothing held at all, a filter
//! that narrowed it to nothing, or the last record removed).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_omics_omics::service::collection_members::{
    PAGES_STATING_AN_EMPTY_ARRAY, WORKFLOW_PLANE_HOST_PREFIX,
};

// The harness and the model walk this suite shares with the other side of the convention,
// which `collection_member_presence` owns: one `Listing` row form, one `listed` call and one
// derivation of the model's `@paginated` item bindings serve both suites.
use crate::collection_member_presence::{listed, paginated_item_members_of_the_model, Listing};
use crate::private_workflow_runs::{
    call, create_workflow, created_id, emulator, start_run, start_run_body, workflow_for_runs,
};
use crate::run_batches::batch_on_its_own_workflow;
use crate::run_groups::create_group;
use crate::sequence_stores::{create_store, created_store_id};

/// A `TaskStatus` a task of a run this test starts cannot be holding, so the filter naming it
/// narrows that run's task page to nothing.
/// Source: `smithy_query(query="shape", shape="TaskStatus")` -> PENDING | STARTING | RUNNING |
/// STOPPING | COMPLETED | CANCELLED | FAILED.
const UNHELD_TASK_STATUS: &str = "CANCELLED";

/// A `RunId` no run of a batch this test starts carries: the modelled shape is `^[0-9]+$`,
/// len 1..18, so the filter naming it is a lookup rather than a malformed request.
/// Source: `smithy_query(query="operation", operation="ListRunsInBatch")` — the `runId`
/// `@httpQuery` filter.
const UNHELD_RUN_ID: &str = "999999999999";

/// A name no resource this test creates carries, for the `name` filter of every listing that
/// has one.
const UNHELD_NAME: &str = "nothing-here-carries-this-name";

/// One workflow-plane listing of this suite: every row is a `GET` binding carrying its
/// filters in the query string, reported in the item member the row names.
///
/// `pub(crate)` with [`assert_empty_array`], because `list_workflows_empty_pages` drives the two
/// remaining ways a `ListWorkflows` page comes out empty through this same harness rather than a
/// second copy of it.
pub(crate) fn page(case: &'static str, uri: String, item_member: &'static str, output_shape: &'static str) -> Listing {
    Listing {
        case,
        method: "GET",
        uri,
        body: None,
        item_member,
        output_shape,
    }
}

/// Assert the page `row` answered states its item member as the empty array, and that it is the
/// last page of the walk — an empty page has nothing left to resume at, so it carries no
/// `nextToken`.
pub(crate) async fn assert_empty_array(router: &MultiServiceRouter, row: &Listing) {
    let body = listed(router, row).await;
    assert_eq!(
        body.get(row.item_member),
        Some(&json!([])),
        "case {:?}: a page that produced no item states {} as an empty array, got {body:?}",
        row.case,
        row.item_member
    );
    assert!(
        body.get("nextToken").is_none_or(Value::is_null),
        "case {:?}: a page that produced no item is the last page, so it carries no nextToken, \
         got {body:?}",
        row.case
    );
}

/// The item members carried as an empty array that the WORKFLOW PLANE does not account for:
/// a listing of ANOTHER plane whose recorded body carries `[]` for a page that produced
/// nothing is named here, beside the recording that says so, so the derivation below states
/// what the model says about the plane without claiming the plane is the only criterion
/// there can be.
///
/// The two listings of a multipart read-set upload are such listings: both are served under
/// the STORAGE plane's host prefix, and the recorded bodies carry their item member as `[]`
/// for a store whose only upload was aborted or completed, and for a part source nothing was
/// uploaded to. `tests/all/upload_page_empty_arrays.rs` drives both over the wire.
const EMPTY_ARRAY_PAGES_OF_ANOTHER_PLANE: &[&str] = &[
    "com.amazonaws.omics#ListMultipartReadSetUploadsResponse$uploads",
    "com.amazonaws.omics#ListReadSetUploadPartsResponse$parts",
];

/// RULE, on the model: every `@paginated` item binding of the workflow plane is carried as an
/// empty array — so a listing this model later adds to that plane is caught here rather than
/// on the wire — and nothing else is, bar an exception named with the recording for it
/// ([`EMPTY_ARRAY_PAGES_OF_ANOTHER_PLANE`]).
#[test]
fn the_pages_stating_an_empty_array_are_the_models_workflow_plane_listings() {
    let declared = paginated_item_members_of_the_model(Some(WORKFLOW_PLANE_HOST_PREFIX));
    assert!(
        !declared.is_empty(),
        "case {WORKFLOW_PLANE_HOST_PREFIX:?}: the model serves paginated listings under this \
         host prefix"
    );
    for member in &declared {
        assert!(
            PAGES_STATING_AN_EMPTY_ARRAY.contains(&member.as_str()),
            "case {member:?}: every workflow-plane @paginated items binding is carried as an \
             empty array, and this one is not in {PAGES_STATING_AN_EMPTY_ARRAY:?}"
        );
    }
    for member in PAGES_STATING_AN_EMPTY_ARRAY {
        assert!(
            declared.iter().any(|binding| binding == member)
                || EMPTY_ARRAY_PAGES_OF_ANOTHER_PLANE.contains(member),
            "case {member:?}: a member carried as an empty array is a workflow-plane items \
             binding, or an exception named in {EMPTY_ARRAY_PAGES_OF_ANOTHER_PLANE:?} with the \
             recording that says so; the plane's bindings are {declared:?}"
        );
    }
}

/// RULE: every workflow-plane listing states an empty page as an empty array, whether the page
/// is empty because nothing is held at all or because a filter narrowed it to nothing.
///
/// `ListConfigurations` is the one workflow-plane listing not driven here: it is still
/// scaffolded (`src/ops/list_configurations.rs` answers 501), so it has no page to state. The
/// model-derived test above covers its member.
#[tokio::test]
async fn every_workflow_plane_listing_states_an_empty_page_as_an_empty_array() {
    let router = emulator();

    // Nothing held at all: every account-scoped listing of the plane produces a page of
    // nothing.
    let holding_nothing = [
        page(
            "ListWorkflows over an account holding none",
            "/workflow".to_string(),
            "items",
            "ListWorkflowsResponse",
        ),
        page(
            "ListRuns over an account holding none",
            "/run".to_string(),
            "items",
            "ListRunsResponse",
        ),
        page(
            "ListRunGroups over an account holding none",
            "/runGroup".to_string(),
            "items",
            "ListRunGroupsResponse",
        ),
        page(
            "ListRunCaches over an account holding none",
            "/runCache".to_string(),
            "items",
            "ListRunCachesResponse",
        ),
        page(
            "ListBatch over an account holding none",
            "/runBatch".to_string(),
            "items",
            "ListBatchResponse",
        ),
    ];
    for row in &holding_nothing {
        assert_empty_array(&router, row).await;
    }

    // The same listings, now that each registry holds a record of its own, narrowed by a
    // filter that matches nothing: what the member carries follows the PAGE and not the
    // registry.
    let workflow_id = workflow_for_runs(&router, "workflow-plane-pages").await;
    let (status, started) = start_run(
        &router,
        &start_run_body(&workflow_id, "workflow-plane-run", &json!({})),
    )
    .await;
    let run_id = created_id("a run to list the tasks of", status, &started);
    let (status, group) = create_group(
        &router,
        &json!({ "requestId": "workflow-plane-group", "name": "the one group" }),
    )
    .await;
    created_id("the one run group", status, &group);
    let (status, cache) = call(
        &router,
        "POST",
        "/runCache",
        Some(&json!({
            "requestId": "workflow-plane-cache",
            "cacheS3Location": "s3://omics-emulator-cache/pages/",
        })),
    )
    .await;
    created_id("the one run cache", status, &cache);
    let (_, batch_id) = batch_on_its_own_workflow(&router, "workflow plane pages", &["one"]).await;

    let narrowed_to_nothing = [
        page(
            "ListWorkflows narrowed by a name nothing carries",
            format!("/workflow?name={UNHELD_NAME}"),
            "items",
            "ListWorkflowsResponse",
        ),
        page(
            "ListRuns narrowed by a name nothing carries",
            format!("/run?name={UNHELD_NAME}"),
            "items",
            "ListRunsResponse",
        ),
        page(
            "ListRunGroups narrowed by a name nothing carries",
            format!("/runGroup?name={UNHELD_NAME}"),
            "items",
            "ListRunGroupsResponse",
        ),
        page(
            "ListBatch narrowed by a name nothing carries",
            format!("/runBatch?name={UNHELD_NAME}"),
            "items",
            "ListBatchResponse",
        ),
        page(
            "ListWorkflowVersions of a workflow holding no version",
            format!("/workflow/{workflow_id}/version"),
            "items",
            "ListWorkflowVersionsResponse",
        ),
        page(
            "ListRunTasks narrowed by a status no task holds",
            format!("/run/{run_id}/task?status={UNHELD_TASK_STATUS}"),
            "items",
            "ListRunTasksResponse",
        ),
        page(
            "ListRunsInBatch narrowed by a run id the batch does not carry",
            format!("/runBatch/{batch_id}/run?runId={UNHELD_RUN_ID}"),
            "runs",
            "ListRunsInBatchResponse",
        ),
    ];
    for row in &narrowed_to_nothing {
        assert_empty_array(&router, row).await;
    }
}

/// RULE, the other end of it: a page that DID produce items carries them, and the member goes
/// back to the empty array once the record it reported is removed — the listing a client polls
/// to confirm a delete took effect.
#[tokio::test]
async fn a_workflow_plane_page_carries_its_items_until_the_last_record_is_removed() {
    let router = emulator();
    let (status, group) = create_group(
        &router,
        &json!({ "requestId": "the-only-group", "name": "the only group" }),
    )
    .await;
    let group_id = created_id("the only run group", status, &group);

    let listing = page(
        "ListRunGroups holding one",
        "/runGroup".to_string(),
        "items",
        "ListRunGroupsResponse",
    );
    let body = listed(&router, &listing).await;
    assert_eq!(
        body.get("items").and_then(Value::as_array).map(Vec::len),
        Some(1),
        "case {:?}: expected the one group listed, got {body:?}",
        listing.case
    );

    let (status, deleted) = call(&router, "DELETE", &format!("/runGroup/{group_id}"), None).await;
    assert_eq!(
        status, 202,
        "case \"DeleteRunGroup\": expected 202, got {status} with {deleted:?}"
    );
    assert_empty_array(
        &router,
        &page(
            "ListRunGroups after the account's last group is removed",
            "/runGroup".to_string(),
            "items",
            "ListRunGroupsResponse",
        ),
    )
    .await;
}

/// The SCOPE of the rule: a listing of another plane is untouched — its item member is still
/// stated with nothing for a page that produced none, so this is not a blanket "always emit
/// `[]`" rule over every collection this API answers.
#[tokio::test]
async fn a_listing_of_another_plane_still_states_its_item_member_with_nothing() {
    let router = emulator();

    // The storage plane, with nothing held and with a store held: `control-storage-`, not
    // `workflows-`, so the convention is the other one either way.
    let (status, body) = call(&router, "POST", "/sequencestores", Some(&json!({}))).await;
    assert_eq!(
        status, 200,
        "case \"ListSequenceStores over an account holding none\": expected 200, got {status} \
         with {body:?}"
    );
    assert_eq!(
        body.get("sequenceStores"),
        Some(&Value::Null),
        "case \"ListSequenceStores over an account holding none\": expected the member stated \
         with nothing, got {body:?}"
    );

    let (status, created) = create_store(&router, &json!({ "name": "another plane" })).await;
    created_store_id("a store of the storage plane", status, &created);
    let (status, body) = call(
        &router,
        "POST",
        "/sequencestores",
        Some(&json!({ "filter": { "name": UNHELD_NAME } })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"ListSequenceStores narrowed to nothing\": expected 200, got {status} with \
         {body:?}"
    );
    assert_eq!(
        body.get("sequenceStores"),
        Some(&Value::Null),
        "case \"ListSequenceStores narrowed to nothing\": expected the member stated with \
         nothing, got {body:?}"
    );

    // And the workflow plane answering in the same emulator still carries its empty array, so
    // the two conventions hold side by side rather than one replacing the other.
    let (status, workflow) = create_workflow(
        &router,
        &json!({
            "requestId": "another-plane",
            "name": "the one workflow",
            "definitionUri": "s3://omics-emulator-bucket/another-plane.zip",
        }),
    )
    .await;
    created_id("a workflow of the workflow plane", status, &workflow);
    assert_empty_array(
        &router,
        &page(
            "ListWorkflows narrowed to nothing beside the storage plane",
            format!("/workflow?name={UNHELD_NAME}"),
            "items",
            "ListWorkflowsResponse",
        ),
    )
    .await;
}
