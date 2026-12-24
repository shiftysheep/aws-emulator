Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.kinesisvideo#KinesisVideo_20170930
Issue-Commit: 854e795800d59204974f83fe0339ca1339833c9d

# Fold the "mint a NextToken only when a record is left over" rule into PageTokenCodec instead of open-coding it in all four listings

_Filed: 2026-12-21T20:00:05Z_
_Operation: ListStreams | Class: maintainability_

> _Note: this issue was identified against the code base at commit `854e795800d59204974f83fe0339ca1339833c9d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate deliberately keeps the two shared halves of pagination in one place — the token codec (`PageTokenCodec`) and the page bound (`page_bound`), both in `src/state/page_token.rs`, whose module header states that a per-listing difference is "this type's one parameter rather than a reason for each listing to spell the codec out again". The THIRD decision of the same pagination — "emit a `NextToken` only when the filtered sequence still has a leftover item, and carry the key of the LAST item the page reported" — is not folded in: it is open-coded, identically, in all four paginated listings (`ListStreams`, `ListSignalingChannels`, `ListEdgeAgentConfigurations`, `DescribeMappedResourceConfiguration`). Four copies of one rule can drift independently, and the copies have already drifted in form (three ask `matching.next()`, the fourth makes the iterator `.peekable()` and asks `matching.peek()`), so a future correction to the leftover test or to which key a token carries has to be made four times or the listings stop agreeing. The fix is a single seam beside the codec (e.g. a `PageTokenCodec` method taking "is anything left over" and the last page key) that each listing calls; every response byte and every existing test stays exactly as it is.

## Evidence

The crate's own statement that the shared halves of pagination live in ONE place — `src/state/page_token.rs:14-24`:

```
//! that distinction is the only thing
//! that differs between the listings, so it is this type's one parameter rather than a
//! reason for each listing to spell the codec out again.
...
//! The other half of the same pagination lives here too: [`page_bound`], how many items
//! one page of a listing carries. The listings differ in it only by the default
//! documented on each one's own `MaxResults` member, so that default is its one parameter
//! for the same reason the marker is the codec's.
```

The third decision, open-coded four times:

`src/ops/list_streams.rs:222-228`:
```
        // The token is emitted only when a stream is actually left over, so the last
        // page carries none.
        let next_token = matching.next().and_then(|_| {
            page.last()
                .and_then(|last| last.stream_name.as_deref())
                .map(|name| PAGE_TOKENS.encode(name))
        });
```

`src/ops/list_signaling_channels.rs:235-241`:
```
        // The token is emitted only when a channel is actually left over, so the last
        // page carries none.
        let next_token = matching.next().and_then(|_| {
            page.last()
                .and_then(|last| last.channel_name.as_deref())
                .map(|name| PAGE_TOKENS.encode(name))
        });
```

`src/ops/list_edge_agent_configurations.rs:216-222`:
```
        // The token is emitted only when a configuration is actually left over, so the
        // last page carries none.
        let next_token = matching.next().and_then(|_| {
            page.last()
                .and_then(|last| last.stream_name.as_deref())
                .map(|name| PAGE_TOKENS.encode(name))
        });
```

`src/ops/describe_mapped_resource_configuration.rs:211-221` — the already-drifted fourth copy (`.peekable()` / `matching.peek()` where the other three use `matching.next()`):
```
            .peekable();

        let page: Vec<MappedResourceConfigurationListItem> =
            matching.by_ref().take(page_size).collect();
        // The token is emitted only when a mapping is actually left over, so the last
        // page carries none.
        let next_token = matching.peek().and_then(|_| {
            page.last()
                .and_then(|last| last.arn.as_deref())
                .map(|arn| PAGE_TOKENS.encode(arn))
        });
```

Test coverage that pins the behaviour the fix must not change: `tests/all/listing_page_bound.rs:228-241` drives all four listings and asserts the token-presence rule —
```
        // The token states only whether a record is left over, so the bound and the stored
        // set together decide whether there is one at all.
        let token = answer
            .body
            .get("NextToken")
            .and_then(serde_json::Value::as_str);
        assert_eq!(
            token.is_some(),
            page < listing.stored,
```
and the codec itself is pinned by `src/state/page_token.rs` unit tests `a_minted_token_round_trips_to_its_resume_key`, `a_token_of_another_listing_is_not_a_resume_point` and `reading_a_next_token_answers_start_resume_or_not_this_listings`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/state/page_token.rs` and read the module header (lines 14-24): the per-listing marker and the per-listing documented default are each stated ONCE, as one parameter of a shared seam.
2. Grep the crate for `PAGE_TOKENS.encode`: it appears in four handler files (`list_streams.rs:227`, `list_signaling_channels.rs:240`, `list_edge_agent_configurations.rs:221`, `describe_mapped_resource_configuration.rs:220`).
3. Read each of the four surrounding blocks: the same rule — leftover item ⇒ encode the last reported item's key, otherwise no token — is written out four times, with the fourth using `.peekable()`/`peek()` where the others use `next()`.
4. Observe that changing the rule (for example which key a token carries, or how the leftover is detected) requires editing four handlers, and that `tests/all/listing_page_bound.rs` asserts the rule for all four listings from one table, so the copies are expected to agree.
