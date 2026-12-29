// SPDX-License-Identifier: CC0-1.0

//! THE ONE PAGE-TOKEN RULE of this service, driven over the wire through the two operations
//! whose own docs each used to state a paging rule of their own.
//!
//! Every paginated reader of Compute Optimizer walks its selection by a BOUNDARY identifier that
//! selection is ORDERED BY, and that one rule is stated once for the whole crate
//! (`crate::state::encode_resource_page_token` and `crate::state::decode_resource_page_token`
//! beside `crate::state::boundary_page`):
//!
//! * a `nextToken` names the boundary the next page starts at and carries the fingerprint of the
//!   operation and the selection it was minted for, so a reader resumes its own token and
//!   refuses every other value with the ONE sentence this crate words for a token it cannot
//!   resume;
//! * a token is handed out only where the walk CONTINUES past the page it ends, so an answer the
//!   request's page size does not split carries none;
//! * and because the boundary's ORDER places the walk's remainder even once the record that
//!   boundary names has left the selection — the selection is RE-DERIVED on every call — a
//!   selection that has run past the boundary is answered with the records that FOLLOW it, an
//!   empty last page when it holds none, rather than with a refusal of a token this service
//!   itself minted.
//!
//! The two operations driven here are the ones whose docs each described their own cursor:
//! `GetEBSVolumeRecommendations`, which pages a selection re-derived from Amazon EC2's volume
//! inventory on every call, and `GetRecommendationSummaries`, whose one-account roll-up is no
//! sequence a page size walks, so it mints no token and can resume none — including one another
//! reader of this same service did mint.
//!
//! Every call goes through the shared wire harness (`tests/all/harness.rs`), i.e. the same
//! `MultiServiceRouter::dispatch` the emulator's front door uses, so what these tests prove is
//! what a client sees. Nothing here waits for the clock: the analysis an account's enrollment
//! starts is made due by moving the stored enrollment instant back (`make_analysis_due`).

use std::sync::Arc;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, emulator_with_engine, error_code, make_analysis_due, opt_in};

/// The sentence this service answers a `nextToken` it cannot resume with, spelled out here
/// rather than imported from the implementation so a wrong wording cannot make this suite pass.
const INVALID_NEXT_TOKEN_MESSAGE: &str = "The value supplied for parameter nextToken is not valid.";

/// The reader whose selection is re-derived from another service's inventory on every call.
const VOLUME_READER: &str = "GetEBSVolumeRecommendations";

/// The output member [`VOLUME_READER`] reports its page in.
const VOLUME_PAGE: &str = "volumeRecommendations";

/// The roll-up reader, which pages nothing.
const SUMMARY_READER: &str = "GetRecommendationSummaries";

/// The output member [`SUMMARY_READER`] reports its roll-up in.
const SUMMARY_PAGE: &str = "recommendationSummaries";

/// An emulator whose account is opted in and whose analysis is due, with the engine its stores
/// live in: a volume recommendation is computed over the volumes Amazon EC2's own inventory
/// holds, so a row can let that inventory move under a walk the way the service's own analysis
/// would.
async fn paged_emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (router, engine) = emulator_with_engine();
    opt_in(&router).await;
    make_analysis_due(&engine);
    (router, engine)
}

/// Read one page of the volume reader, asserting the call was accepted, and answer the page and
/// the `nextToken` it carries.
async fn read_volumes(
    router: &MultiServiceRouter,
    case: &str,
    max_results: Option<usize>,
    token: Option<&str>,
) -> (Vec<String>, Option<String>) {
    let mut request = json!({});
    if let Some(max_results) = max_results {
        request["maxResults"] = json!(max_results);
    }
    if let Some(token) = token {
        request["nextToken"] = json!(token);
    }
    let (status, body) = call(router, VOLUME_READER, request.clone()).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from {request}, got {status}: {body}"
    );
    let page = body[VOLUME_PAGE]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a list of {VOLUME_PAGE}, got {body}"))
        .iter()
        .map(|item| {
            item["volumeArn"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: every reported volume carries a volumeArn, got {item}")
                })
                .to_string()
        })
        .collect();
    let next_token = body["nextToken"].as_str().map(str::to_string);
    (page, next_token)
}

