// SPDX-License-Identifier: CC0-1.0

//! The rating a search RANKS and SELECTS by is a rating the same response PUBLISHES.
//!
//! `ReviewSourceSummary$averageRating` is "The average rating across all reviews from this
//! source", `@required` beside `totalReviews`, and `ReviewSummary$reviewSourceSummaries` is
//! "Review summaries from different sources, such as AWS Marketplace, G2, and PeerSpot"
//! (`smithy_query(query="shape",shape="ReviewSummary,ReviewSourceSummary")`). The model names
//! no listing-level rating member and no aggregation from the per-source entries to one, so
//! the single rating `sortBy=AVERAGE_CUSTOMER_RATING`, the
//! `MIN`/`MAX_AVERAGE_CUSTOMER_RATING` filters and the `AVERAGE_CUSTOMER_RATING` facet read is
//! the HIGHEST `averageRating` the listing's own entries state — one of the values the body
//! carries, so a client can check the order of a page against the page.
//!
//! What this suite pins that the other search suites do not: that the ordering holds for the
//! source mixes where an aggregate would invert it — a record whose best-rated source holds
//! the FEWEST of its reviews — and that paging the same query inherits that one ordering.
//! [`crate::search_result_page_composition`] pins the per-record reading of the key and the
//! filter bounds; this suite pins the ordering, the page boundary and the facet against the
//! ratings the body publishes.
//!
//! Every request goes through the `MultiServiceRouter`, so the protocol, the routing table,
//! input validation and the handlers are exercised end to end.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::catalog_drilldown::{array, average_rating, ids, ok, router, text};

/// `SearchListingsInput$maxResults` is `@range 1..100`, so one page of this size carries the
/// whole seeded catalog.
const WHOLE_CATALOG_PAGE: u64 = 100;

/// Two decimal ratings count as the same value within this much: they travel as decimal
/// strings and are parsed back to binary floats.
const RATING_TOLERANCE: f64 = 1e-9;

/// One query the ordering rule is driven over. The rows differ along what the rule
/// generalises over — the match set the query selects and how it was selected.
struct Query {
    case: &'static str,
    input: Value,
}

fn queries() -> Vec<Query> {
    vec![
        Query {
            case: "the whole catalog",
            input: json!({}),
        },
        Query {
            case: "a keyword query",
            input: json!({ "searchText": "data" }),
        },
        Query {
            case: "a two-word keyword query",
            input: json!({ "searchText": "platform monitoring" }),
        },
        Query {
            case: "a rating-filtered query",
            input: json!({
                "filters": [{
                    "filterType": "MIN_AVERAGE_CUSTOMER_RATING",
                    "filterValues": ["3.0"],
                }],
            }),
        },
        Query {
            case: "a fulfillment-refined query",
            input: json!({
                "filters": [{ "filterType": "FULFILLMENT_OPTION_TYPE", "filterValues": ["SAAS"] }],
            }),
        },
    ]
}

/// One page of listing summaries for `input`, at the page size `max_results`, plus the
/// continuation token the response handed out.
async fn page(
    router: &MultiServiceRouter,
    input: &Value,
    max_results: u64,
    next_token: Option<&str>,
) -> (Vec<Value>, Option<String>) {
    let mut request = input.clone();
    request["maxResults"] = json!(max_results);
    if let Some(token) = next_token {
        request["nextToken"] = json!(token);
    }
    let body = ok(router, "searchListings", &request).await;
    let token = body
        .get("nextToken")
        .and_then(Value::as_str)
        .map(str::to_string);
    (array(&body, "listingSummaries"), token)
}

/// Every match of `input` in the order the query asks for, walked at the page size
/// `max_results` so a walk of several pages restates the ordering of one.
async fn walk(
    router: &MultiServiceRouter,
    input: &Value,
    sort_order: &str,
    max_results: u64,
) -> Vec<Value> {
    let mut query = input.clone();
    query["sortBy"] = json!("AVERAGE_CUSTOMER_RATING");
    query["sortOrder"] = json!(sort_order);

    let mut summaries = Vec::new();
    let mut token: Option<String> = None;
    // A walk of a catalog this size cannot need more pages than this; the bound only stops a
    // token that never clears from looping forever.
    for _ in 0..512 {
        let (returned, next) = page(router, &query, max_results, token.as_deref()).await;
        summaries.extend(returned);
        match next {
            Some(next) => token = Some(next),
            None => break,
        }
    }
    summaries
}

/// What a client reads off one summary: the ratings its sources state, highest first in the
/// reading [`average_rating`] makes, and the review-count-weighted mean of the same entries.
fn readings(summary: &Value) -> (f64, f64) {
    let sources = summary
        .get("reviewSummary")
        .map(|review| array(review, "reviewSourceSummaries"))
        .unwrap_or_default();
    let mut weighted = 0.0_f64;
    let mut reviews = 0.0_f64;
    for source in &sources {
        let rating: f64 = text(source, "averageRating").parse().unwrap_or(0.0);
        let count = source
            .get("totalReviews")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        weighted += rating * count;
        reviews += count;
    }
    let mean = if reviews > 0.0 { weighted / reviews } else { 0.0 };
    (average_rating(summary), mean)
}

