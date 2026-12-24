Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.kinesisvideo#KinesisVideo_20170930
Issue-Commit: 759ac7dd411d44e21f9cec67135970a413746e69

# The name-condition filter rule is written out in both listings instead of once beside the shared listing rules

_Filed: 2026-12-23T06:54:13Z_
_Operation: ListSignalingChannels | Class: maintainability_

> _Note: this issue was identified against the code base at commit `759ac7dd411d44e21f9cec67135970a413746e69`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states every rule its paginated listings share exactly once, beside the store, and parameterises the one thing that differs per listing: `page_bound` takes the listing's documented default, `PageTokenCodec` takes the listing's marker, and `PageTokenCodec::page` takes the listing's resume-key extractor. The `*NameCondition` rule is the one listing rule that escaped that treatment: `ListStreams` and `ListSignalingChannels` each open-code the identical decision — a condition the request did not carry means "no prefix"; a condition carrying a `ComparisonValue` means that value is the prefix; a condition carrying none is refused `InvalidArgumentException` — and then each open-codes the same `starts_with` filter over its own index. The two copies differ only in the member name they are about (`StreamNameCondition` / `ChannelNameCondition`) and the record field they read, which is exactly the shape of parameter the three sibling rules already take.

Because the rule lives in two places it can drift, and it already has asymmetric coverage: the stream copy's refusal branch is exercised by a test, the channel copy's is exercised by none, so a change to one copy's refusal (or to the "condition with no value" branch) would be caught on one surface and not the other. Folding the decision into one helper beside `page_bound` — taking the member name for the refusal's wording and the condition's `ComparisonValue` — leaves both responses byte-identical and both existing tests untouched, because the only caller-visible difference between the copies (the member name in the message) becomes the helper's parameter.

## Evidence

COPY 1 — services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/ops/list_streams.rs:174-192:
  "// `ComparisonOperator` models exactly one value, BEGINS_WITH, so the whole
   // condition reduces to a name prefix. A condition carrying no value cannot be
   // evaluated at all.
   let prefix = match input.stream_name_condition.as_ref() {
       None => None,
       Some(condition) => match condition.comparison_value.as_deref() {
           Some(value) => Some(value.to_string()),
           None => { return Err(ListStreamsErrorModeled::InvalidArgumentException(InvalidArgumentException { message: Some(\"StreamNameCondition requires a ComparisonValue.\".to_string()) }).into()) }
       },
   };"
and its filter, list_streams.rs:211-215:
  ".filter(|stream| { prefix.as_deref().is_none_or(|prefix| stream.stream_name.starts_with(prefix)) })"

COPY 2 — src/ops/list_signaling_channels.rs:184-205, the same five branches with the channel member:
  "// `ComparisonOperator` models exactly one value, BEGINS_WITH, so the whole
   // condition reduces to a name prefix. A condition carrying no value cannot be
   // evaluated at all.
   let prefix = match input.channel_name_condition.as_ref() {
       None => None,
       Some(condition) => match condition.comparison_value.as_deref() {
           Some(value) => Some(value.to_string()),
           None => { return Err(ListSignalingChannelsErrorModeled::InvalidArgumentException(InvalidArgumentException { message: Some(\"ChannelNameCondition requires a ComparisonValue.\".to_string()) }).into()) }
       },
   };"
and its filter, list_signaling_channels.rs:224-228:
  ".filter(|channel| { prefix.as_deref().is_none_or(|prefix| channel.channel_name.starts_with(prefix)) })"

THE CRATE'S OWN CONVENTION FOR A RULE SHARED BY ITS LISTINGS — src/state/page_token.rs:18-31:
  "It lives beside the store whose index keys those tokens carry, because `src/ops/` holds one file per operation and this is shared by four of them."
  "The other half of the same pagination lives here too: [`page_bound`], how many items one page of a listing carries. The listings differ in it only by the default documented on each one's own `MaxResults` member, so that default is its one parameter for the same reason the marker is the codec's."
  "The listings differ in it only by which member of their own item shape that key is, so that extractor is its one parameter — the leftover test and the choice of key are stated here once rather than in each listing."
Both listings already call into that one statement: list_streams.rs:161 `crate::state::page_bound(input.max_results, DEFAULT_PAGE_SIZE)` / list_signaling_channels.rs:169 the same call; list_streams.rs:222-225 and list_signaling_channels.rs:235-238 both take their page through `PAGE_TOKENS.page(...)`.

TEST COVERAGE (which the fix must leave unchanged) — tests/all/stream_lifecycle.rs:765-876, `list_streams_applies_stream_name_condition_server_side`: "`StreamNameCondition` is a server-side filter: BEGINS_WITH on `ComparisonValue` selects exactly the stored names with that prefix, and it composes with the page bound", whose refusal rows assert only the status and the code — lines 867-875: `assert_eq!(status, 400, ...)` and `assert_eq!(error_code(&body), "InvalidArgumentException", ...)` — not the sentence. tests/all/signaling_channel_lifecycle.rs:1395-1450, `the_listing_pages_and_filters_over_the_stored_index`: "RULE: `ListSignalingChannels` pages over the stored index in name order, filtered by the modeled `ChannelNameCondition` (whose one `ComparisonOperator`, `BEGINS_WITH`, makes it a name prefix)". A grep of tests/ for "requires a ComparisonValue" returns no match, so neither refusal message is pinned and the channel copy's refusal branch has no test at all.

## Steps to Reproduce

1. Read services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/ops/list_streams.rs:174-215 — the condition→prefix decision, its `InvalidArgumentException` branch and the `starts_with` filter.
2. Read src/ops/list_signaling_channels.rs:184-228 — the same five branches and the same filter, differing only in the member name and the record field.
3. Read src/state/page_token.rs:18-31 — the crate's statement that a listing rule shared by several of its listings is stated once beside the store with the per-listing difference as its one parameter, which `page_bound`, `PageTokenCodec::with_marker` and `PageTokenCodec::page` all follow.
4. Grep tests/ for "requires a ComparisonValue": no match — neither copy's refusal sentence is pinned, and only the stream copy's refusal branch is exercised (tests/all/stream_lifecycle.rs:860-875), so a change to one copy is caught on one surface only.
