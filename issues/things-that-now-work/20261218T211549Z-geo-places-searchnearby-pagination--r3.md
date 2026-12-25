Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Commit: 909e4e0bcf3820693b625b2fee561d7c4359823e

# SearchNearby NextToken fingerprint omits PoliticalView, so a token resumes a different candidate sequence

_Filed: 2026-12-18T21:15:49Z_
_Operation: SearchNearby | Class: pagination_

> _Note: this issue was identified against the code base at commit `909e4e0bcf3820693b625b2fee561d7c4359823e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

SearchNearby builds its page-token fingerprint from three dimensions — QueryPosition, QueryRadius and Filter — and `filter_fingerprint` renders only the eight `SearchNearbyFilter` members. `PoliticalView` is left out, even though the handler itself resolves the view *before* narrowing the candidates precisely because "it decides which country each record is in, so a filter on the countries results must be in is read against it", and then filters with `in_countries(countries, view)`.

So two requests that differ only in `PoliticalView` produce the same fingerprint while selecting different candidate lists. A `NextToken` minted under one is accepted under the other and its offset is applied to the wrong sequence — exactly the replay the fingerprint exists to refuse — so the resumed page skips or duplicates results.

## Evidence

The fingerprint's stated contract — `services/service-com-amazonaws-geoplaces-placesservice/src/state.rs:3481-3485`:

    /// A `NextToken` is only meaningful for the query that produced it. Replaying it
    /// against a different query would resume in a sequence its offset does not belong
    /// to. The fingerprint travels inside the token so such a replay is refused instead
    /// of being answered from the wrong sequence.

The handler states the view decides the candidate set — `src/ops/search_nearby.rs:223-226`:

    // The view a result is ATTRIBUTED under is resolved before the records are
    // narrowed: it decides which country each record is in, so a filter on the
    // countries results must be in is read against it.

and acts on it — `src/ops/search_nearby.rs:250-254`:

    if let Some(countries) = crate::state::non_empty(filter.include_countries.as_deref()) {
        candidates.retain(|candidate| {
            state.places[candidate.index].in_countries(countries, view)
        });
    }

yet the token carries no view — `src/ops/search_nearby.rs:293-311`:

    // A `NextToken` belongs to the query that issued it, so the query travels
    // inside the token as a fingerprint.
    let fingerprint = crate::state::query_fingerprint(&[
        ("QueryPosition", ...),
        ("QueryRadius", ...),
        ("Filter", filter.map(filter_fingerprint).unwrap_or_default()),
    ]);

and `filter_fingerprint` (`src/ops/search_nearby.rs:403-422`) renders only the filter's own eight members (include/exclude countries, categories, business chains, food types, bounding box) — no political view.

That a view moves a place between countries is pinned by `tests/all/political_view_country_filter.rs:9-16` ("a place a view reattributes is admitted by a filter naming that view's country and dropped by one naming the country its default attribution gives it").

Test coverage: the token-identity table in `tests/all/page_token_query_identity.rs` covers only the free-form filter dimensions (line 15: "The rows below are every free-form dimension of `SearchNearbyFilter` crossed ...") and the in-crate unit test `a_filter_renders_as_only_an_equal_filter_does` (`src/ops/search_nearby.rs:486-518`) likewise varies only filter entries; neither sends a `PoliticalView`, so nothing pins the omission.

## Steps to Reproduce

1. POST /v2/search-nearby with a QueryPosition near a place the catalog reattributes under a political view, a wide QueryRadius, Filter.IncludeCountries naming that place's default-attribution country, and MaxResults=1. Keep the returned NextToken.
2. POST /v2/search-nearby again with the identical body plus PoliticalView set to the reattributing view, passing the NextToken from step 1.
3. Observe the token is accepted (fingerprint unchanged) and the offset is applied to the view-narrowed candidate list.
4. Compare with paging the PoliticalView query from offset 0: the resumed page skips or repeats a result instead of the replay being refused as 'NextToken must be a valid token.'