/// Let `arns` leave the inventory the volume analysis reads, the way a volume the account
/// deleted does: the volumes Compute Optimizer analyses are Amazon EC2's own records, so they
/// are removed from THAT store rather than from this service's.
fn forget_volumes(engine: &Arc<engine::InMemoryEngine>, arns: &[String]) {
    use service_com_amazonaws_ec2_amazonec2 as ec2;

    let ec2_state = ec2::state::service_state(&**engine)
        .expect("the in-memory engine carries the account's Amazon EC2 store");
    let mut store = ec2_state.lock();
    for arn in arns {
        let volume_id = arn
            .rsplit_once('/')
            .map(|(_, id)| id)
            .unwrap_or_else(|| panic!("a reported volume ARN names its volume, got {arn:?}"));
        assert!(
            store.volumes.remove(volume_id).is_some(),
            "the inventory must hold the volume {volume_id:?} a reported recommendation was \
             derived from"
        );
    }
}

/// A BOUNDARY TOKEN RESUMES ITS OWN WALK, AND A SELECTION THAT HAS RUN PAST THE BOUNDARY ENDS
/// THE WALK THERE.
///
/// The rule the one page-token implementation of this crate states, over the reader whose
/// selection another service's inventory re-derives on every call: the token a page mints names
/// the first record that page did NOT report, so the next page starts there; and when the
/// records at and after that boundary have left the selection between two pages of one walk, the
/// walk ends with the records that follow that boundary — nothing, here, because the boundary
/// order places every record that is left AHEAD of the walk — rather than refusing a token this
/// service itself handed out, or restarting the walk at the beginning.
///
/// The rows differ in what the walk is handed: the token as minted against the selection it was
/// minted over (the control, which must report the record after the page), and the same token
/// against a selection the walk has run past.
#[tokio::test]
async fn a_boundary_token_resumes_its_walk_and_a_selection_past_it_ends_the_walk() {
    let (router, engine) = paged_emulator().await;

    let (whole, unpaged_token) = read_volumes(&router, "the unpaged read", None, None).await;
    assert!(
        whole.len() >= 2,
        "case \"the unpaged read\": this fixture must hold at least two analysed volumes for a \
         page boundary to be observable, got {whole:?}"
    );
    assert!(
        unpaged_token.is_none(),
        "case \"the unpaged read\": an answer whose page size does not split the sequence carries \
         no token, got {unpaged_token:?}"
    );

    let (first, token) = read_volumes(&router, "minting a token", Some(1), None).await;
    assert_eq!(
        first,
        whole[..1].to_vec(),
        "case \"minting a token\": expected the page {:?}, got {first:?}",
        &whole[..1]
    );
    let token = token.unwrap_or_else(|| {
        panic!(
            "case \"minting a token\": a one-item page of a {}-item sequence hands out a \
             nextToken",
            whole.len()
        )
    });

    // The control: the token names the volume the page stopped before, so the walk resumes there.
    let (resumed, _) = read_volumes(&router, "resuming the walk", Some(1), Some(&token)).await;
    assert_eq!(
        resumed,
        whole[1..2].to_vec(),
        "case \"resuming the walk\": expected the page {:?}, got {resumed:?}",
        &whole[1..2]
    );

    // The selection RUNS PAST the boundary: every volume at or after the one the token names
    // leaves the inventory the analysis reads, while the volume already reported stays.
    forget_volumes(&engine, &whole[1..]);
    let case = "resuming a selection that has run past the boundary";
    let (ended, ended_token) = read_volumes(&router, case, Some(1), Some(&token)).await;
    assert!(
        ended.is_empty(),
        "case {case:?}: the walk ends with the volumes that FOLLOW the boundary, which is an \
         empty last page when none are left, got {ended:?}"
    );
    assert!(
        ended_token.is_none(),
        "case {case:?}: the last page of a walk carries no token, got {ended_token:?}"
    );
}

