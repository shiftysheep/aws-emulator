// SPDX-License-Identifier: CC0-1.0

//! What a search ranked by the COMBINED method answers with.
//!
//! RULE: a ranking that combines a keyword ranking with a similarity ranking answers with
//! the records EITHER half ranks — the keyword half's matches, in the band of the most
//! specific field their text matched, ahead of the records only the similarity half admits,
//! which follow in the order that half ranks them — so no record the similarity ranking
//! answers with is dropped for failing to carry every term of the query.
//!
//! `SearchType$HYBRID` "[c]ombines keyword ranking and semantic ranking"
//! (`smithy_query(query="shape", shape="SearchType")`), `SearchType$SEMANTIC` "[r]anks
//! records by semantic similarity to the query ... Returns the most similar records even
//! when none of them closely matches the query", and `HYBRID` is the method a request naming
//! no `searchType` is served by in a Region that supports semantic search — the Region this
//! emulator reports. The operation documents ONE result total for the combined and the
//! similarity method together, and the keyword method's own, far larger total for `KEYWORD`.
//!
//! A suite of the search read path ([`super`]), whose seeded registries, request helpers and
//! `searchType` spellings it reads; every request below goes through the same
//! `MultiServiceRouter::dispatch` the emulator serves on its socket, and the discoverable set
//! an answer is checked against is read from the store through
//! `ListDiscoverableRegistryRecords` rather than restated here.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::{
    list_every_page, post, record_ids, search_body, search_every_page, seeded_router,
    text_sources_router, HYBRID, KEYWORD, REGISTRY, SEARCH_PATH, SEMANTIC, TEXT_REGISTRY,
};

/// The page every search below asks for: the maximum the combined and the similarity method
/// document ("1 through 20 when it is `HYBRID` or `SEMANTIC`"), and more records than either
/// registry these cases read holds — so one page carries the whole ranking and what a row
/// reads is the ranking itself rather than a page of it.
const WHOLE_RANKING: i64 = 20;

/// The page a row walks that same ranking at, small enough that the walk spans several pages.
const SMALL_PAGE: i64 = 2;

/// The record ids of ONE search, in the order the answer carries them.
async fn ranked(
    router: &MultiServiceRouter,
    case: &str,
    registry: &str,
    query: &str,
    search_type: Option<&str>,
) -> Vec<String> {
    let mut body = search_body(registry, query, search_type);
    body["maxResults"] = json!(WHOLE_RANKING);
    let (status, response) = post(router, SEARCH_PATH, &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: a well-formed search is served, got {status}: {response}"
    );
    record_ids(case, &response)
}

/// The record ids of one search walked [`SMALL_PAGE`] records at a time, in page order:
/// every page of it, through the walk this suite already drives every other paged read with.
async fn ranked_page_by_page(
    router: &MultiServiceRouter,
    case: &str,
    registry: &str,
    query: &str,
    search_type: Option<&str>,
) -> Vec<String> {
    let mut body = search_body(registry, query, search_type);
    body["maxResults"] = json!(SMALL_PAGE);
    search_every_page(router, case, &body).await
}

/// Every discoverable record of `registry`, read from the store through the LIST read rather
/// than through a search — so what a result set is compared against is the store's own answer
/// and not another ranking of it. Every page of that read, so the set is the whole one
/// whatever the registry holds.
async fn discoverable(router: &MultiServiceRouter, case: &str, registry: &str) -> Vec<String> {
    list_every_page(router, case, registry, None, None).await
}

/// `values`, sorted — for the assertions that are about a result SET rather than its order.
fn as_set(values: &[String]) -> Vec<String> {
    let mut sorted = values.to_vec();
    sorted.sort();
    sorted
}

/// `order` with only the records `kept` holds, in the relative order `order` puts them in.
fn restricted_to(order: &[String], kept: &[String]) -> Vec<String> {
    order
        .iter()
        .filter(|record_id| kept.contains(record_id))
        .cloned()
        .collect()
}

