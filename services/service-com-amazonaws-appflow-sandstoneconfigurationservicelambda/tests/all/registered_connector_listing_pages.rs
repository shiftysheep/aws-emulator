// SPDX-License-Identifier: CC0-1.0

//! How `ListConnectors` PAGES over the connectors it publishes, end to end over HTTP — what
//! `connector_registration_lifecycle.rs` leaves open, which is a listing longer than one page
//! may carry.
//!
//! RULE: this listing serves at most the page the request asks for in `maxResults`, issuing a
//! cursor exactly while connectors are left over, so following the cursors reports every
//! connector the listing publishes once — the catalog Amazon Web Services manages and then the
//! account's own registrations, in the order of the label each is keyed under — whatever the
//! page size; a request that names no page size is served the whole listing in one answer, with
//! no cursor. A `maxResults` outside the modelled range (`smithy_query(query="operation",
//! operation="ListConnectors")`: `MaxResults`, range 1..100) is no page size at all and is
//! refused with the modelled `ValidationException` (HTTP 400) instead of being served.
//!
//! The rows differ along what the rule generalises over: the page size, spanning both published
//! bounds of `MaxResults` and one value past each, and the request that names none.
//!
//! The harness (`call`, `Answer`) is the one `flow_lifecycle` drives the service with, so these
//! cases reach the service exactly the way a client does.

use serde_json::{json, Value};
use service_com_amazonaws_appflow_sandstoneconfigurationservicelambda::state::{
    managed_connector_catalog, MAX_PAGE_SIZE, MIN_PAGE_SIZE,
};
use smithy_server_runtime::MultiServiceRouter;

use super::flow_lifecycle::{appflow, call};

/// The HTTP bindings of the two operations these cases drive
/// (`smithy_query(query="operation", operation="RegisterConnector,ListConnectors")`: POST, each
/// on its own URI).
const REGISTER_CONNECTOR: &str = "/register-connector";
const LIST_CONNECTORS: &str = "/list-connectors";

/// The one provisioning type the model declares
/// (`smithy_query(query="shape", shape="ConnectorProvisioningType")`: `LAMBDA`).
const LAMBDA: &str = "LAMBDA";

/// The label the `index`th fixture registration is held under. Zero padded, so the order the
/// labels sort in is the order these are numbered in, and every label satisfies `ConnectorLabel`
/// (`smithy_query(query="shape", shape="ConnectorLabel")`: `^[a-zA-Z0-9][\w!@#.-]+$`).
fn fixture_label(index: usize) -> String {
    format!("Fixture.Connector-{index:03}")
}

/// The `connectorLabel` of every connector the listing publishes once the fixtures are
/// registered, in the order it publishes them: the catalog Amazon Web Services manages, then
/// the account's registrations in the order of the label each is keyed under.
fn every_published_label(fixture_labels: &[String]) -> Vec<String> {
    managed_connector_catalog()
        .into_iter()
        .filter_map(|detail| detail.connector_label)
        .chain(fixture_labels.iter().cloned())
        .collect()
}

/// Register `count` connectors, as a client deploying each one does, and answer their labels in
/// the order a listing reports them (the order of the label each is keyed under).
async fn register_fixtures(router: &MultiServiceRouter, count: usize) -> Vec<String> {
    let mut labels: Vec<String> = Vec::with_capacity(count);
    for index in 0..count {
        let label = fixture_label(index);
        let registered = call(
            router,
            REGISTER_CONNECTOR,
            &json!({
                "connectorLabel": label,
                "description": format!("Fixture connector {index}"),
                "connectorProvisioningType": LAMBDA,
                "connectorProvisioningConfig": {
                    "lambda": {
                        "lambdaArn": format!(
                            "arn:aws:lambda:us-east-1:000000000000:function:fixture-{index:03}"
                        ),
                    },
                },
            }),
        )
        .await;
        assert!(
            registered.is_ok(),
            "case {label:?}: expected the register to be served, got {registered:?}"
        );
        labels.push(label);
    }
    labels.sort();
    labels
}

