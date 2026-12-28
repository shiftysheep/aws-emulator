// SPDX-License-Identifier: CC0-1.0

//! What `ListDistributions` resumes at: its `Marker` names a DISTRIBUTION of this account, end
//! to end over HTTP.
//!
//! RULE: "use this when paginating results to indicate where to begin in your list of
//! distributions. The results include distributions in the list that occur after the marker"
//! (`smithy_query(query="operation",operation="ListDistributions")`), so a marker is the id of a
//! distribution the previous page ended at: a value this listing never handed out — one that is
//! no distribution id at all, and one in that form that names no distribution this account holds
//! — leaves the listing nothing to resume after and is refused with the listing's only modelled
//! error, `InvalidArgument` (HTTP 400), under the one sentence stating the constraint on the
//! parameter. A marker that DOES name a stored distribution resumes after it.
//!
//! What the rows span: the forms a marker can take (an id of a live distribution, the
//! `NextMarker` this listing itself handed out, the id of a distribution that has since been
//! DELETED, an unused value in distribution-id form, an id of another resource kind, a word, a
//! bare number) and, for the admitted ones, the page that follows them.
//!
//! Every assertion goes through the router, so each case exercises routing, restXml
//! (de)serialization, the handler, the persisted state and serialization — the same path a
//! client takes. The harness (the router, the request helpers, the element scanner and the
//! configuration table) is the [`crate::distribution_lifecycle`] suite's, reused rather than
//! copied.

use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{
    awaited_deployment, config, create_distribution, delete_distribution, emulator,
    get_distribution, list_distributions, update_distribution, Answer,
};

/// The sentence this listing refuses an unusable `Marker` with, written out as the service
/// emits it: the constraint on the parameter, with nothing of the request in it. A LITERAL
/// rather than the crate's constant, so a change to that constant fails this suite.
const MARKER_INVALID: &str = "Marker must be a valid Distribution Id";

