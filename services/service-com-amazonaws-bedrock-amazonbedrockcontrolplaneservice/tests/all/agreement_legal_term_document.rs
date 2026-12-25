// SPDX-License-Identifier: CC0-1.0

//! The LEGAL TERM document an agreement offer publishes the address of, read end to end over
//! the same `MultiServiceRouter` the emulator boots.
//!
//! # The rules under test
//!
//! 1. **`legalTerm.url` names an address THIS emulator answers a fetch on**: the member is
//!    "URL to the legal term document" (`smithy_query(query="shape",shape="LegalTerm")`), so a
//!    client that shows or archives the contract before calling
//!    `CreateFoundationModelAgreement` dereferences it. An address on a host outside the
//!    emulated environment is one such a client can render but never fetch, so the authority
//!    the offer announces is the one the answering request arrived on — the reading the whole
//!    tree shares for a plane served at the front door
//!    (`service_common::data_plane_addressing`) — and never a host AWS serves.
//! 2. **A fetch of that address is answered with the document**: `GET` answers 200 with the
//!    legal term as a page, and the `HEAD` a client sends to learn what is there answers the
//!    same status and media type with no body. The address is a CAPABILITY: it carries the
//!    authenticator this process minted for the document, so a path of the same shape whose
//!    authenticator this process did not mint is answered with no document at all.
//! 3. **The address is published data**: two reads of the offers report one address, and
//!    fetching the document changes neither it nor the document.
//!
//! # What the tables below generalise over
//!
//! The model rows span what an offer is published over: three providers, a model whose id
//! carries a version qualifier and one whose id carries none, a model that answers with a turn
//! of text and one that answers with an embedding vector, and a model this service offers
//! under a deprecated row. The authority rows span what a request can state about where it was
//! dialled: a loopback literal with a port, a loopback NAME on another port, a bracketed IPv6
//! literal, and a host of AWS's own — which is no address of this emulator and so is not the
//! one announced.

use serde_json::Value;
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use crate::support::{emulator, label, Emulator, Fetched, Reply, REGION};

/// Models whose agreement offer this suite reads: `(case, modelId)`.
///
/// Every one is published by a third-party provider, which is the class of model published
/// under an agreement at all (`crate::state`'s `model_offered_under_agreement`), and none is
/// the model the issue cited.
const OFFERED_MODELS: &[(&str, &str)] = &[
    (
        "a text model whose id carries a version qualifier",
        "anthropic.claude-haiku-4-5-20251001-v1:0",
    ),
    (
        "a model published by another provider",
        "mistral.pixtral-large-2502-v1:0",
    ),
    (
        "a model that answers with an embedding vector",
        "cohere.embed-v4:0",
    ),
    (
        "a model offered under a deprecated row",
        "writer.palmyra-x5-v1:0",
    ),
];

/// What a request can state about the address the client dialled it at, and whether that
/// address is one this emulator answers on: `(case, the stated authority, announced)`.
///
/// A forwarding front end states the address the client dialled IT at
/// (`service_common::data_plane_addressing::forwarded_emulator_endpoint`), which is the one
/// statement of it that survives the hop, so it is what a published address has to name.
const STATED_AUTHORITIES: &[(&str, &str, bool)] = &[
    ("a loopback literal with a port", "127.0.0.1:9297", true),
    ("a loopback name on another port", "localhost:38377", true),
    ("a bracketed IPv6 literal", "[::1]:8443", true),
    (
        "a host of AWS's own, which this emulator is not reached on",
        "bedrock.us-west-2.amazonaws.com",
        false,
    ),
];

/// The media type the document is served as, and a word of the contract it states: the title
/// the document is headed with, which is what a client that opened it reads.
const DOCUMENT_MEDIA_TYPE: &str = "text/html; charset=utf-8";
const DOCUMENT_TITLE: &str = "Standard Contract for AWS Marketplace";

async fn list_offers(emu: &Emulator, model_id: &str) -> Reply {
    emu.call_in_region(
        REGION,
        "GET",
        &format!("/list-foundation-model-agreement-offers/{}", label(model_id)),
        None,
    )
    .await
}

