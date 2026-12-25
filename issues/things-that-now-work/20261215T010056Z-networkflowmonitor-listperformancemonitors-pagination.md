Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: bee8f6dd66f9de5cd958f3d7d96623794fdf5ce3

# A listing nextToken is not scoped to the filters in force, so a cursor issued under one filter resumes a differently-filtered walk and silently skips records

_Filed: 2026-12-15T01:00:56Z_
_Operation: ListPerformanceMonitors | Class: pagination_

> _Note: this issue was identified against the code base at commit `bee8f6dd66f9de5cd958f3d7d96623794fdf5ce3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The cursor a paginated listing of this crate hands out carries only the listing's TAG and the store key the next page starts at. Nothing in it names the FILTERED sequence the position was taken in, and `decode_page_token` checks nothing beyond the tag, so a token issued by `ListPerformanceMonitors?monitorStatus=X` is accepted verbatim by `ListPerformanceMonitors?monitorStatus=Y`, by `?monitorType=...`, and by the unfiltered call. The walk then resumes at that key inside a sequence the position means nothing in: every record ordered BEFORE the cursor that matches the new filter is skipped, so a client that changes (or drops) a filter while paging — or replays a saved cursor under a different filter — reads a page that silently omits matching monitors and is given no refusal to notice it by.

This contradicts both the rule the crate's own cursor module states for itself and the rule of the page-token module that module names as its authority. The crate's module doc says "the only token that resumes a walk is one a page of that listing ISSUED", and goes to the trouble of tagging each listing so "a token minted by one list is not accepted by another" — but within one listing it lets a token cross between two different walks. The shared module states the general form of the same rule and vends the fixed-width stand-in a reader uses to enforce it (`scope_digest`), which this crate never calls.

The same helper (`crate::state::page` / `page_token` / `decode_page_token`) serves `ListMonitors` and `ListScopes` too; `ListMonitors` has the identical filter (`monitorStatus`), so the same skip happens there. This issue is filed against `ListPerformanceMonitors` — the listing with TWO filters, which can be crossed in both directions — because the (ListMonitors, pagination) slot already holds a different, unrelated defect (20261212T072334Z, the clear-text name cursor). `ListScopes` takes no filter and is unaffected.

## Evidence

The rule in the module this crate's cursor module names as its authority — services/common/src/page_tokens.rs:222-225:
```
/// A cursor names a position in ONE sequence, so it carries the identity of that
/// sequence — the collection walked, the parent it was taken under, the filters in
/// force — and a reader refuses a token whose scope is not its own rather than seeking
/// into a sequence the position means nothing in.
```
(the stand-in it vends for exactly that: `pub fn scope_digest(scope: &str) -> String`, services/common/src/page_tokens.rs:237 — grep shows no call to `scope_digest` anywhere in this crate.)

The crate naming that module as its authority, and stating the same rule for itself — services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/state/page_tokens.rs:6-10:
```
//! A listing's cursor is the service's own state, not a value a client composes: the
//! only token that resumes a walk is one a page of that listing ISSUED, and anything
//! else — a corrupted token, a truncated one, one another listing minted, one a caller
//! built to look like a cursor — names no position in the sequence of pages and is
//! refused ([`super::invalid_next_token`]).
```
and src/state.rs:1917-1918 / 1921-1925: "The listing a page token belongs to, so a token minted by one list is not accepted by another" / "A tag names the listing a cursor belongs to".

What the token actually carries — src/state/page_tokens.rs:33-35:
```
pub fn page_token(token_key: &PageTokenKey, tag: &str, key: &str) -> String {
    ::hex::encode(token_key.mint(&format!("{tag}{key}")))
}
```
and what the reader checks — src/state/page_tokens.rs:47-52:
```
pub fn decode_page_token(token_key: &PageTokenKey, tag: &str, token: &str) -> Option<String> {
    let raw = ::hex::decode(token).ok()?;
    let cursor = token_key.cursor_of(&raw)?;
    let key = cursor.strip_prefix(tag).filter(|key| !key.is_empty())?;
    (page_token(token_key, tag, key) == token).then(|| key.to_string())
}
```
— tag plus key, nothing about the filters.

The handler that decodes before it applies the filters — src/ops/list_performance_monitors.rs:170-185 decodes with `PERFORMANCE_MONITORS_PAGE_TAG` alone, and only then (lines 192-197):
```
        let wanted_status = input.monitor_status.as_deref();
        let wanted_type = input.monitor_type.as_deref();
        let matching = state.performance_monitors.iter().filter(|(_, monitor)| {
            wanted_status.is_none_or(|status| monitor.monitor_status.as_wire() == status)
                && wanted_type.is_none_or(|monitor_type| monitor.monitor_type == monitor_type)
        });
```
with the cursor applied as a bare lower bound on the filtered walk — src/state/page_tokens.rs:75-76:
```
    let cursor = after.unwrap_or_default().to_string();
    let mut remaining = items.skip_while(move |(key, _)| key.as_str() < cursor.as_str());
```

Test coverage: tests/all/page_cursor_authenticity.rs drives the authenticity rules over all three listings (forgery table, lines 262-320) and src/state/page_tokens.rs:116-216 unit-tests tag separation (`a_minted_token_resumes_the_position_it_names` asserts one listing's token resumes no OTHER listing) — no test anywhere hands a token back under a different FILTER, so nothing pins the current acceptance.

## Steps to Reproduce

1. Create three performance monitors in one store — pm-a, pm-b, pm-c (one name per record, so the walk order is pm-a < pm-b < pm-c).
2. Immediately, while all three are still PENDING (state::PROVISIONING_DELAY is 500ms), call GET /performance-monitors?maxResults=1&monitorStatus=PENDING — the page is [pm-a] and the response carries a nextToken whose cursor is pm-b.
3. Wait past the provisioning delay so every monitor has settled to ACTIVE.
4. Call GET /performance-monitors?maxResults=25&monitorStatus=ACTIVE&nextToken=<that token> — the token is accepted (the tag matches) and the page is [pm-b, pm-c]. pm-a matches the ACTIVE filter and appears on no page of either walk, and the client is given no ValidationException to tell it the cursor belongs to another sequence, although services/common/src/page_tokens.rs:222-225 says "a reader refuses a token whose scope is not its own rather than seeking into a sequence the position means nothing in".
5. The same with the type filter and with no filter at all: GET /performance-monitors?nextToken=<a token minted under monitorStatus=PENDING> resumes the unfiltered walk at pm-b and omits pm-a.
6. Confirm the scope of the defect: grep the crate for `scope_digest` — the stand-in the shared module vends for naming a cursor's sequence is never called, and `decode_page_token` (src/state/page_tokens.rs:47-52) compares only the listing tag.