/// The `connectorLabel` of every entry of one page, in the order the page carries them.
fn page_labels(connectors: &Value) -> Vec<String> {
    connectors
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|detail| {
            detail
                .get("connectorLabel")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect()
}

/// Follow the listing's cursors to the end for `max_results`, answering the labels reported and
/// the size of each page, so a case can judge both what the listing reports and how it was cut
/// into pages.
async fn listed_pages(
    router: &MultiServiceRouter,
    case: &str,
    max_results: Option<i64>,
) -> (Vec<String>, Vec<usize>) {
    let mut listed: Vec<String> = Vec::new();
    let mut sizes: Vec<usize> = Vec::new();
    let mut next_token: Option<String> = None;
    loop {
        let mut body = json!({});
        if let Some(max_results) = max_results {
            body["maxResults"] = json!(max_results);
        }
        if let Some(token) = &next_token {
            body["nextToken"] = json!(token);
        }
        let answer = call(router, LIST_CONNECTORS, &body).await;
        assert!(
            answer.is_ok(),
            "case {case:?}: expected HTTP 200 from the listing, got {answer:?}"
        );
        let page = page_labels(answer.get("connectors"));
        sizes.push(page.len());
        listed.extend(page);
        // A page is served only while the cursor the previous one issued resolves, and the
        // listing of a bounded store ends: a cursor that kept being issued would loop here
        // forever, so the count of pages is bounded by one page per registration plus the
        // last one.
        assert!(
            sizes.len() <= listed.len() + 1,
            "case {case:?}: the listing issued a cursor past its own end, pages {sizes:?}"
        );
        match answer.get("nextToken").as_str() {
            Some(token) => next_token = Some(token.to_string()),
            None => break,
        }
    }
    (listed, sizes)
}

/// A request that names no `maxResults` asks for no page at all: the whole listing is served in
/// one answer and no cursor is issued, however many connectors it carries.
#[tokio::test]
async fn a_request_naming_no_page_size_is_served_the_whole_listing() {
    let router = appflow();
    // Registrations beyond a listing already longer than the page the model names as a default
    // for a paginated operation, so an answer that applied such a default would be seen to apply
    // it: it would report more than one page and a cursor.
    let fixture_labels = register_fixtures(&router, 3).await;
    let every_label = every_published_label(&fixture_labels);

    let (listed, sizes) = listed_pages(&router, "maxResults absent", None).await;
    assert_eq!(
        sizes,
        vec![every_label.len()],
        "case \"maxResults absent\": expected the whole listing in one answer, got pages \
         {sizes:?}"
    );
    assert_eq!(
        listed, every_label,
        "case \"maxResults absent\": expected every connector once, the managed catalog before \
         the registrations, got {listed:?}"
    );
}

/// The listing honours each published bound of `maxResults`, and the page size decides only how
/// the listing is cut: every page size reports the same connectors, once each, in the order the
/// listing publishes them.
#[tokio::test]
async fn each_published_page_size_reports_the_same_connectors() {
    let router = appflow();
    // More registrations than the smallest page admits and fewer than the largest, so the bounds
    // are told apart: the minimum pages the listing one at a time, the maximum serves it in as
    // few pages as the listing's length allows.
    let fixture_labels = register_fixtures(&router, MIN_PAGE_SIZE + 3).await;
    let every_label = every_published_label(&fixture_labels);
    let held = every_label.len();

    // The published bounds of `MaxResults` (range 1..100) and the page between them.
    let page_sizes = [MIN_PAGE_SIZE, 3, MAX_PAGE_SIZE];
    for page_size in page_sizes {
        let case = format!("maxResults {page_size}");
        let (listed, sizes) = listed_pages(&router, &case, Some(page_size as i64)).await;
        assert!(
            sizes.iter().all(|size| *size <= page_size),
            "case {case:?}: expected no page past the size asked for, got pages {sizes:?}"
        );
        assert_eq!(
            sizes.iter().sum::<usize>(),
            held,
            "case {case:?}: expected the whole set across the pages, got pages {sizes:?}"
        );
        assert_eq!(
            sizes.len(),
            held.div_ceil(page_size),
            "case {case:?}: expected a cursor only while connectors are left over, got pages \
             {sizes:?}"
        );
        assert_eq!(
            listed, every_label,
            "case {case:?}: expected every connector once, the managed catalog before the \
             registrations, got {listed:?}"
        );
    }
}

/// A `maxResults` outside the modelled range is no page size at all: the listing is refused with
/// the modelled `ValidationException` rather than served some page of its own choosing.
#[tokio::test]
async fn a_page_size_outside_the_modelled_range_is_refused() {
    let router = appflow();
    register_fixtures(&router, 2).await;

    // One value past each published bound of `MaxResults` (range 1..100), and one far past the
    // top — a request stating a page the model does not admit.
    let refused_sizes = [
        ("one below the modelled minimum", 0_i64),
        ("one past the modelled maximum", 101),
        ("far past the modelled maximum", 5000),
        ("a negative page", -1),
    ];
    for (case, max_results) in refused_sizes {
        let answer = call(&router, LIST_CONNECTORS, &json!({ "maxResults": max_results })).await;
        assert_eq!(
            (answer.status, answer.error.as_str()),
            (400, "ValidationException"),
            "case {case:?} (maxResults {max_results}): expected the refusal, got {answer:?}"
        );
    }
}
