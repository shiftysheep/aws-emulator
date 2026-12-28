Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.computeoptimizerautomation#ComputeOptimizerAutomationService
Issue-Commit: b44d8c2f7206e914a5155a48437458007b7442e3

# ListAutomationEventSummaries documents a nextToken refusal for a cursor its keyed group walk cannot refuse, so the branch under it is dead

_Filed: 2026-12-28T05:19:38Z_
_Operation: ListAutomationEventSummaries | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `b44d8c2f7206e914a5155a48437458007b7442e3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListAutomationEventSummaries` pages its `eventStatus` groups with `crate::state::resume_keyed_page`, passing a `key` closure that returns the group's own key for every row. The handler's own comment above that call explains at length that a KEYED walk deliberately does not behave like the positioned one: "A status does not move: the groups after it are the walk's own remainder even once the group itself is gone", and it names reporting "an empty page and no `nextToken` for a result set that still holds rows" as what `resume_page` would do instead. The code agrees: `walk_page`'s keyed arm hardcodes `reached` to `true` with the comment "there is no position here to refuse", and every token this listing mints carries `resume_after: page.last().and_then(&key)`, which is always `Some(..)` because `resume_keyed_page` supplies `|item| Some(key(item))` over a `key` that returns a plain `String`.

So `resume_keyed_page` returns `Some(..)` for every token this operation can be presented with that got past the fingerprint check, and two things sit on top of it that say otherwise:

* `let Some((groups, next_token)) = served else { return Err(unissued_token()) }` is a branch no request can reach;
* `unissued_token`'s own doc states this operation's 400 is for "one that decodes to no cursor at all, **or one naming a position the sequence of groups this listing pages does not reach**" — the second clause being exactly the case the handler comment 40 lines above argues the keyed walk does NOT produce.

The code is the side the crate's paging tests fix; the `unissued_token` doc sentence is the side that is wrong, and it contradicts the handler comment in the SAME file. A reader of this handler is told, in one place, that a stale cursor keeps walking the suffix after its key and, in another, that such a cursor is refused 400.

Scope note: the other listings of this crate that page keyed or positioned sequences carry the same stale sentence and are tracked separately; this handler is not among the files that enumeration cites, so fixing those leaves this one stating the refusal it cannot make.

## Evidence

The handler's comment, which says the keyed walk has no position to refuse — services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/src/ops/list_automation_event_summaries.rs:338-349:
```
        // `crate::state::resume_keyed_page` resumes at the first group whose
        // status sorts after the one the previous page stopped at, rather than
        // counting positions off the front of a sequence this call re-derives.
        ...
        // twice or (as `resume_page` would, on a sequence that no longer reaches
        // the position) reporting an empty page and no `nextToken` for a result
        // set that still holds rows, which a client reads as the authoritative
        // end of the walk. A status does not move: the groups after it are the
        // walk's own remainder even once the group itself is gone.
```

The always-`Some` key it pages with — list_automation_event_summaries.rs:352-359:
```
        let served: Option<(Vec<crate::state::ActionGroup>, Option<String>)> =
            crate::state::resume_keyed_page(
                grouped,
                cursor.as_ref(),
                page_size,
                query_fingerprint,
                |group| group.key.clone(),
            );
```

The unreachable branch — list_automation_event_summaries.rs:360-362:
```
        let Some((groups, next_token)) = served else {
            return Err(unissued_token());
        };
```

The contradicting doc in the same file — list_automation_event_summaries.rs:399-402:
```
/// The modelled 400 for a `nextToken` this operation did not issue: one that
/// decodes to no cursor at all, or one naming a position the sequence of groups
/// this listing pages does not reach.
fn unissued_token() -> ListAutomationEventSummariesError {
```

Why no token of this listing can reach the refusal — src/state.rs:4737-4745 (`resume_keyed_page` always supplies a key):
```
        |item| Some(key(item)),
    );
    reached.then_some((page, next_token))
```
src/state.rs:4820-4830 (the keyed arm hardcodes `reached`):
```
    let (resumed_at, reached) = match after {
        // Keyed: the first item the previous page's last key sorts before. Every
        // key is a position this sequence either still holds or has had the item
        // of removed, and the suffix after a removed key is the walk's own
        // remainder, so there is no position here to refuse.
        Some(after) => (
            items
                .by_ref()
                .find(|item| key(item).is_none_or(|item_key| item_key.as_str() > after)),
            true,
        ),
```
src/state.rs:4846-4851 (every minted token carries that key, so `after` is always `Some`):
```
    let next_token = has_more.then(|| {
        encode_page_token(&PageCursor {
            offset: offset.saturating_add(page.len()),
            filter_fingerprint,
            resume_after: page.last().and_then(&key),
        })
    });
```

Test coverage: tests/all/event_summary_group_cursor.rs drives this listing's cursor across writes that move events between status groups, and tests/all/page_token_refusals.rs covers the refusals these listings do answer; no test asserts that `ListAutomationEventSummaries` refuses a token whose group the sequence no longer holds — the suites pin the suffix-after-the-key behaviour the `unissued_token` doc denies.

## Steps to Reproduce

1. Read src/ops/list_automation_event_summaries.rs:399-401: this operation's 400 is documented as covering "one naming a position the sequence of groups this listing pages does not reach", and :360-362 answers `unissued_token()` for that case.
2. Read the same file's :338-349: the handler comment states the opposite for the very walk it then calls — a keyed resume takes "the groups after it ... even once the group itself is gone", never an empty page and no token.
3. Follow `resume_keyed_page` to src/state.rs:4737-4745: it forwards `cursor.resume_after` as `after` and `|item| Some(key(item))` as the key, then answers `reached.then_some(..)`.
4. Read src/state.rs:4820-4830: with `after = Some(..)` the arm returns `reached = true` unconditionally ("there is no position here to refuse").
5. Read src/state.rs:4846-4851: every token this walk mints sets `resume_after` from that same always-`Some` key, and the fingerprint check in `page_entry_cursor` rejects any token another walk minted — so `after` is `Some(..)` for every token that reaches this walk, and the `else { return Err(unissued_token()) }` at :360-362 can never run.
6. Walk the listing: call ListAutomationEventSummaries with maxResults=1, take the nextToken, start automations so the group the token names loses every event, then resume with that token — the call is served (an empty or suffix page), never the documented 400.