/// RULE: with `sortBy=AVERAGE_CUSTOMER_RATING`, the highest rating each returned summary
/// publishes runs in the direction `sortOrder` names, so the order of a page is checkable
/// against the ratings that page states.
///
/// Rows: every query of [`queries`] crossed with both `sortOrder` values and three page sizes
/// (a pair of records, a few, the whole match set), so the rule is asserted over whole slices
/// of the catalog, over keyword-selected and filter-refined match sets, and across page
/// boundaries.
#[tokio::test]
async fn a_rating_sorted_page_runs_in_the_order_of_the_ratings_it_publishes() {
    let router = router();
    // Pairs the ordering would have inverted had it ranked by an aggregate the body never
    // states: adjacent records whose published ratings and whose review-count-weighted means
    // disagree about which comes first.
    let mut pairs_an_aggregate_would_invert = 0_usize;

    for query in queries() {
        for sort_order in ["DESCENDING", "ASCENDING"] {
            for max_results in [2_u64, 7, WHOLE_CATALOG_PAGE] {
                let case = format!("{} sortOrder={sort_order} maxResults={max_results}", query.case);
                let walked = walk(&router, &query.input, sort_order, max_results).await;
                assert!(
                    walked.len() > 1,
                    "case {case}: the query must match more than one listing of the seeded \
                     catalog, got {}",
                    walked.len()
                );

                let ratings: Vec<(String, f64, f64)> = walked
                    .iter()
                    .map(|summary| {
                        let (published, mean) = readings(summary);
                        (text(summary, "listingId"), published, mean)
                    })
                    .collect();
                for pair in ratings.windows(2) {
                    let (earlier_id, earlier, earlier_mean) = &pair[0];
                    let (later_id, later, later_mean) = &pair[1];
                    let ordered = if sort_order == "ASCENDING" {
                        *earlier <= *later + RATING_TOLERANCE
                    } else {
                        *earlier + RATING_TOLERANCE >= *later
                    };
                    assert!(
                        ordered,
                        "case {case}: the ratings the page publishes must run {sort_order}, got \
                         {earlier_id} at {earlier} before {later_id} at {later}"
                    );
                    let mean_would_order = if sort_order == "ASCENDING" {
                        earlier_mean <= later_mean
                    } else {
                        earlier_mean >= later_mean
                    };
                    if !mean_would_order {
                        pairs_an_aggregate_would_invert += 1;
                    }
                }
            }
        }
    }

    assert!(
        pairs_an_aggregate_would_invert > 0,
        "case the query table: the rows must have met records a review-count-weighted aggregate \
         would have ordered the other way round — a record whose best-rated source holds few of \
         its reviews — or the rule above is asserted about nothing, got \
         {pairs_an_aggregate_would_invert}"
    );
}

/// The whole seeded catalog, as one page of summaries.
async fn whole_catalog(router: &MultiServiceRouter) -> Vec<Value> {
    let (summaries, token) = page(router, &json!({}), WHOLE_CATALOG_PAGE, None).await;
    assert!(
        token.is_none(),
        "case setup: one page of {WHOLE_CATALOG_PAGE} must carry the whole seeded catalog"
    );
    assert!(
        summaries.len() > 1,
        "case setup: the seeded catalog must hold more than one listing, got {}",
        summaries.len()
    );
    summaries
}

/// RULE: the rating the `MIN_AVERAGE_CUSTOMER_RATING` filter and the
/// `AVERAGE_CUSTOMER_RATING` facet read is that same published rating, so a facet's count is
/// the number of records the bucket's value selects when it is passed back as that filter.
///
/// Rows: every bucket value the facet reports, each as the filter value
/// (`ListingFacet$value` is "the internal value used for filtering when passed back in a
/// search filter"), over the whole catalog.
#[tokio::test]
async fn the_rating_filter_and_facet_read_the_rating_the_page_publishes() {
    let router = router();
    let catalog = whole_catalog(&router).await;
    let published: Vec<(String, f64)> = catalog
        .iter()
        .map(|summary| (text(summary, "listingId"), average_rating(summary)))
        .collect();

    let facets = ok(
        &router,
        "searchFacets",
        &json!({ "facetTypes": ["AVERAGE_CUSTOMER_RATING"], "maxResults": 20 }),
    )
    .await;
    let buckets = facets
        .get("listingFacets")
        .and_then(Value::as_object)
        .and_then(|map| map.get("AVERAGE_CUSTOMER_RATING"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert!(
        !buckets.is_empty(),
        "case the rating facet: it must report its buckets, got {facets}"
    );

    let mut buckets_selecting_some_records = 0_usize;
    for bucket in &buckets {
        let value = text(bucket, "value");
        let minimum: f64 = value
            .parse()
            .unwrap_or_else(|_| panic!("case {value}: a rating bucket's value is a decimal rating"));
        let mut expected: Vec<String> = published
            .iter()
            .filter(|(_, rating)| *rating + RATING_TOLERANCE >= minimum)
            .map(|(id, _)| id.clone())
            .collect();
        expected.sort();

        let count = bucket.get("count").and_then(Value::as_i64).unwrap_or(-1);
        assert_eq!(
            count,
            i64::try_from(expected.len()).expect("the catalog is small"),
            "case the rating facet {value}: its count is the records whose published rating \
             reaches that bucket, expected {} of {}",
            expected.len(),
            published.len()
        );

        let (selected, _) = page(
            &router,
            &json!({
                "filters": [{
                    "filterType": "MIN_AVERAGE_CUSTOMER_RATING",
                    "filterValues": [value],
                }],
            }),
            WHOLE_CATALOG_PAGE,
            None,
        )
        .await;
        let mut selected = ids(&selected, "listingId");
        selected.sort();
        assert_eq!(
            selected, expected,
            "case MIN_AVERAGE_CUSTOMER_RATING={value}: the filter must admit exactly the records \
             whose published rating reaches the bound"
        );
        if !expected.is_empty() {
            buckets_selecting_some_records += 1;
        }
    }

    assert!(
        buckets_selecting_some_records > 1,
        "case the rating facet: its buckets must select records of the seeded catalog, or the \
         rule above is asserted about nothing, got {buckets_selecting_some_records} of {}",
        buckets.len()
    );
}
