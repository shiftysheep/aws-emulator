// SPDX-License-Identifier: CC0-1.0

//! The two ways a `ListWorkflows` page can come out empty that the rest of this crate's suites
//! do not drive, end to end over the wire this service speaks.
//!
//! RULE: a listing served by this model's workflow plane states the item member its
//! `@paginated` trait binds as the EMPTY ARRAY whenever the page it answers produced no item, so
//! a client paging it reads a page of zero items rather than a member that is not on the wire at
//! all. `src/service/collection_members.rs` applies the rule and
//! `tests/all/workflow_plane_page_items.rs` drives every listing of the plane across it; the two
//! rows here are the ways of reaching an empty `ListWorkflows` page that neither it,
//! `tests/all/collection_member_presence.rs` nor `tests/all/private_workflow_runs.rs` cover:
//!
//! * the `type` filter, the listing's second filter, naming the modelled workflow type no
//!   workflow of the account carries;
//! * the CONTINUATION page of a bounded walk, resumed once the records the walk had left are
//!   gone — the last page a paginator reads, and the one a `page["items"]` read raises on if the
//!   member is not stated.
//!
//! The row form and the two assertions are `workflow_plane_page_items`' own, over the shared
//! `Listing`/`listed` harness `collection_member_presence` owns; the HTTP calls are
//! `private_workflow_runs`'.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::collection_member_presence::listed;
use crate::private_workflow_runs::{create_workflow, created_id, delete_workflow, emulator};
use crate::workflow_plane_page_items::{assert_empty_array, page};

/// A `WorkflowType` no workflow this suite creates carries: `CreateWorkflow` mints PRIVATE
/// workflows, so the `type` filter naming the other modelled value is a lookup that narrows the
/// page to nothing rather than a malformed request.
/// Source: `smithy_query(query="shape", shape="WorkflowType")` -> PRIVATE | READY2RUN.
const UNHELD_WORKFLOW_TYPE: &str = "READY2RUN";

/// The type a workflow this emulator mints carries, the other half of that enumeration.
const CREATED_WORKFLOW_TYPE: &str = "PRIVATE";

/// The output shape every row here is reported in, which with the item member names the member
/// whose empty-page form is asserted.
const LISTING_OUTPUT: &str = "ListWorkflowsResponse";

/// One private workflow of the given name.
async fn workflow_named(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = create_workflow(
        router,
        &json!({
            "requestId": format!("list-workflows-empty-pages-{name}"),
            "name": name,
            "definitionUri": format!("s3://omics-emulator-bucket/{name}.zip"),
        }),
    )
    .await;
    created_id(name, status, &body)
}

/// RULE, through the listing's `type` filter: naming the workflow type the account holds none of
/// states `items` as the empty array, whether the account holds no workflow at all or several of
/// the other type — so what the member carries follows the PAGE and not the registry.
#[tokio::test]
async fn a_type_filter_matching_no_workflow_states_an_empty_array() {
    let router = emulator();

    assert_empty_array(
        &router,
        &page(
            "ListWorkflows by type over an account holding no workflow",
            format!("/workflow?type={UNHELD_WORKFLOW_TYPE}"),
            "items",
            LISTING_OUTPUT,
        ),
    )
    .await;

    workflow_named(&router, "typed-one").await;
    workflow_named(&router, "typed-two").await;

    // The type the account DOES hold reports both, so the filter is doing the narrowing rather
    // than the listing reporting nothing either way.
    let row = page(
        "ListWorkflows by the type the account holds",
        format!("/workflow?type={CREATED_WORKFLOW_TYPE}"),
        "items",
        LISTING_OUTPUT,
    );
    let body = listed(&router, &row).await;
    assert_eq!(
        body.get("items").and_then(Value::as_array).map(Vec::len),
        Some(2),
        "case {:?}: expected both held workflows listed, got {body:?}",
        row.case
    );

    assert_empty_array(
        &router,
        &page(
            "ListWorkflows by a type the account holds none of",
            format!("/workflow?type={UNHELD_WORKFLOW_TYPE}"),
            "items",
            LISTING_OUTPUT,
        ),
    )
    .await;
}

/// RULE, across a paginated WALK: the continuation page a client resumes a bounded listing with
/// states `items` as the empty array when the records the walk had left are gone by the time it
/// resumes.
#[tokio::test]
async fn a_continuation_page_that_produced_nothing_states_an_empty_array() {
    let router = emulator();
    let mut ids = Vec::new();
    for name in ["walked-one", "walked-two"] {
        ids.push(workflow_named(&router, name).await);
    }

    // The first page of a walk bounded to one workflow reports one and issues the token the next
    // page resumes at.
    let first = page(
        "ListWorkflows bounded to one workflow",
        "/workflow?maxResults=1".to_string(),
        "items",
        LISTING_OUTPUT,
    );
    let body = listed(&router, &first).await;
    assert_eq!(
        body.get("items").and_then(Value::as_array).map(Vec::len),
        Some(1),
        "case {:?}: expected the one workflow the bound allows, got {body:?}",
        first.case
    );
    let token = body
        .get("nextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: expected a nextToken while a workflow is left to report, got {body:?}",
                first.case
            )
        })
        .to_string();

    // Every workflow the walk had left is removed before it resumes, so the continuation page
    // produces nothing.
    for id in &ids {
        let (status, body) = delete_workflow(&router, id).await;
        assert_eq!(
            status, 202,
            "case \"DeleteWorkflow\": expected 202, got {status} with {body:?}"
        );
    }
    assert_empty_array(
        &router,
        &page(
            "ListWorkflows resumed once the records the walk had left are gone",
            format!("/workflow?maxResults=1&startingToken={token}"),
            "items",
            LISTING_OUTPUT,
        ),
    )
    .await;
}