/// Assert that the combined ranking of `query` over `registry` carries both halves, whatever
/// either half answers on its own.
async fn assert_combines_both_halves(
    router: &MultiServiceRouter,
    case: &str,
    registry: &str,
    query: &str,
) {
    let keyword = ranked(router, case, registry, query, Some(KEYWORD)).await;
    let semantic = ranked(router, case, registry, query, Some(SEMANTIC)).await;
    let hybrid = ranked(router, case, registry, query, Some(HYBRID)).await;
    let omitted = ranked(router, case, registry, query, None).await;
    let held = discoverable(router, case, registry).await;

    // A request naming no method is served by the combined one, so the two are one ranking.
    assert_eq!(
        omitted, hybrid,
        "case {case:?}: a search naming no searchType is ranked by the combined method, got \
         {omitted:?} against {hybrid:?}"
    );

    // Every record the similarity half ranks — which is every discoverable record of the
    // registry — is a result of the combined ranking too.
    assert_eq!(
        as_set(&hybrid),
        as_set(&held),
        "case {case:?}: the combined ranking answers with every record the similarity half \
         admits, got {hybrid:?} against the registry's {held:?}"
    );
    assert_eq!(
        as_set(&hybrid),
        as_set(&semantic),
        "case {case:?}: the combined result set is the similarity half's, got {hybrid:?} \
         against {semantic:?}"
    );

    // The keyword half's matches are what is ranked AHEAD of the rest: they take the first
    // places of the combined ranking, however the similarity half orders them inside the
    // keyword bands.
    assert!(
        keyword.len() <= hybrid.len(),
        "case {case:?}: the combined ranking carries at least what the keyword half ranked, \
         got {hybrid:?} against {keyword:?}"
    );
    let (matched, rest) = hybrid.split_at(keyword.len());
    assert_eq!(
        as_set(matched),
        as_set(&keyword),
        "case {case:?}: the records the query's terms match are ranked first, got {matched:?} \
         ahead of {rest:?} where the keyword half answered {keyword:?}"
    );

    // And the records only the similarity half admits follow in the order that half ranks
    // them.
    assert_eq!(
        rest.to_vec(),
        restricted_to(&semantic, rest),
        "case {case:?}: the records only the similarity half admits keep its order, got \
         {rest:?} against {semantic:?}"
    );

    // A query whose terms match no record at all leaves the similarity half alone to rank,
    // so the combined ranking is exactly that half's.
    if keyword.is_empty() {
        assert_eq!(
            hybrid, semantic,
            "case {case:?}: a query no record matches term by term is ranked by similarity \
             alone, got {hybrid:?} against {semantic:?}"
        );
    }

    // The combined result set is a result set like any other: walked a page at a time it
    // yields that same ranking, each record once.
    let walked = ranked_page_by_page(router, case, registry, query, Some(HYBRID)).await;
    assert_eq!(
        walked, hybrid,
        "case {case:?}: paging the combined ranking yields it exactly once, got {walked:?} \
         against {hybrid:?}"
    );
}

/// The combined ranking admits every record either half ranks, over the queries the rule
/// generalises over: a phrase no record carries a term of, a term one record carries, a term
/// two records carry in different fields, terms each carried by a different record (so no
/// record carries them all), a term carried nowhere, and a query carrying no term at all.
#[tokio::test]
async fn the_combined_ranking_answers_with_the_records_of_both_halves() {
    let router = seeded_router();
    // (case, searchQuery) over the registry holding `payments-mcp` / "Payments MCP" /
    // "Processes payment intents", `support-agent` / "Handles support conversations" and
    // `skills-pack` / "Payments skills".
    let rows: [(&str, &str); 6] = [
        (
            "a phrase nothing in the registry is described by",
            "tide forecast harbor",
        ),
        ("terms one record carries", "support conversations"),
        ("a term two records carry in different fields", "payments"),
        ("terms carried by two different records", "payments conversations"),
        ("a term no record carries at all", "no-such-substring"),
        ("a query carrying no term at all", ""),
    ];
    for (row, query) in rows {
        let case = format!("{row} ({query:?})");
        assert_combines_both_halves(&router, &case, REGISTRY, query).await;
    }
}

/// The same rule over the registry whose records carry a term in one text source each — a
/// descriptor payload, a custom-metadata text value, a key that is no record text at all — so
/// what the keyword half admits a record for is varied beside the query.
#[tokio::test]
async fn the_combined_ranking_answers_with_both_halves_over_every_text_source() {
    let router = text_sources_router();
    // (case, searchQuery)
    let rows: [(&str, &str); 4] = [
        (
            "a term one record's descriptor payload carries",
            "listinvoices",
        ),
        ("a term five records carry, each in another field", "refundorder"),
        ("a term no record's text carries", "flamingo"),
        ("a custom-metadata key, which is no record text", "ownerteam"),
    ];
    for (row, query) in rows {
        let case = format!("{row} ({query:?})");
        assert_combines_both_halves(&router, &case, TEXT_REGISTRY, query).await;
    }
}

