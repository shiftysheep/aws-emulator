Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: marketplace-discovery.search-listings-sort-by-rating-descending-order
Issue-Shape-Id: com.amazonaws.marketplacediscovery#AWSMarketplaceDiscovery
Issue-Key: marketplace-discovery.search-listings-sort-by-rating-descending-order|run#6|AssertionError|assert higher >= lower - 1e-9, (
Issue-Finder-Service: com.amazonaws.marketplacediscovery#AWSMarketplaceDiscovery
Issue-Trace-Services: com.amazonaws.marketplacediscovery#AWSMarketplaceDiscovery
Issue-Commit: 4128f879eec032a7e1019cc268875b1c30826444

# SearchListings sortBy=AVERAGE_CUSTOMER_RATING DESCENDING returns listings whose exposed review ratings are not in non-increasing order

> _Note: this issue was identified against the code base at commit `4128f879eec032a7e1019cc268875b1c30826444`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SearchListings

## Description
Cause 1 of 1: the AVERAGE_CUSTOMER_RATING sort key the handler ranks by is not consistent with the per-source ratings the same response exposes, so a DESCENDING page is returned out of rating order.

AWS: Smithy (services/service-com-amazonaws-marketplacediscovery-awsmarketplacediscovery/smithy-model/com-amazonaws-marketplacediscovery-awsmarketplacediscovery.json): SearchListings.sortBy is enum SearchListingsSortBy with values RELEVANCE | AVERAGE_CUSTOMER_RATING (default RELEVANCE), and SearchListings.sortOrder is enum SearchListingsSortOrder with values DESCENDING | ASCENDING (default DESCENDING); the operation doc states results are sorted "by relevance or customer rating". Each returned summary carries reviewSummary.reviewSourceSummaries, whose ReviewSourceSummary.averageRating is required ("The average rating across all reviews from this source"). The model does not state an aggregation formula from the per-source ratings to the listing-level sort key — recorded behavior only: the recording shows that for sortBy=AVERAGE_CUSTOMER_RATING with sortOrder=DESCENDING, the rating a client reads off each returned summary (the highest averageRating among that summary's reviewSourceSummaries) is non-increasing down the page, i.e. the sort key AWS orders by agrees with the ratings AWS publishes in the same page. HTTP 200 on both sides; this is a body-ordering divergence, not a status or error-code divergence.

Emulator: the handler ranks each match by a review-count-WEIGHTED MEAN across that listing's review sources, while every source's own averageRating is published verbatim in the response. The two disagree whenever a listing's best-rated source holds few reviews: a listing whose only source reports 4.5 outranks a listing whose sources report 4.1 (many reviews) and 4.7 (few reviews), because the latter's weighted mean falls below 4.5. The replayed page therefore shows rating 4.5 before 4.7 with sortBy=AVERAGE_CUSTOMER_RATING, sortOrder=DESCENDING, maxResults=100.

Why: a client that renders the page in the order it is returned, or that pages a rating-sorted result and stops once ratings drop below a threshold, shows mis-ordered listings and truncates away higher-rated ones. The ordering is also unverifiable from the response itself: nothing in the body explains why a 4.5 precedes a 4.7, since the aggregate the emulator ranked by is never serialized. Pagination inherits the defect, because the page boundary is cut from the same ordering.

Fix: belongs in the SearchListings handler's ordering — the sort-key selection for sortBy=AVERAGE_CUSTOMER_RATING and the listing-level rating helper it calls in this service's state. The listing-level rating a page is ordered by must agree with the per-source averageRating values that page publishes (and with the MIN/MAX_AVERAGE_CUSTOMER_RATING filters/facets reading the same key), for every seeded source mix — including rows where an outside source rates a listing above the marketplace's own source on a much smaller review count.

Traces: marketplace-discovery.search-listings-sort-by-rating-descending-order. Not covered by any open issue: the open SearchListings issues concern announced review links and substituted catalog rows, not result ordering.

## Evidence
Check marketplace-discovery.search-listings-sort-by-rating-descending-order calls SearchListings(sortBy="AVERAGE_CUSTOMER_RATING", sortOrder="DESCENDING", maxResults=100) and walks listingSummaries in returned order, taking per listing the maximum float of reviewSummary.reviewSourceSummaries[].averageRating.

Expected (AWS): that sequence of ratings is non-increasing.
Actual (emulator): AssertionError: "AVERAGE_CUSTOMER_RATING DESCENDING order violated: rating 4.5 appeared before 4.7" — a listing whose exposed ratings top out at 4.5 is returned before one exposed as 4.7.

Source of the divergence in the checkout: services/service-com-amazonaws-marketplacediscovery-awsmarketplacediscovery/src/ops/search_listings.rs lines 215-260 score each match with listing.average_customer_rating() and sort on it; services/.../src/state.rs lines 1583-1612 define that as weighted/reviews, the review-count-weighted mean over review_source_summaries, while services/.../src/state.rs listing_summary publishes each source's own averageRating unchanged. Seeded rows at services/.../src/state.rs ~3886 (BREADTH_REVIEWS) deliberately include a source rating a listing ABOVE the marketplace's own source on a smaller review count, which is exactly the shape that inverts the two orderings. HTTP status 200, no error code, no error message involved.

## Steps to Reproduce
1. Boot the emulator and point an AWS Marketplace Discovery client at it.
2. Call SearchListings with sortBy="AVERAGE_CUSTOMER_RATING", sortOrder="DESCENDING", maxResults=100 and no searchText or filters.
3. For each entry of listingSummaries in returned order, take max(float(s["averageRating"]) for s in entry["reviewSummary"]["reviewSourceSummaries"]).
4. Observe the sequence is not non-increasing: a 4.5 entry precedes a 4.7 entry.
5. Re-replay marketplace-discovery.search-listings-sort-by-rating-descending-order to confirm a fix.
