// SPDX-License-Identifier: CC0-1.0

//! WHICH endpoint type an `UpdateRestApi` may move a REST API to, and what a move it cannot
//! make is refused with.
//!
//! The rule the rows assert: **an API is served at exactly one endpoint type — `EDGE` for an
//! edge-optimized API, `REGIONAL` for a regional one and `PRIVATE` for a private one
//! (`EndpointConfiguration$types`) — and a patch of `/endpointConfiguration/types` MIGRATES it
//! from the type it is served at to the one the op's value names, which `GetRestApi` then
//! reports. The edge-optimized and the private endpoint have nothing in common for an API to
//! be reached at: a patch that would move an API straight from one to the other is refused
//! with that move's own sentence — the type held and the type asked for — and leaves the API
//! where it was, whichever op spells the move; every other move is served.**
//!
//! Each row drives the real wire path through the mounted service, so what is asserted is what
//! a client sees: the endpoint type is read back through `GetRestApi` after every patch.

use serde_json::{json, Value};

use crate::patch_updates::{op, patch, replace};
use crate::rest_api_lifecycle::{assert_failure, Answer, Gateway};

/// The sentence a move straight between the edge-optimized and the private endpoint type
/// earns, carrying the type the API is served at and the type the patch asked for.
fn cannot_update_endpoint(from: &str, to: &str) -> String {
    format!("Cannot update endpoint from {from} to {to}")
}

