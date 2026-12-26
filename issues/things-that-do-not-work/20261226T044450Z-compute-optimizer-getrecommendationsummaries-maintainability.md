Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: 8289d8e64d96430385ba8797c547fb6971947aa4

# The paging rule is implemented twice — the offset-paged copy (offset_page/resume_offset/PageCursor) has no caller, has drifted from the live boundary rule, and leaves one test asserting nothing

_Filed: 2026-12-26T04:44:50Z_
_Operation: GetRecommendationSummaries | Class: maintainability_

> _Note: this issue was identified against the code base at commit `8289d8e64d96430385ba8797c547fb6971947aa4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state` carries TWO complete implementations of this service's page-token rule:

1. the BOUNDARY copy — `encode_resource_page_token` / `decode_resource_page_token` beside `boundary_page`, `boundary_page_tail` and `ordered_boundary_page` — which every paginated handler of the crate actually calls (12 call sites), and
2. the OFFSET copy — `PageCursor`, `encode_offset_page_token`, `decode_offset_page_token`, `resume_offset` and `offset_page` — which NO handler calls.

The two copies state the same rule (bind a selection fingerprint into an opaque token, hand a token out only where the walk continues, refuse a value no walk minted), so they can drift — and they already HAVE drifted on what happens when the selection has run past the place a token names: the offset copy refuses the request, the boundary copy answers an empty last page. Because nothing reaches the offset copy any more, that drift is invisible at runtime and shows up only in the crate's own prose and tests:

* the `state` module header still presents offset paging as one of the two styles "EVERY paginated reader of this service applies";
* `get_recommendation_summaries.rs` documents its own `nextToken` handling in terms of `crate::state::resume_offset` ("one naming a position this sequence does not reach is refused"), while its handler refuses EVERY `nextToken` unconditionally and never calls `resume_offset`;
* `get_ebs_volume_recommendations.rs` points at "this service's offset-paged readers" as though some existed;
* `tests/all/shared_paging_rules.rs::an_offset_past_the_selected_sequence_is_refused_rather_than_an_empty_final_page` is now VACUOUS — every row of `readers()` pages by a boundary, so `offset_cursor(...)` returns `None` for each and the loop `continue`s before any assertion, control included. A test named after a rule asserts nothing.

The defect is the duplicated rule and the stale census around it, not any response: collapsing onto the one reachable copy (and re-pointing or removing the prose and the vacuous test) changes no response and no passing assertion.

## Evidence

Copy 1 (live), services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state.rs:1665 and :1682 — `pub fn encode_resource_page_token(selection_fingerprint: &str, boundary: &str) -> String` / `pub fn decode_resource_page_token(selection_fingerprint: &str, token: &str) -> Option<String>`, used with `boundary_page` (state.rs:2923), `boundary_page_tail` (state.rs:2889) and `ordered_boundary_page` (state.rs:2977) by every paginated handler: get_ec2_instance_recommendations.rs:371, get_ebs_volume_recommendations.rs:354, get_auto_scaling_group_recommendations.rs:448, get_lambda_function_recommendations.rs:370, get_license_recommendations.rs:404, get_rds_database_recommendations.rs:457, get_idle_recommendations.rs:648, get_recommendation_preferences.rs:299, get_ecs_service_recommendations.rs:461, describe_recommendation_export_jobs.rs:350, get_enrollment_statuses_for_organization.rs:298.

Copy 2 (unreachable), src/state.rs:2648 `pub struct PageCursor`, :2735 `pub fn encode_offset_page_token(cursor: &PageCursor)`, :2750 `pub fn decode_offset_page_token(token: &str) -> Option<PageCursor>`, :2785 `pub fn resume_offset(next_token: Option<&str>, selection_fingerprint: &str) -> Option<usize>`, :2833 `pub fn offset_page<T>(...)`. A repo-wide grep for these names finds no caller outside state.rs itself — `src/ops/**` never names one, and no test or other crate calls them.

The drift between the copies, quoted from both docs:
* state.rs:2825-2828 (offset_page) — "The answer is `None` for an offset the selected sequence does not reach — `offset` is the POSITION a token named, and a position the sequence does not reach is no position of it at all, so the reader refuses the request rather than answer an empty final page a caller would read as \"there is nothing after this\"."
* state.rs:2872-2874 (boundary_page_tail) — "a selection that has run past the boundary is answered with the items that follow it, an empty last page when it holds none, rather than with a refusal of a token this service itself minted."

The stale census the dead copy leaves behind:
* src/state.rs:13-15 — "which items that page carries, with the token that resumes the walk after it — stated once for a reader that walks its selection by offset ([`offset_page`], which [`resume_offset`] says where to start) and once for one that walks it by a boundary identifier its selection is ORDERED BY".
* src/ops/get_recommendation_summaries.rs:45-49 — "A `nextToken` carries the operation and the selection it was minted for ([`crate::state::resume_offset`]), so a token this service never issued, one minted for another selection, or one naming a position this sequence does not reach is refused …" — versus the handler itself, get_recommendation_summaries.rs:270-274: `if input.next_token.is_some() { return Err(invalid_parameter(crate::state::INVALID_NEXT_TOKEN_MESSAGE.to_string())); }`, which never consults `resume_offset` or any selection.
* src/ops/get_ebs_volume_recommendations.rs:216 — "The same rule this service's offset-paged readers bind into their own cursors ([`crate::state::fingerprint`])."

The vacuous test, tests/all/shared_paging_rules.rs:1819-1847:
```
async fn an_offset_past_the_selected_sequence_is_refused_rather_than_an_empty_final_page() {
    …
    // A reader that pages by a BOUNDARY names the item its next page starts at rather than a
    // position, and already refuses a boundary its selection does not hold.
    let Some((_, selection)) = offset_cursor(&token_payload(reader.operation, &token)) else {
        continue;
    };
```
with `offset_cursor` (same file:1670) returning `None` "for the payload of a reader that pages by a BOUNDARY, whose payload is a JSON document naming the item the next page starts at rather than a position" (file:1666-1669) — and every row of `readers()` is boundary-paged, so every iteration takes the `continue`.

Test coverage of the rule that IS live, which a collapse must leave green: tests/all/shared_paging_rules.rs (`a_respelled_page_token_is_refused_by_every_reader_that_minted_one`, the page-size and token-ownership tables) and tests/all/offset_paged_resume_on_the_assembled_emulator.rs (`every_paged_reader_resumes_the_walk_its_token_minted`, `a_token_this_walk_cannot_resume_is_refused_by_every_reader`).

## Steps to Reproduce

1. grep -rn "offset_page\|resume_offset\|PageCursor\|encode_offset_page_token\|decode_offset_page_token" services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops — no match: no handler calls the offset-paging copy.
2. grep -rn "boundary_page\|ordered_boundary_page\|boundary_page_tail" services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops — 12 matches: every paginated reader uses the boundary copy instead.
3. Read services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state.rs:2824-2832 and :2866-2888 side by side: the two copies state opposite outcomes for a token whose place the selection has run past.
4. Read src/ops/get_recommendation_summaries.rs:45-49 next to its handler at :270-274: the doc describes resolution through `crate::state::resume_offset`; the code refuses every `nextToken` and never calls it.
5. Read tests/all/shared_paging_rules.rs:1819-1847 with `offset_cursor` at :1670: for every row of `readers()` the payload is the boundary-paged JSON document, so `offset_cursor` yields `None`, the loop `continue`s, and the test named `an_offset_past_the_selected_sequence_is_refused_rather_than_an_empty_final_page` executes no assertion at all.