/// The values the roll-up reader is handed that no walk of IT ever minted, each with the case
/// name it is asserted under: a token this service DID mint, for another reader's walk; that
/// token respelled, which no encoder of this service writes; a value that is not this service's
/// hex at all; the empty value (`NextToken` carries no length constraint); and hex of bytes that
/// are no payload of this service.
fn unresumable_tokens(minted_elsewhere: &str) -> Vec<(String, String)> {
    vec![
        (
            "a token another reader of this service minted".to_string(),
            minted_elsewhere.to_string(),
        ),
        (
            "that token's hex in upper case".to_string(),
            minted_elsewhere.to_uppercase(),
        ),
        ("a value that is no hex at all".to_string(), "not-a-token".to_string()),
        ("the empty value".to_string(), String::new()),
        ("hex of bytes that are no payload".to_string(), "deadbeef".to_string()),
    ]
}

/// THE ROLL-UP READER MINTS NO TOKEN AND RESUMES NONE.
///
/// A recommendation summary is a count roll-up per resource type FOR AN ACCOUNT, and this
/// service summarises one account per request, so its answer is that account's whole roll-up:
/// the smallest page the model admits is answered with every group of it and with no cursor at
/// all. A value arriving as its `nextToken` is therefore a value no walk of this reader minted,
/// whatever it is — a token another reader of this same service DID mint included, because what
/// makes a token a reader's is the operation and selection fingerprinted into it — so it is
/// refused with the one sentence this crate words for that condition, reporting no page, rather
/// than answered with a page of some other result set.
///
/// The control is that reader's own walk: the token it minted still resumes it, so what is
/// pinned here is where a token belongs rather than a reader that refuses every token.
#[tokio::test]
async fn the_roll_up_reader_mints_no_token_and_resumes_none() {
    let (router, _engine) = paged_emulator().await;

    let case = "the smallest page the model admits";
    let (status, body) = call(&router, SUMMARY_READER, json!({"maxResults": 1})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the roll-up to be served, got {status}: {body}"
    );
    let summaries = body[SUMMARY_PAGE]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a list of {SUMMARY_PAGE}, got {body}"));
    assert!(
        summaries.len() > 1,
        "case {case:?}: an answer no page size walks carries every group of the account, got {body}"
    );
    assert!(
        body["nextToken"].is_null(),
        "case {case:?}: an answer no page size walks mints no cursor, got {body}"
    );

    let (whole, _) = read_volumes(&router, "the unpaged read", None, None).await;
    assert!(
        whole.len() >= 2,
        "case \"the unpaged read\": this fixture must hold at least two analysed volumes for a \
         token to be minted, got {whole:?}"
    );
    let (_, minted) = read_volumes(&router, "minting a token", Some(1), None).await;
    let minted = minted.expect("a one-item page of a longer sequence hands out a nextToken");

    for (case, value) in unresumable_tokens(&minted) {
        let (status, answered) = call(
            &router,
            SUMMARY_READER,
            json!({"maxResults": 1, "nextToken": value}),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the token to be refused with 400, got {status}: {answered}"
        );
        assert_eq!(
            error_code(&answered),
            "InvalidParameterValueException",
            "case {case:?}: expected InvalidParameterValueException, got {answered}"
        );
        let message = answered["message"].as_str().unwrap_or_default();
        assert_eq!(
            message, INVALID_NEXT_TOKEN_MESSAGE,
            "case {case:?}: expected the crate's one sentence {INVALID_NEXT_TOKEN_MESSAGE:?}, got \
             {message:?}"
        );
        assert!(
            answered[SUMMARY_PAGE].is_null(),
            "case {case:?}: a refused read reports no page at all, got {answered}"
        );
    }

    // The control: the walk that minted the token still resumes it, at the volume after the page
    // that minted it.
    let case = "the walk that minted the token resuming it";
    let (resumed, _) = read_volumes(&router, case, Some(1), Some(&minted)).await;
    assert_eq!(
        resumed,
        whole[1..2].to_vec(),
        "case {case:?}: expected the page {:?}, got {resumed:?}",
        &whole[1..2]
    );
}