/// `CreateRestApi` for `name`, carrying `types` as its endpoint types when any are named —
/// an API created with none is served at the type API Gateway defaults to — and answering the
/// API's id.
async fn api_of_type(gateway: &Gateway, name: &str, types: &[&str]) -> String {
    let mut request = json!({ "name": name });
    if !types.is_empty() {
        request["endpointConfiguration"] = json!({ "types": types });
    }
    let answer = gateway.call("POST", "/restapis", Some(request)).await;
    assert_eq!(
        answer.status, 201,
        "setup CreateRestApi({types:?}): expected 201, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["id"]
        .as_str()
        .unwrap_or_else(|| panic!("setup CreateRestApi({types:?}): expected an id, got {:?}", answer.body))
        .to_string()
}

/// The endpoint types `GetRestApi` reports for `api`.
async fn served_types(gateway: &Gateway, api: &str) -> Vec<String> {
    let read = gateway.call("GET", &format!("/restapis/{api}"), None).await;
    assert_eq!(
        read.status, 200,
        "GetRestApi({api}): expected 200, got {} with {:?}",
        read.status, read.body
    );
    read.body["endpointConfiguration"]["types"]
        .as_array()
        .map(|types| {
            types
                .iter()
                .filter_map(|value| value.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The message a refused answer carries.
fn message(answer: &Answer) -> String {
    answer.body["message"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// One row of the served table: the case, the endpoint types the API is created with, the
/// patch it is sent, and the types `GetRestApi` must report afterwards.
type ServedRow<'a> = (&'a str, Vec<&'a str>, Vec<Value>, Vec<&'a str>);

/// One row of the refused table: a [`ServedRow`] whose last member is the types the API must
/// be LEFT at, plus the pair the refusal's sentence names.
type RefusedRow<'a> = (&'a str, Vec<&'a str>, Vec<Value>, Vec<&'a str>, (&'a str, &'a str));

#[tokio::test]
async fn an_endpoint_type_patch_migrates_the_api_and_the_read_reports_the_new_type() {
    let gateway = Gateway::new();

    // Rows differ along the move being made and along how the patch SPELLS it: the path may
    // name the type being migrated from or the set itself, and the ops that write one entry
    // of the set reach it too. The moves span the pairs an API migrates between.
    let rows: Vec<ServedRow<'_>> = vec![
        (
            "edge-optimized to regional, the path naming the type migrated from",
            vec!["EDGE"],
            vec![replace("/endpointConfiguration/types/EDGE", "REGIONAL")],
            vec!["REGIONAL"],
        ),
        (
            "the default endpoint type to regional, the path naming the set",
            Vec::new(),
            vec![replace("/endpointConfiguration/types", "REGIONAL")],
            vec!["REGIONAL"],
        ),
        (
            "regional back to edge-optimized",
            vec!["REGIONAL"],
            vec![replace("/endpointConfiguration/types/REGIONAL", "EDGE")],
            vec!["EDGE"],
        ),
        (
            "regional to private",
            vec!["REGIONAL"],
            vec![replace("/endpointConfiguration/types/REGIONAL", "PRIVATE")],
            vec!["PRIVATE"],
        ),
        (
            "private to regional",
            vec!["PRIVATE"],
            vec![replace("/endpointConfiguration/types/PRIVATE", "REGIONAL")],
            vec!["REGIONAL"],
        ),
        (
            "a regional type added beside the edge-optimized one",
            vec!["EDGE"],
            vec![op("add", "/endpointConfiguration/types/REGIONAL", None)],
            vec!["EDGE", "REGIONAL"],
        ),
    ];

    for (index, (case, created, operations, expected)) in rows.iter().enumerate() {
        let api = api_of_type(&gateway, &format!("endpoint-type-{index}"), created).await;
        let patched = patch(&gateway, &format!("/restapis/{api}"), operations.clone()).await;
        assert_eq!(
            patched.status, 200,
            "case {case:?}: expected 200 from UpdateRestApi, got {} with {:?}",
            patched.status, patched.body
        );
        let reported = served_types(&gateway, &api).await;
        assert_eq!(
            reported, *expected,
            "case {case:?}: expected GetRestApi to report {expected:?}, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn a_move_between_the_edge_and_the_private_endpoint_is_refused_and_changes_nothing() {
    let gateway = Gateway::new();

    // Rows differ along the direction of the move and along the op that spells it: the
    // migration's own replace, with the path naming the type migrated from and with the path
    // naming the set, and an add of the other side's type beside the one the API is served
    // at. The API created with no configuration at all is served at the default endpoint
    // type, so it is on the edge-optimized side of the same move.
    let rows: Vec<RefusedRow<'_>> = vec![
        (
            "edge-optimized to private",
            vec!["EDGE"],
            vec![replace("/endpointConfiguration/types/EDGE", "PRIVATE")],
            vec!["EDGE"],
            ("EDGE", "PRIVATE"),
        ),
        (
            "the default endpoint type to private, the path naming the set",
            Vec::new(),
            vec![replace("/endpointConfiguration/types", "PRIVATE")],
            vec!["EDGE"],
            ("EDGE", "PRIVATE"),
        ),
        (
            "private to edge-optimized",
            vec!["PRIVATE"],
            vec![replace("/endpointConfiguration/types/PRIVATE", "EDGE")],
            vec!["PRIVATE"],
            ("PRIVATE", "EDGE"),
        ),
        (
            "a private type added beside the edge-optimized one",
            vec!["EDGE"],
            vec![op("add", "/endpointConfiguration/types/PRIVATE", None)],
            vec!["EDGE"],
            ("EDGE", "PRIVATE"),
        ),
        (
            "an edge-optimized type added beside the private one",
            vec!["PRIVATE"],
            vec![op("add", "/endpointConfiguration/types/EDGE", None)],
            vec!["PRIVATE"],
            ("PRIVATE", "EDGE"),
        ),
    ];

    for (index, (case, created, operations, held, (from, to))) in rows.iter().enumerate() {
        let api = api_of_type(&gateway, &format!("endpoint-type-refused-{index}"), created).await;
        let answer = patch(&gateway, &format!("/restapis/{api}"), operations.clone()).await;
        assert_failure(&answer, 400, "BadRequestException", case);
        let expected = cannot_update_endpoint(from, to);
        assert_eq!(
            message(&answer),
            expected,
            "case {case:?}: expected the sentence {expected:?}, got {:?}",
            message(&answer)
        );
        let reported = served_types(&gateway, &api).await;
        assert_eq!(
            reported, *held,
            "case {case:?}: a refused move must leave the API at {held:?}, got {reported:?}"
        );
    }

    // The same move made THROUGH the regional endpoint type is served end to end, which is
    // what the refusals above leave a caller to do.
    let api = api_of_type(&gateway, "endpoint-type-through-regional", &["EDGE"]).await;
    for (case, from, to) in [
        ("edge-optimized to regional", "EDGE", "REGIONAL"),
        ("regional to private", "REGIONAL", "PRIVATE"),
    ] {
        let patched = patch(
            &gateway,
            &format!("/restapis/{api}"),
            vec![replace(
                &format!("/endpointConfiguration/types/{from}"),
                to,
            )],
        )
        .await;
        assert_eq!(
            patched.status, 200,
            "case {case:?}: expected 200 from UpdateRestApi, got {} with {:?}",
            patched.status, patched.body
        );
    }
    let reported = served_types(&gateway, &api).await;
    assert_eq!(
        reported,
        vec!["PRIVATE".to_string()],
        "case \"the move made through the regional endpoint type\": expected the API private, \
         got {reported:?}"
    );
}
