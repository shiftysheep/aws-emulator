Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Commit: 909e4e0bcf3820693b625b2fee561d7c4359823e

# SearchText NextToken fingerprint omits PoliticalView, so a token resumes a different candidate sequence

_Filed: 2026-12-18T21:15:49Z_
_Operation: SearchText | Class: pagination_

> _Note: this issue was identified against the code base at commit `909e4e0bcf3820693b625b2fee561d7c4359823e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

SearchText mints its `NextToken` over a fingerprint of the query dimensions, whose documented purpose is that "replaying it against a different query would resume in a sequence its offset does not belong to" and that such a replay be "refused instead of being answered from the wrong sequence". But `PoliticalView` is not one of the fingerprinted dimensions, even though the handler's own comment states that the political view "decides which country each record is in and so which of them the country filter admits" — i.e. the view changes WHICH candidates exist and therefore the sequence the offset indexes into.

Consequence: a token minted for `{QueryText, Filter.IncludeCountries, BiasPosition}` with no `PoliticalView` is accepted verbatim on a second call that adds `PoliticalView`. The fingerprint matches, so the token is not refused; the offset is then applied to a candidate list the view has narrowed differently, so the second page skips results or repeats them, and the `NextToken` it hands out continues in the wrong sequence. The one guard the crate built against exactly this does not fire.

## Evidence

The fingerprint's stated contract — `services/service-com-amazonaws-geoplaces-placesservice/src/state.rs:3481-3485`:

    /// A `NextToken` is only meaningful for the query that produced it. Replaying it
    /// against a different query would resume in a sequence its offset does not belong
    /// to. The fingerprint travels inside the token so such a replay is refused instead
    /// of being answered from the wrong sequence.

The handler states that the view decides the candidate set — `src/ops/search_text.rs:445-449`:

    // "The political view applies to the results of the request"
    // (`SearchTextRequest$PoliticalView`): the view this request names, and
    // otherwise the one the resumed query was attributed under. It is resolved
    // before the records are narrowed, because it decides which country each
    // record is in and so which of them the country filter admits.

and acts on it — `src/ops/search_text.rs:461-464`:

    if let Some(countries) = countries {
        candidates
            .retain(|candidate| state.places[candidate.index].in_countries(countries, view));
    }

yet the fingerprint carries no view — `src/ops/search_text.rs:481-518` lists exactly six dimensions:

    let fingerprint = crate::state::query_fingerprint(&[
        ("QueryText", query_text.to_string()),
        ("QueryType", ...),
        ("BiasPosition", ...),
        ("IncludeCountries", ...),
        ("BoundingBox", ...),
        ("Circle", ...),
    ]);

That the view really does move a place between countries is pinned by the crate's own test, `tests/all/political_view_country_filter.rs:9-16`: "the country a result IS in is the country the response reports for it, and a request's political view decides which attribution — and so which country — that is ... So a place a view reattributes is admitted by a filter naming that view's country and dropped by one naming the country its default attribution gives it".

Test coverage: `tests/all/page_token_query_identity.rs` crosses only the free-form `SearchNearbyFilter` dimensions (`tests/all/page_token_query_identity.rs:15` "The rows below are every free-form dimension of `SearchNearbyFilter` crossed ..."); grep for `PoliticalView` across the token tests (`page_token_query_identity.rs`, `opaque_token_spelling.rs`, `opaque_token_padding.rs`, `search_text_resumed_query.rs`) returns no matches, so no test pins the omission.

## Steps to Reproduce

1. POST /v2/search-text with a QueryText matching several seeded places, Filter.IncludeCountries naming the default-attribution country of a place the catalog reattributes under a political view (see tests/all/political_view_country_filter.rs for the rows the catalog holds), a BiasPosition, and MaxResults=1. Keep the returned NextToken.
2. POST /v2/search-text again with the identical body plus PoliticalView set to the reattributing view, and the NextToken from step 1.
3. Observe the token is accepted (the fingerprint has no PoliticalView dimension, so decode_page_token matches) and the offset is applied to the view-narrowed candidate list.
4. Compare against paging the PoliticalView query from offset 0: the resumed page skips or repeats a result relative to that sequence, instead of the request being refused as 'NextToken must be a valid token.'
