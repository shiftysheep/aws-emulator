Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: 333c434ccdb0ab710a869caac29a65d04b541382

# The NextToken-to-start-key resolution is copied verbatim into all six List handlers instead of living beside the cursor codec in state.rs

_Filed: 2026-12-29T05:54:36Z_
_Operation: ListApplicationAssociations | Class: maintainability_

> _Note: this issue was identified against the code base at commit `333c434ccdb0ab710a869caac29a65d04b541382`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`state.rs` owns the cursor codec (`cursor_scope`, `encode_cursor`, `decode_cursor`) and the page-size conversion (`page_size`) precisely so the six listings "agree on one implementation of each instead of carrying a copy apiece that can drift apart" (its module header). The step BETWEEN those two — turning the request's `NextToken` into the inclusive start key, which is "no token -> start at the beginning" / "a token this service did not mint -> refuse" — is still written out once per listing: the same six-line `match input.next_token.as_deref()` over `decode_cursor(...).ok_or_else(..)?`, in all six handlers.

That is one rule implemented six times, so the copies can drift: one listing can come to read an undecodable token as "from the beginning" (the exact regression a previous fix had to make for `ListApplications`), or to forget the `?` and page from a position nothing was reported at, while the other five keep the rule — and nothing in the crate states the rule in one place. The shape of the fix is the one the page-size duplication already got: the shared half (decode-or-nothing for this scope) moves beside `decode_cursor` in `state.rs`, and each handler keeps only its own modelled error variant, which is the only part that genuinely differs per operation (`ListApplicationsErrorModeled`, `ListDataIntegrationsErrorModeled`, ...).

Every response and every existing test stays byte-identical: the refusal keeps its status, error and sentence, and the accepted-token path keeps the same inclusive start key.

## Evidence

state.rs's module header states the rule this step breaks (services/service-com-amazonaws-appintegrations-amazonappintegrationservice/src/state.rs:3-12):
```
//! Besides the state struct itself this module holds the few helpers the
//! application, event-integration and data-integration handlers share — ARN
//! construction, identifier resolution ... and the list page size and cursor
//! codec —
//! so the operation files agree on one implementation of each instead of carrying a
//! copy apiece that can drift apart.
```

The shared half that DOES live there (state.rs:1965-1982):
```
pub fn decode_cursor(token_key: &PageTokenKey, token: &str, scope: &str) -> Option<String> {
...
pub fn page_size(max_results: Option<i32>) -> usize {
```

Copy 1 — src/ops/list_data_integrations.rs:167-178:
```
        let start_at = match input.next_token.as_deref() {
            None => None,
            Some(token) => Some(
                crate::state::decode_cursor(&token_key, token, &scope).ok_or_else(|| {
                    ListDataIntegrationsErrorModeled::InvalidRequestException(
                        InvalidRequestException {
                            message: Some("The specified NextToken is not valid.".to_string()),
                        },
                    )
                })?,
            ),
        };
```

Copy 2 — src/ops/list_event_integrations.rs:163-174:
```
        let start_at = match input.next_token.as_deref() {
            None => None,
            Some(token) => Some(
                crate::state::decode_cursor(&token_key, token, &scope).ok_or_else(|| {
                    ListEventIntegrationsErrorModeled::InvalidRequestException(
                        InvalidRequestException {
                            message: Some("The specified NextToken is not valid.".to_string()),
                        },
                    )
                })?,
            ),
        };
```

The remaining four copies, same block: src/ops/list_applications.rs:172-181, src/ops/list_application_associations.rs:184-195, src/ops/list_data_integration_associations.rs:184-195, src/ops/list_event_integration_associations.rs:173-184.

Test coverage that must stay unchanged: tests/all/list_page_cursors.rs:3-4 ("The `NextToken` every listing of this service honours: one it ISSUED, and nothing else.") drives all six listings over issued, fabricated and sibling-scope tokens, and tests/all/list_page_size.rs:3-9 drives all six over the page-size table.

## Steps to Reproduce

1. Open src/ops/list_applications.rs, list_event_integrations.rs, list_data_integrations.rs, list_application_associations.rs, list_data_integration_associations.rs and list_event_integration_associations.rs side by side.
2. Observe the identical `let start_at = match input.next_token.as_deref() { None => None, Some(token) => Some(decode_cursor(..).ok_or_else(..)?) };` block in each — six copies of one rule.
3. Compare with state.rs:1965-1982, where the two neighbouring steps of the same pipeline (`decode_cursor`, `page_size`) are each written once and called by all six.
4. Note state.rs:3-12, which claims the handlers 'agree on one implementation of each instead of carrying a copy apiece that can drift apart' for exactly this pipeline.