/// The ids one page of the listing reported, in the order it reported them.
fn page_ids(answer: &Answer) -> Vec<String> {
    answer
        .root()
        .at("Items")
        .map(|items| {
            items
                .children_named("DistributionSummary")
                .into_iter()
                .filter_map(|summary| summary.text_at("Id").map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Create one distribution under `reference` and answer `(Id, ETag)`.
async fn created(router: &MultiServiceRouter, reference: &'static str) -> (String, String) {
    let answer = create_distribution(router, &config(reference, reference).xml()).await;
    assert_eq!(
        answer.status, 201,
        "setup {reference}: expected HTTP 201, got {} with {}",
        answer.status, answer.raw
    );
    (
        answer.root().text_at("Id").unwrap_or_default().to_string(),
        answer.header("etag").to_string(),
    )
}

/// Assert `answer` is the refusal an unusable marker earns, and that it left the collection
/// readable.
fn assert_refused(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {} with {}",
        answer.status, answer.raw
    );
    assert_eq!(
        answer.error_code(),
        "InvalidArgument",
        "case {case:?}: expected InvalidArgument, got {:?} with {}",
        answer.error_code(),
        answer.raw
    );
    let message = answer.root().find_text("Message").unwrap_or_default();
    assert_eq!(
        message, MARKER_INVALID,
        "case {case:?}: expected {MARKER_INVALID:?}, got {message:?}"
    );
    assert!(
        answer.root().at("Items").is_none(),
        "case {case:?}: a refused listing answers with no page, got {}",
        answer.raw
    );
}

/// RULE: a `Marker` that names a distribution of this account resumes after it; one that names
/// none — whatever form it takes — is refused.
#[tokio::test]
async fn a_marker_resumes_only_after_a_distribution_this_account_holds() {
    let router = emulator();

    // Three live distributions, and one that is created and then DELETED, so its id is a
    // marker in exactly the right form that names nothing.
    let (first, _) = created(&router, "marker-first").await;
    let (second, _) = created(&router, "marker-second").await;
    let (third, _) = created(&router, "marker-third").await;
    let gone = deleted_distribution(&router).await;

    let live: Vec<String> = {
        let mut ids = vec![first.clone(), second.clone(), third.clone()];
        ids.sort();
        ids
    };

    // The `NextMarker` the listing itself hands out: a page of one, which carries it.
    let page = list_distributions(&router, "?MaxItems=1").await;
    assert_eq!(
        page.status, 200,
        "case \"the first page\": expected HTTP 200, got {} with {}",
        page.status, page.raw
    );
    let next_marker = page
        .root()
        .text_at("NextMarker")
        .expect("a page that is not the last hands out a NextMarker")
        .to_string();

    // (case, the marker submitted, the ids the listing must then report) — `None` for a row
    // the listing refuses.
    let rows: Vec<(&str, String, Option<Vec<String>>)> = vec![
        (
            "the NextMarker this listing handed out",
            next_marker.clone(),
            Some(live[1..].to_vec()),
        ),
        (
            "the id of a live distribution",
            live[1].clone(),
            Some(live[2..].to_vec()),
        ),
        (
            "the id of the last distribution in the collection",
            live[2].clone(),
            Some(Vec::new()),
        ),
        ("the id of a deleted distribution", gone, None),
        (
            "an unused value in distribution-id form",
            "EZZZZZZZZZZZZZ".to_string(),
            None,
        ),
        (
            "an id of another resource kind",
            "216adef6-5c7f-47e4-b989-5492eafa07d3".to_string(),
            None,
        ),
        ("a word that is no identifier", "not-an-id".to_string(), None),
        ("a bare number", "12345".to_string(), None),
        (
            "a live id in lower case, which is no distribution id",
            live[0].to_lowercase(),
            None,
        ),
    ];

    for (case, marker, expected) in rows {
        let answer = list_distributions(&router, &format!("?Marker={marker}")).await;
        let Some(expected) = expected else {
            assert_refused(case, &answer);
            continue;
        };
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected HTTP 200, got {} with {}",
            answer.status, answer.raw
        );
        let ids = page_ids(&answer);
        assert_eq!(
            ids, expected,
            "case {case:?}: expected the page after {marker:?} to be {expected:?}, got {ids:?}"
        );
    }

    // A listing with no marker at all still answers the whole collection: the refusals above
    // changed nothing.
    let whole = list_distributions(&router, "").await;
    assert_eq!(
        whole.status, 200,
        "case \"no marker\": expected HTTP 200, got {} with {}",
        whole.status, whole.raw
    );
    assert_eq!(
        page_ids(&whole),
        live,
        "case \"no marker\": expected the whole collection, got {:?}",
        page_ids(&whole)
    );
}

/// One distribution created, disabled, propagated and DELETED: its id, which no distribution of
/// this account carries any more.
async fn deleted_distribution(router: &MultiServiceRouter) -> String {
    let mut row = config("marker-deleted", "marker-deleted");
    let (id, etag) = created(router, "marker-deleted").await;

    // A distribution is deleted only once its stored configuration has it disabled and that
    // configuration has propagated, which the CLOCK owes it: the suite waits for the status to
    // arrive rather than for a span of the host's clock.
    row.enabled = false;
    let disabled = update_distribution(router, &id, &row.update_xml(), Some(&etag)).await;
    assert_eq!(
        disabled.status, 200,
        "setup marker-deleted: expected the disabling update to land, got {} with {}",
        disabled.status, disabled.raw
    );
    awaited_deployment(router, "marker-deleted", &id).await;

    let current = get_distribution(router, &id).await;
    let deleted = delete_distribution(router, &id, Some(current.header("etag"))).await;
    assert_eq!(
        deleted.status, 204,
        "setup marker-deleted: expected the delete to answer 204, got {} with {}",
        deleted.status, deleted.raw
    );
    id
}
