Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Commit: b99505d235480dc6b019fa682e77d2615b72a523

# decode_query_id accepts a QueryId retaining two or three of the mutually exclusive search-area members, which SearchText then applies all at once

_Filed: 2026-12-19T21:30:03Z_
_Operation: SearchText | Class: validation_

> _Note: this issue was identified against the code base at commit `b99505d235480dc6b019fa682e77d2615b72a523`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`decode_query_id`/`decode_context` is documented to answer `None` for "entries no Suggest request could have shaped a query with", and it enforces that contract for every other impossible spelling: a repeated or out-of-order tag, an unknown tag, a bad coordinate count, a coordinate off the globe, a radius outside `FilterCircle$Radius`'s range, a country code the pattern spells none of, a duplicated country code, more than 100 codes, a language tag outside `LanguageTag`'s length.

It does NOT enforce the arity of the search-area group. A payload carrying `TAG_BIAS_POSITION` (0x02) and `TAG_BOUNDING_BOX` (0x03) — ascending, so the ordering check passes — decodes into a `QueryContext` with two area members set. No Suggest request can mint such an id: the Suggest handler refuses a request that sets more than one of `BiasPosition` / `Filter.BoundingBox` / `Filter.Circle` before it builds the retained context, so a decoded context with two of them is exactly "an id this service never minted" that the decoder is supposed to reject.

The consequence is in SearchText: for a request that names its query by an id and no area member of its own, the retained context is used wholesale — `bias_position`, `bounding_box` and `circle` are all handed to `apply_search_area`, which applies the box retain, then the circle retain (overwriting `Distance`), then the bias distance override. SearchText refuses that very combination with "Exactly one of the following fields must be set: 'BiasPosition', 'Filter.BoundingBox', 'Filter.Circle'." when a request names it directly, so the id path silently answers a request shape the direct path refuses.

The helper that states the group predicate, `QueryContext::names_area`, exists in the same file and is called from nowhere in the crate.

## Evidence

The contract the decoder states — services/service-com-amazonaws-geoplaces-placesservice/src/state/query_id.rs:318-320:
```
/// The shaping one `QueryId` retained, or `None` when the id carries entries no
/// Suggest request could have shaped a query with — which makes it an id this
/// service never minted.
fn decode_context(payload: &mut Payload<'_>) -> Option<QueryContext> {
```
The only structural check it makes is on tag order, query_id.rs:326-331:
```
        // The mint writes one entry per member, in ascending tag order, so a
        // repeated or out-of-order tag is no spelling this service ever issued.
        if written.is_some_and(|earlier| earlier >= tag) {
            return None;
        }
```
The group predicate it never calls, query_id.rs:120-124:
```
    /// Does the retained context name a search area — one of the three
    /// alternative ways a request says WHERE ([`AREA_GROUP`])?
    pub fn names_area(&self) -> bool {
        self.bias_position.is_some() || self.bounding_box.is_some() || self.circle.is_some()
    }
```
(`grep -r names_area` over the crate returns only this definition.)

That no mint can produce two — services/service-com-amazonaws-geoplaces-placesservice/src/ops/suggest.rs:272-285:
```
        let present = crate::state::members_present(
            &crate::state::AREA_GROUP,
            &[input.bias_position.is_some(), bounding_box.is_some(), circle.is_some()],
        );
        if present.len() > 1 {
            return Err(SuggestErrorModeled::ValidationException(
                crate::state::exactly_one_of_exception(&crate::state::AREA_GROUP, &present),
            ).into());
        }
```
and the retained context is built from those same at-most-one members, suggest.rs:344-354.

What SearchText does with a two-area context — services/service-com-amazonaws-geoplaces-placesservice/src/ops/search_text.rs:422-432:
```
            (&[], Some(context)) => crate::state::SearchArea {
                bias_position: context.bias_position,
                bounding_box: context.bounding_box.as_deref(),
                circle: context.circle.as_ref(),
            },
            (present, _) => {
                return Err(SearchTextErrorModeled::ValidationException(
                    crate::state::exactly_one_of_exception(&crate::state::AREA_GROUP, present),
                ).into())
            }
```
and `apply_search_area` applies all three in sequence (state.rs:3964-3996).

Test coverage: tests/all/suggest_query_id_retained_context.rs:830-1053 tables 20 rows of "a context no Suggest request could ask for" (unknown tag, truncated entry, wrong coordinate count, off-globe coordinate, language under/over the length, unassigned country code, half a code, the same country twice, radius under/over the range, the same member twice, the members out of order, trailing byte, empty list) — the two-area combination is absent from that table, so the gap is untested rather than pinned.

## Steps to Reproduce

1. Build a QueryId payload the way the mint does (tests/all/suggest_query_id_retained_context.rs::id_carrying): version byte 0x01, block(b"Category"), block(b"<a catalog category name>").
2. Append TWO retained entries in ascending tag order: `entry(0x02, coordinate_bytes(&[lng, lat]))` (BiasPosition) followed by `entry(0x03, coordinate_bytes(&[west, south, east, north]))` (BoundingBox), both with valid WGS 84 coordinates.
3. base64url-encode the payload with `opaque_token` and POST /v2/search-text with only `{"QueryId": "<that id>"}`.
4. Observe the request is answered 200 — the id decodes and `apply_search_area` applies the bounding box AND re-measures `Distance` from the bias — instead of being refused as an id this service never minted; the same shape sent directly as `BiasPosition` + `Filter.BoundingBox` is refused with "Exactly one of the following fields must be set: 'BiasPosition', 'Filter.BoundingBox', 'Filter.Circle'."
