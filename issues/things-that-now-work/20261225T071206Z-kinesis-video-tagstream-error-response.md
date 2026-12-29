Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.kinesisvideo#KinesisVideo_20170930
Issue-Commit: 0703fff69bbc17c675f74ee4a411cb983ff85094

# The stream tagging trio never raises its modeled InvalidResourceFormatException: a non-stream ARN is reported as a missing stream

_Filed: 2026-12-25T07:12:06Z_
_Operation: TagStream | Class: error-response_

> _Note: this issue was identified against the code base at commit `0703fff69bbc17c675f74ee4a411cb983ff85094`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`InvalidResourceFormatException` (HTTP 400) is declared by exactly three operations of this service — `TagStream`, `UntagStream` and `ListTagsForStream` — and its shape documentation states the condition it is for: "The format of the StreamARN is invalid." No handler of this crate ever constructs it. Grepping `src/` for `InvalidResourceFormatException` finds only the three generated enum variants (`src/ops/tag_stream.rs:95`, `src/ops/untag_stream.rs:88`, `src/ops/list_tags_for_stream.rs:96`), the shape definition (`src/ops/types/shared_types.rs:204`) and the error-member catalog — never a construction site.

The condition is reachable. `StreamARN` on all three operations targets `ResourceARN`, whose `@pattern` `^arn:[a-z\d-]+:kinesisvideo:[a-z0-9-]+:[0-9]+:[a-z]+/[a-zA-Z0-9_.-]+/[0-9]+$` leaves the resource KIND open, and this service mints two kinds — `stream/<name>/<millis>` and `channel/<name>/<millis>`. A SIGNALING-CHANNEL ARN therefore satisfies the modeled pattern, passes the request walk, and reaches the handler as a `StreamARN`. There it goes through `RegionStore::resolve`, which looks an ARN up in `stream_arn_index` alone, misses, and yields `LookupError::NotFound`; every one of the three handlers maps that to `ResourceNotFoundException` (404) carrying `STREAM_NOT_FOUND_MESSAGE` ("The requested stream is not found or not active."). So the one input class the declared 400 can be about — an ARN of this service that is not a stream's — is answered as an absent stream instead, and the modeled error is dead code.

The crate can already tell the two kinds apart and does so on the SIBLING tagging surface: `resource_not_found_message` branches on `arn_resource_kind(resource_arn)` to decide whether an ARN named a stream or a channel, and `TagResource`/`UntagResource`/`ListTagsForResource` call it. The stream-keyed trio never consults that helper, so a channel ARN handed to `/tagStream` is indistinguishable, in the answer, from a stream that was deleted.

All three handlers share the defect through the same `lookup_error` translation; the description names all three files because one fix belongs in each.

## Evidence

MODEL — `smithy_query(query="shape", shape="InvalidResourceFormatException")`:
  {"shape_id": "com.amazonaws.kinesisvideo#InvalidResourceFormatException", "errorKind": "client", "httpError": 400, "doc": "<p>The format of the <code>StreamARN</code> is invalid.</p>"}
and `smithy_query(query="operation", operation="TagStream,UntagStream,ListTagsForStream")` lists it in the errors of each, beside `StreamARN` → `{"target": "ResourceARN", "pattern": "^arn:[a-z\\d-]+:kinesisvideo:[a-z0-9-]+:[0-9]+:[a-z]+/[a-zA-Z0-9_.-]+/[0-9]+$"}` — a pattern that admits `…:channel/<name>/<millis>` as readily as `…:stream/<name>/<millis>`.

HANDLER — the operation's own doc header repeats the trigger, `src/ops/tag_stream.rs:67`:
  "//! * `InvalidResourceFormatException` (HTTP 400) — The format of the StreamARN is invalid."
and the variant exists, `src/ops/tag_stream.rs:95`:
  "    InvalidResourceFormatException(InvalidResourceFormatException),"
but the ONLY two answers the identifier path can give are, `src/ops/tag_stream.rs:232-245`:
  "fn lookup_error(error: crate::state::LookupError) -> TagStreamError {
    match error {
        crate::state::LookupError::NotExactlyOneIdentifier => {
            TagStreamErrorModeled::InvalidArgumentException(InvalidArgumentException { … })
        }
        crate::state::LookupError::NotFound => {
            TagStreamErrorModeled::ResourceNotFoundException(ResourceNotFoundException {
                message: Some(crate::state::STREAM_NOT_FOUND_MESSAGE.to_string()),"
The same two-outcome `lookup_error` is repeated verbatim in `src/ops/untag_stream.rs:207-220` and `src/ops/list_tags_for_stream.rs:206-219`.

WHY A CHANNEL ARN LANDS ON `NotFound` — `src/state.rs:1479-1485`:
  "            (None, Some(arn)) => self
                .stream_arn_index
                .get(arn)
                .cloned()
                .ok_or(LookupError::NotFound)?,"

THE HELPER THE SIBLING SURFACE USES AND THIS ONE DOES NOT — `src/state.rs:475-480`:
  "pub fn resource_not_found_message(resource_arn: &str) -> &'static str {
    match arn_resource_kind(resource_arn) {
        Some(RESOURCE_KIND_STREAM) => STREAM_NOT_FOUND_MESSAGE,
        _ => CHANNEL_NOT_FOUND_MESSAGE,"
called from `src/ops/tag_resource.rs:180`:
  "                            crate::state::resource_not_found_message(input.resource_arn.as_str())"
with the kind reader itself at `src/state.rs:1736-1740`:
  "fn arn_resource_kind(arn: &str) -> Option<&str> {
    let resource = arn.splitn(6, ':').nth(5)?;
    let kind = resource.split('/').next()?;"

TEST COVERAGE: none. `grep -r InvalidResourceFormat tests/` returns no match, and no test in `tests/all/stream_tags.rs` sends a `channel/...` ARN to `/tagStream`, `/untagStream` or `/listTagsForStream` (the only cross-kind ARNs in the suite sit on the channel surface, e.g. `tests/all/signaling_channel_lifecycle.rs:654`). So no existing test pins the current 404 for this input, and no comment in the crate states a reason for it.

## Steps to Reproduce

1. POST /createSignalingChannel with {"ChannelName":"cam"} and note the returned ChannelARN, e.g. arn:aws:kinesisvideo:us-east-1:000000000000:channel/cam/1700000000000. Poll /describeSignalingChannel until ChannelInfo.ChannelStatus is ACTIVE.
2. POST /tagStream with {"StreamARN":"<that ChannelARN>","Tags":{"k":"v"}} — the value satisfies ResourceARN's @pattern, so the request walk admits it and the handler runs.
3. Observe the answer: 404 ResourceNotFoundException with message "The requested stream is not found or not active." — the same answer a deleted stream's ARN gets. The modeled 400 InvalidResourceFormatException the operation declares for a StreamARN whose format is invalid is never produced.
4. Repeat with POST /untagStream {"StreamARN":"<that ChannelARN>","TagKeyList":["k"]} and POST /listTagsForStream {"StreamARN":"<that ChannelARN>"} — both answer the identical 404.
5. Contrast the sibling surface: POST /TagResource with {"ResourceARN":"<that ChannelARN>","Tags":[{"Key":"k","Value":"v"}]} resolves the ARN through resource_record/arn_resource_kind and reports the CHANNEL-shaped sentence, proving the crate already reads an ARN's resource kind on the path that needs it.
6. Grep the crate: `grep -rn 'InvalidResourceFormatException' services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src` returns only the three enum variant declarations, the shape definition and the error-member catalog — no construction site anywhere.