/// The offers listing of `model_id` for a request a front end states the client dialled at
/// `stated`.
async fn list_offers_dialled_at(emu: &Emulator, model_id: &str, stated: &str) -> Reply {
    emu.call_with_headers(
        REGION,
        "GET",
        &format!("/list-foundation-model-agreement-offers/{}", label(model_id)),
        None,
        &[("x-forwarded-host", stated)],
    )
    .await
}

/// The one address the offers of `model_id` publish for their legal term, or a panic naming
/// what the listing did report.
fn announced_legal_term(case: &str, listing: &Reply) -> String {
    assert_eq!(
        listing.status, 200,
        "case {case:?}: ListFoundationModelAgreementOffers must answer 200, got {} {:?}",
        listing.status, listing.body
    );
    let offers = listing.get("offers").as_array().cloned().unwrap_or_default();
    assert!(
        !offers.is_empty(),
        "case {case:?}: a model published under a provider's own terms carries an offer, got \
         {:?}",
        listing.body
    );
    let urls: Vec<String> = offers
        .iter()
        .map(|offer| {
            offer["termDetails"]["legalTerm"]["url"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    assert!(
        urls.iter().all(|url| !url.is_empty()),
        "case {case:?}: every offer states the legal term's document, got {urls:?}"
    );
    urls.first().cloned().unwrap_or_default()
}

/// The authority an announced address names: the `host[:port]` between its scheme and its
/// path, which is what a client dials to fetch the document.
fn authority_of(url: &str) -> String {
    let without_scheme = url.split_once("://").map_or(url, |(_scheme, rest)| rest);
    without_scheme
        .split_once('/')
        .map_or(without_scheme, |(authority, _path)| authority)
        .to_string()
}

fn assert_is_the_document(case: &str, fetched: &Fetched, body_wanted: bool) {
    assert_eq!(
        fetched.status, 200,
        "case {case:?}: the address an offer publishes must be answered with the document, got \
         {} {:?}",
        fetched.status,
        fetched.as_text()
    );
    assert_eq!(
        fetched.content_type, DOCUMENT_MEDIA_TYPE,
        "case {case:?}: the legal term is served as {DOCUMENT_MEDIA_TYPE}, got {:?}",
        fetched.content_type
    );
    match body_wanted {
        true => assert!(
            fetched.as_text().contains(DOCUMENT_TITLE),
            "case {case:?}: the document states the contract an acceptance binds the account \
             to, got {:?}",
            fetched.as_text()
        ),
        false => assert!(
            fetched.body.is_empty(),
            "case {case:?}: a HEAD asks only what is there, so it is answered with no body, got \
             {:?}",
            fetched.as_text()
        ),
    }
}

// ---------------------------------------------------------------------------------------
// 1 and 2. The address is one this emulator answers on, and it answers with the document.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn the_legal_term_names_a_document_this_emulator_serves() {
    let emu = emulator();

    for (case, model_id) in OFFERED_MODELS {
        let url = announced_legal_term(case, &list_offers(&emu, model_id).await);
        assert!(
            url.starts_with("https://"),
            "case {case:?}: the document is fetched over this emulator's own scheme, got {url:?}"
        );
        let authority = authority_of(&url);
        assert!(
            !authority.ends_with("amazonaws.com"),
            "case {case:?}: an address on a host AWS serves is not one this emulator answers a \
             fetch on, got {url:?}"
        );
        // And the address resolves HERE: the document itself is answered at it.
        for (method, body_wanted) in [("GET", true), ("HEAD", false)] {
            let fetched = emu.fetch(method, &url).await;
            assert_is_the_document(&format!("{case} / {method}"), &fetched, body_wanted);
        }
    }
}

#[tokio::test]
async fn an_address_this_process_did_not_mint_is_answered_with_no_document() {
    let emu = emulator();
    let (_, model_id) = OFFERED_MODELS[0];
    let url = announced_legal_term("the published address", &list_offers(&emu, model_id).await);

    // Paths of the plane's own shape that this service never handed out: the authenticator
    // changed, dropped, and replaced by the document's own name.
    let authority = authority_of(&url);
    let path = bedrock::state::legal_term_document_path();
    let segments: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let (namespace, plane, minted, file) = (
        segments.first().copied().unwrap_or_default(),
        segments.get(1).copied().unwrap_or_default(),
        segments.get(2).copied().unwrap_or_default(),
        segments.get(3).copied().unwrap_or_default(),
    );
    let forged = minted.replacen(['0', 'a'], "1", 1);
    let assembled: &[(&str, String)] = &[
        (
            "an authenticator this process did not mint",
            format!("https://{authority}/{namespace}/{plane}/{forged}/{file}"),
        ),
        (
            "no authenticator at all",
            format!("https://{authority}/{namespace}/{plane}/{file}"),
        ),
        (
            "the document's own name where the authenticator belongs",
            format!("https://{authority}/{namespace}/{plane}/{file}/{file}"),
        ),
    ];
    for (case, address) in assembled {
        let fetched = emu.fetch("GET", address).await;
        assert_ne!(
            fetched.status, 200,
            "case {case:?}: an address this service never handed out must not be answered with \
             the document, got {} {:?}",
            fetched.status,
            fetched.as_text()
        );
        assert!(
            !fetched.as_text().contains(DOCUMENT_TITLE),
            "case {case:?}: the document must not be served at an address this service never \
             handed out, got {:?}",
            fetched.as_text()
        );
    }
}

#[tokio::test]
async fn the_announced_authority_is_the_one_the_request_was_dialled_at() {
    let emu = emulator();
    // One model is enough for this rule: the address is published for the KIND of offer, so
    // what varies here is what the REQUEST states, not which offer is read.
    let (_, model_id) = OFFERED_MODELS[0];
    let served = authority_of(&announced_legal_term(
        "no statement at all",
        &list_offers(&emu, model_id).await,
    ));

    for (case, stated, announced) in STATED_AUTHORITIES {
        let url = announced_legal_term(
            case,
            &list_offers_dialled_at(&emu, model_id, stated).await,
        );
        let authority = authority_of(&url);
        match announced {
            true => assert_eq!(
                &authority, stated,
                "case {case:?}: the address the client dialled is the one a later fetch has to \
                 arrive at, so it is the one announced, got {url:?}"
            ),
            false => assert_eq!(
                authority, served,
                "case {case:?}: an address no fetch can lead back here by leaves the endpoint \
                 this emulator is served at standing, got {url:?}"
            ),
        }
        // Whatever the authority, the address is that authority followed by the ONE path
        // this service serves the document at.
        assert_eq!(
            url,
            format!(
                "https://{authority}{}",
                bedrock::state::legal_term_document_path()
            ),
            "case {case:?}: the announced address is the dialled authority followed by the \
             document's own path, got {url:?}"
        );
    }
}

// ---------------------------------------------------------------------------------------
// 3. The address and the document are published data.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn reading_the_offer_and_fetching_the_document_change_nothing() {
    let emu = emulator();
    let (case, model_id) = OFFERED_MODELS[1];

    let first = list_offers(&emu, model_id).await;
    let url = announced_legal_term(case, &first);
    let document = emu.fetch("GET", &url).await;
    assert_is_the_document(case, &document, true);

    let again = list_offers(&emu, model_id).await;
    assert_eq!(
        again.get("offers"),
        first.get("offers"),
        "case {case:?}: the terms an offer is made on are published data, so a second read \
         reports what the first did"
    );
    let fetched_again = emu.fetch("GET", &url).await;
    assert_eq!(
        fetched_again.as_text(),
        document.as_text(),
        "case {case:?}: the document a second fetch reads is the one the first read"
    );
    assert_eq!(
        announced_legal_term(case, &again),
        url,
        "case {case:?}: one address is published for the legal term, got {:?}",
        again.get("offers")
    );
    // Nothing the fetch did reached the catalogue the offer is read out of.
    let listed: Value = again.get("modelId");
    assert_eq!(
        listed,
        Value::String(model_id.to_string()),
        "case {case:?}: the listing answers about the model the request named, got {listed:?}"
    );
}