/// Combining the rankings does not flatten the keyword one: the records the query's terms
/// match keep the band order the keyword half ranks them in — the most specific field a term
/// occurred in first — and every record only the similarity half admits follows all of them.
#[tokio::test]
async fn the_combined_ranking_keeps_the_keyword_band_order_of_the_records_it_matched() {
    let router = text_sources_router();
    // One term carried by five records in five different fields: the name, the displayName,
    // the description, a descriptor payload and a custom-metadata text value.
    let case = "a term carried in five different fields";
    let query = "refundorder";
    let keyword = ranked(&router, case, TEXT_REGISTRY, query, Some(KEYWORD)).await;
    assert_eq!(
        keyword.len(),
        5,
        "case {case:?}: the keyword half must rank five records for this row, got {keyword:?}"
    );
    let hybrid = ranked(&router, case, TEXT_REGISTRY, query, Some(HYBRID)).await;
    assert_eq!(
        &hybrid[..keyword.len()],
        keyword.as_slice(),
        "case {case:?}: expected the keyword band order {keyword:?} at the head of the \
         combined ranking, got {hybrid:?}"
    );
    let held = discoverable(&router, case, TEXT_REGISTRY).await;
    assert!(
        held.len() > keyword.len(),
        "case {case:?}: the registry must hold records the query's terms do not match, got \
         {held:?}"
    );
    let unmatched: Vec<String> = held
        .iter()
        .filter(|record_id| !keyword.contains(record_id))
        .cloned()
        .collect();
    assert_eq!(
        as_set(&hybrid[keyword.len()..]),
        as_set(&unmatched),
        "case {case:?}: every record the terms did not match follows the ones they did, got \
         {hybrid:?} where the registry holds {unmatched:?} beside the matches"
    );
}

/// The method an answer REPORTS is the method it ranked by, and the combined method reports
/// itself over a query its keyword half matches nothing of — the request that carried no
/// record at all while the combined ranking was the keyword one's result set.
#[tokio::test]
async fn the_combined_ranking_reports_its_own_search_type_over_a_query_its_terms_do_not_match() {
    let router = seeded_router();
    // (case, the searchType the request names, the one the answer reports)
    for (case, search_type, reported) in [
        ("the combined method named", Some(HYBRID), HYBRID),
        ("no method named", None, HYBRID),
        ("the similarity method named", Some(SEMANTIC), SEMANTIC),
        ("the keyword method named", Some(KEYWORD), KEYWORD),
    ] {
        let mut body = search_body(REGISTRY, "tide forecast harbor", search_type);
        body["maxResults"] = json!(WHOLE_RANKING);
        let (status, response) = post(&router, SEARCH_PATH, &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status}: {response}"
        );
        assert_eq!(
            response["searchType"].as_str(),
            Some(reported),
            "case {case:?}: expected the answer to report {reported:?}, got {response}"
        );
        let carries_records = !record_ids(case, &response).is_empty();
        assert_eq!(
            carries_records,
            reported != KEYWORD,
            "case {case:?}: only the method whose result set the query's terms decide answers \
             with nothing here, got {response}"
        );
    }
}

/// A combined answer is shaped like any other: `registryRecords` is a list, and `nextToken` is
/// absent once the ranking has been served to its end.
#[tokio::test]
async fn a_combined_ranking_served_to_its_end_carries_no_token() {
    let router = seeded_router();
    let case = "the whole combined ranking of a query no term of which matches";
    let mut body = search_body(REGISTRY, "tide forecast harbor", Some(HYBRID));
    body["maxResults"] = json!(WHOLE_RANKING);
    let (status, response) = post(&router, SEARCH_PATH, &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200, got {status}: {response}"
    );
    let found: Vec<String> = record_ids(case, &response);
    let held = discoverable(&router, case, REGISTRY).await;
    assert_eq!(
        as_set(&found),
        as_set(&held),
        "case {case:?}: expected the registry's discoverable records {held:?}, got {found:?}"
    );
    assert!(
        response["nextToken"].is_null(),
        "case {case:?}: a ranking served to its end carries no token, got {response}"
    );
    let records: &Value = &response["registryRecords"];
    assert!(
        records.is_array(),
        "case {case:?}: registryRecords is a list, got {records}"
    );
}
