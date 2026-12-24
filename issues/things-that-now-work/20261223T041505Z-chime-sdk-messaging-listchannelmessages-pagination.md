Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: eaa87ba573878299d924be4b1df7ac35176d7eca

# A ListChannelMessages NextToken replayed under the other SortOrder silently repeats and skips messages instead of being refused

_Filed: 2026-12-23T04:15:05Z_
_Operation: ListChannelMessages | Class: pagination_

> _Note: this issue was identified against the code base at commit `eaa87ba573878299d924be4b1df7ac35176d7eca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListChannelMessages` builds its ordered view ascending by `CreatedTimestamp` and then REVERSES it when `SortOrder` is `DESCENDING`, before handing the view to the crate's one paging rule (`crate::state::page_of`). The cursor a `NextToken` carries is the message id, which is present in BOTH orderings of the same message set — so a token issued on an ASCENDING page and replayed with `SortOrder=DESCENDING` (or the reverse) is NOT refused: `page_of` finds the cursor's position in the reversed view and resumes after it, handing back a page that both REPEATS messages the caller already saw and SKIPS messages it never will.

That is exactly what the crate's own paging module declares cannot happen. `paged_views.rs` states that a token is refused when it was "issued for a view the request no longer asks for" and that "no row is repeated or skipped". A flipped `SortOrder` is a different view, and the refusal the module promises never fires for it because the refusal is keyed only on the cursor still being SOMEWHERE in the view, not on it still being at the position the token named.

Concretely, for messages m1..m5 appended in that order: an ASCENDING walk at `max-results=2` returns [m1, m2] and a token naming m2. Replaying that token with `SortOrder=DESCENDING` makes the view [m5, m4, m3, m2, m1]; m2 sits at index 3, so the page starts at index 4 and returns [m1] with no further token — m5, m4 and m3 are never reported and m1 is reported twice across the walk. The reverse direction (a DESCENDING token replayed ASCENDING) loses m1, m2, m3 and repeats m5.

## Evidence

The rule the crate states once, in `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state/paged_views.rs:11-20`:

```
//! * a `NextToken` names the LAST row of the previous page, so the page resumes at the row
//!   AFTER the cursor's position in THIS view;
//! * a token no cursor can be read out of is refused as the pagination-token failure it is
//!   ([`PageRefusal::Unresolvable`]), and a cursor this view no longer holds is refused on
//!   the view ([`PageRefusal::NotInView`]) — a token that named a record since deleted, or
//!   one issued for a view the request no longer asks for;
//! * a page carries at most the requested number of rows, taken from the resume position;
//! * a `NextToken` comes back exactly while rows remain beyond the page, and it names the
//!   page's own LAST row, so the next call resumes where this one stopped and no row is
//!   repeated or skipped.
```

The resume position is found by searching for the cursor VALUE anywhere in the view — `paged_views.rs:70-74`:

```
            view.iter()
                .position(|item| cursor_of(*item) == cursor)
                .ok_or_else(|| PageRefusal::NotInView(not_in_view_message(record)))?
                + 1
```

And the handler flips the view between calls while keeping the message id as the cursor — `src/ops/list_channel_messages.rs:282-297`:

```
        if sort_order == "DESCENDING" {
            view.reverse();
        }

        // A `NextToken` names the last message of the previous page, so this page
        // resumes at the one after it in THIS ordered view and can never repeat or skip
        // an entry — the one paging rule every listing of this service cuts its page by
        // ([`crate::state::page_of`]).
        let page = crate::state::page_of(
            &view,
            page_size,
            token_key,
            input.next_token.as_deref(),
            "message",
            |message| message.message_id.as_str(),
        )
```

The comment at `list_channel_messages.rs:286-289` claims the page "can never repeat or skip an entry"; the reverse at line 283 is what makes that false.

Test coverage: `tests/all/channel_messaging.rs:968-1026` (`list_channel_messages_pages_the_whole_ordered_view_exactly_once`) walks every case with ONE fixed `sort_order` per case (`PageCase.sort_order` is set once and reused for the whole walk), so no existing test replays a token under the other order. `tests/all/paged_listings.rs` carries no `SortOrder` case at all (grep for `SortOrder` in `tests/all/paged_listings.rs` returns nothing).

## Steps to Reproduce

1. CreateChannel under an app instance, then SendChannelMessage five times with PERSISTENT content m1..m5, in that order.
2. GET /channels/{ChannelArn}/messages?sort-order=ASCENDING&max-results=2 — observe [m1, m2] and a NextToken.
3. Re-issue the same request with the returned next-token but sort-order=DESCENDING.
4. Observe HTTP 200 with a page containing m1 (already reported) and NO NextToken: m5, m4 and m3 are never reported. Expected per paged_views.rs: the token names a position in a view the request no longer asks for, so it is refused (PageRefusal::NotInView) rather than resumed.
