Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Commit: fa9e34c8f2bafc6ea2a7d0a754d527dccedb4d0d

# SearchText refuses MaxResults beside a QueryId although the id retains no page size, so a resumed query can never be sized

_Filed: 2026-12-27T13:47:46Z_
_Operation: SearchText | Class: validation_

> _Note: this issue was identified against the code base at commit `fa9e34c8f2bafc6ea2a7d0a754d527dccedb4d0d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

A SearchText request that names its query by a Suggest-minted `QueryId` is refused with a `ValidationException` as soon as it also sets `MaxResults` (`QUERY_ID_CONFLICTS`). But this crate's own `QueryId` codec states, in one sentence, that the page size is NOT part of the query an id stands for and is therefore NOT retained in the id — `QueryContext` carries no page-size field at all. The two statements cannot both hold: the resuming request may not name a page size, and the id carries none, so every resumed query is served the hard-coded `SEARCH_TEXT_MAX_RESULTS` default of 20 and a caller can neither inherit nor choose a page size for it.

The contradiction is sharper still inside the same sentence of `query_id.rs`: it groups "its page size, the extra features it asked for" as the members that "belong to that call, not to the query". The handler then admits `AdditionalFeatures` beside an id (it is not in `QUERY_ID_CONFLICTS`, and `RequestedFeatures::new(input.additional_features…)` is applied on the resumed path) while refusing `MaxResults` — one of the two members that one sentence puts on the same side of the rule.

The handler's own rule statement also puts `MaxResults` on the admitted side: "EVERY other member of `SearchTextRequest` keeps the meaning its own documentation gives it … a member that only says how a result is RENDERED, priced or ranked, or which page of the answer to carry on from, says nothing the id says and is answered beside it." `SearchTextRequest$MaxResults` is documented as "An optional limit for the number of results returned in a single call" — it says nothing about which places the query selects — and the ONE exclusivity the model spells out on `SearchTextRequest$QueryId` names `QueryText` alone.

## Evidence

Model, `SearchTextRequest$QueryId` (smithy_query query="shape" shape="SuggestQueryResult"/operation="SearchText"): "The fields <code>QueryText</code>, and <code>QueryID</code> are mutually exclusive." — `MaxResults` is not named by that note.
Model, `SearchTextRequest$MaxResults`: "An optional limit for the number of results returned in a single call. Default value: 20".

Repo side 1 — the id retains no page size:
`services/service-com-amazonaws-geoplaces-placesservice/src/state/query_id.rs:99-101`: "the members that shape only the response the MINTING call returned (its page size, the extra features it asked for) belong to that call, not to the query."
`…/src/state/query_id.rs:103-117`: `pub struct QueryContext { include_countries, bias_position, bounding_box, circle, political_view, language }` — no page-size member.

Repo side 2 — the resuming request may not name one:
`…/src/ops/search_text.rs:193`: "* `MaxResults`, the size of the page the answer is cut to;"
`…/src/ops/search_text.rs:209`: `const QUERY_ID_CONFLICTS: [&str; 3] = ["QueryText", "MaxResults", "BiasPosition"];`
`…/src/ops/search_text.rs:348-361`:
```
let conflicting = crate::state::members_present(
    &QUERY_ID_CONFLICTS,
    &[input.query_text.is_some(), input.max_results.is_some(), input.bias_position.is_some()],
);
if let Some((first, rest)) = conflicting.split_first() {
    return Err(SearchTextErrorModeled::ValidationException(
        query_id_exception(first, rest, resolved.is_none()),
    ).into());
}
```

Repo side 3 — the handler's own rule admits such a member, and admits the sibling member of the same sentence:
`…/src/ops/search_text.rs:198-205`: "EVERY other member of `SearchTextRequest` keeps the meaning its own documentation gives it … a member that only says how a result is RENDERED, priced or ranked, or which page of the answer to carry on from, says nothing the id says and is answered beside it."
`…/src/ops/search_text.rs:578`: `let features = crate::state::RequestedFeatures::new(input.additional_features.as_deref());` — applied on the resumed path, so `AdditionalFeatures` IS admitted beside an id.
`…/src/ops/search_text.rs:557`: `let page_size = crate::state::SEARCH_TEXT_MAX_RESULTS.page_size(input.max_results);` — with `input.max_results` forced to `None` on the resumed path, this is always the documented default of 20.

Test coverage of the current behaviour: `…/tests/all/search_text_query_id_conflicting_members.rs:3-17` pins the refusal, stating only that "the size of the page the answer is cut to (`MaxResults`) … [is] refused beside an id" — a restatement, not a model sentence, and it is the claim `query_id.rs:99-101` contradicts. `…/tests/all/search_text_query_id_other_members.rs:100` lists `IntendedUse`, `TravelMode` and `Key` as members that ARE admitted.

## Steps to Reproduce

1. POST /v2/suggest with body {"QueryText": "coffee shop"} and take the `QueryId` off a `ResultItems` entry whose `SuggestResultItemType` is `Query`.
2. POST /v2/search-text with body {"QueryId": "<that id>", "MaxResults": 5}: the service answers 400 `ValidationException` with "Only one of the following fields may be set: 'QueryId', 'MaxResults'." (`src/ops/search_text.rs:209`, `:348-361`), although the model declares only `QueryText` mutually exclusive with `QueryId`.
3. POST /v2/search-text with body {"QueryId": "<that id>", "AdditionalFeatures": ["TimeZone"]}: the service answers 200, even though `src/state/query_id.rs:99-101` puts the page size and the additional features on the same side of the same rule.
4. POST /v2/search-text with body {"QueryId": "<that id>"} alone: the answer is cut to `SEARCH_TEXT_MAX_RESULTS.page_size(None)` = 20 and there is no way for any caller to ask for another size — the id carries no page size (`QueryContext`, `src/state/query_id.rs:103-117`) and the request may not name one.
