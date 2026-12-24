Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: 6f55ce40acba2bb5afc0ac26156ed8d4570d228f

# The "decode this listing's nextToken or refuse it" rule is spelled out three times in the list handlers instead of once beside the cursor codec

_Filed: 2026-12-14T13:44:29Z_
_Operation: ListMonitors | Class: maintainability_

> _Note: this issue was identified against the code base at commit `6f55ce40acba2bb5afc0ac26156ed8d4570d228f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The decision a paginated listing makes about an incoming `nextToken` — decode it under THIS listing's tag, resume at the key it names, and otherwise refuse the call with `invalid_next_token()` — is written out verbatim in all three list handlers (`ListMonitors`, `ListScopes`, `ListPerformanceMonitors`), differing only in the page tag constant and the operation's own error enum. The module that owns the codec (`src/state/page_tokens.rs`) already declares this rule in its own doc and already owns both halves it needs (`decode_page_token` and `invalid_next_token`), so the three copies are a rule implemented three times rather than once where it is documented. They can drift: a change to how an unissued cursor is treated (for example an empty token, or a token carrying no key) has to be made in three handlers, and a handler that is missed keeps the old behaviour while the module doc keeps describing the new one. A `resume_at(token_key, tag, next_token) -> Result<Option<String>, ValidationException>` in `page_tokens.rs`, with each handler only lifting the `ValidationException` into its own error variant, leaves every response byte-identical and every existing test unchanged.

## Evidence

The rule, stated once in the module that owns the codec — src/state/page_tokens.rs:4-10: "A listing's cursor is the service's own state, not a value a client composes: the only token that resumes a walk is one a page of that listing ISSUED, and anything else — a corrupted token, a truncated one, one another listing minted, one a caller built to look like a cursor — names no position in the sequence of pages and is refused ([`super::invalid_next_token`])." and src/state/page_tokens.rs:47 `pub fn decode_page_token(token_key: &PageTokenKey, tag: &str, token: &str) -> Option<String>`; src/state.rs:1748-1755: "every paginated list in this service refuses an unissued cursor with the same text" / `pub fn invalid_next_token() -> ValidationException`.

Copy 1 — src/ops/list_monitors.rs:168-184:
```
        let token_key = state.page_token_key;
        let after = match input.next_token.as_deref() {
            None => None,
            Some(token) => match crate::state::decode_page_token(
                &token_key,
                crate::state::MONITORS_PAGE_TAG,
                token,
            ) {
                Some(cursor) => Some(cursor),
                None => {
                    return Err(ListMonitorsErrorModeled::ValidationException(
                        crate::state::invalid_next_token(),
                    )
                    .into())
                }
            },
        };
```

Copy 2 — src/ops/list_scopes.rs:163-181:
```
        let token_key = state.page_token_key;
        let after = match input.next_token.as_deref() {
            None => None,
            Some(token) => {
                match crate::state::decode_page_token(
                    &token_key,
                    crate::state::SCOPES_PAGE_TAG,
                    token,
                ) {
                    Some(cursor) => Some(cursor),
                    None => {
                        return Err(ListScopesErrorModeled::ValidationException(
                            crate::state::invalid_next_token(),
                        )
                        .into())
                    }
                }
            }
        };
```

Copy 3 — src/ops/list_performance_monitors.rs:169-185:
```
        let token_key = state.page_token_key;
        let after = match input.next_token.as_deref() {
            None => None,
            Some(token) => match crate::state::decode_page_token(
                &token_key,
                crate::state::PERFORMANCE_MONITORS_PAGE_TAG,
                token,
            ) {
                Some(cursor) => Some(cursor),
                None => {
                    return Err(ListPerformanceMonitorsErrorModeled::ValidationException(
                        crate::state::invalid_next_token(),
                    )
                    .into())
                }
            },
        };
```

Test coverage that must stay green and unchanged: tests/all/page_cursor_authenticity.rs:3-14 drives the rule over "this service's three paginated LISTINGS (`ListScopes`, `ListMonitors`, `ListPerformanceMonitors`)" and asserts the single refusal sentence `"NextToken provided isn't valid."` (line 22) for every unissued form; src/state/page_tokens.rs:116-216 unit-tests `page_token`/`decode_page_token` over all three tags (`TAGS`, line 97).

## Steps to Reproduce

1. Open src/state/page_tokens.rs and read the module doc (lines 4-10) and `decode_page_token` (line 47): the rule for an unissued cursor is stated there, and the refusal renderer it names is `state::invalid_next_token`.
2. Open src/ops/list_monitors.rs:168-184, src/ops/list_scopes.rs:163-181 and src/ops/list_performance_monitors.rs:169-185: the same decode-or-refuse match is written three times, differing only in the page-tag constant and the error enum.
3. Change the rule in one copy (for example, treat an empty `nextToken` as absent): the other two listings keep the old behaviour while the module doc keeps describing one rule for all three.
4. Run the pinning suites — tests/all/page_cursor_authenticity.rs and the `page_tokens` unit tests — to confirm a consolidation into `page_tokens.rs` leaves every response and every assertion unchanged.
