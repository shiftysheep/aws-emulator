Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.route53recoverycluster#ToggleCustomerAPI
Issue-Commit: ed3f8b386e7565959bf38f3ff50f1a7fa5da7381

# ListRoutingControls hand-rolls its NextToken codec instead of service_common::page_tokens, which this crate already depends on

_Filed: 2026-12-19T01:22:02Z_
_Operation: ListRoutingControls | Class: maintainability_

> _Note: this issue was identified against the code base at commit `ed3f8b386e7565959bf38f3ff50f1a7fa5da7381`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/ops/list_routing_controls.rs` writes its own page-token codec: `cursor_scope`, `encode_cursor` and `decode_cursor` build the cursor as `hex("v2|<cluster id>|<ControlPanelArn>|<resume-at ARN>")` and read it back by hex-decoding, splitting on `|`, and comparing the version tag, the scope field and the panel field.

The workspace already carries that exact span as a shared module — `service_common::page_tokens` — and this crate already depends on `service-common` (`Cargo.toml:16`). That module supplies the three pieces the handler spells out by hand: `page_token(key, cursor)` / `page_cursor(key, token)` for the opaque rendering and read-back of an authenticated cursor, and `scope_digest(scope)` for the fixed-width stand-in for "the sequence this cursor belongs to" (which is what the hand-rolled `scope` and `panel` fields are). It is used that way by dozens of sibling services in this repo (e.g. `services/service-com-amazonaws-xray-awsxray/src/state/trace_pages.rs:336,355`, `services/service-com-amazonaws-context-context/src/state.rs:714-732`).

Because the hand-rolled encoding carries no authenticator, the two ends can — and do — mean different things: the handler's own module doc claims that "a token this service did not issue … is a `ValidationException` (400)", while `decode_cursor` accepts any hex string of the form `v2|<scope>|<panel>|<anything>`, including one the caller assembled, and serves it as a position. The comment under `encode_cursor` admits this ("The encoding carries no integrity protection and is not meant to"), so the doc above and the codec below already disagree about what a token is.

Adopting the shared module removes the hand-written field layout, the version tag, the split/compare and the issued-vs-assembled question in one move, and leaves the field layout in a single place instead of once in `encode_cursor` (a `format!`) and once in `decode_cursor` (a `split('|')` plus three comparisons) where the two can drift.

The fix keeps the wire contract: `NextToken` stays an opaque string the caller hands back verbatim, and every behaviour the suites pin stays — an undecodable value, a value this build cannot read and a value bound to another cluster endpoint or another `ControlPanelArn` all stay `ValidationException` (400), and a genuine token still names a POSITION so a page resumes past a routing control the control plane deleted between two pages.

## Evidence

The shared module declares itself the one implementation of this span —
`services/common/src/page_tokens.rs:3`: "//! The ONE way a service tells a continuation token it ISSUED from one a caller built."
`services/common/src/page_tokens.rs:7-11`: "so a read that only checks the token's SHAPE honours any value of that shape, and a caller can name a position the service never offered: the first page of a report it was paging past, a position far in the future, a position under another filter. What the services' APIs document for such a value is a refusal (an invalid-token error), not a page."
`services/common/src/page_tokens.rs:251-255`: "/// The ONE rendering of an authenticated cursor … pub fn page_token(key: &PageTokenKey, cursor: &str) -> String"
`services/common/src/page_tokens.rs:268-289`: "/// A fixed-width stand-in for the SEQUENCE a cursor belongs to … pub fn scope_digest(scope: &str) -> String"

This crate already depends on it —
`services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/Cargo.toml:16`: "service-common = { path = \"../common\" }"

And hand-rolls the same span anyway —
`services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/src/ops/list_routing_controls.rs:148-150`: "fn cursor_scope(addressed: Option<AddressedCluster<'_>>) -> &str { addressed.map_or(\"\", AddressedCluster::id) }"
`…/src/ops/list_routing_controls.rs:173-183`: "fn encode_cursor(…) -> String { hex::encode(format!(\"{CURSOR_VERSION}|{}|{}|{resume_at}\", cursor_scope(addressed), control_panel_arn.unwrap_or_default())) }"
`…/src/ops/list_routing_controls.rs:196-214`: "let raw = hex::decode(token).ok()?; … let mut fields = decoded.split('|'); … if version != CURSOR_VERSION || fields.next().is_some() { return None; } if scope != cursor_scope(addressed) { return None; } if panel != control_panel_arn.unwrap_or_default() { return None; }"

The two ends already disagree about what a token is —
`…/src/ops/list_routing_controls.rs:27-30`: "//! for is a `ResourceNotFoundException`; a token this service did not issue — one it cannot / //! decode, one in a form this build does not know, or one issued for another listing / //! (another cluster endpoint, or another `ControlPanelArn`) — is a `ValidationException` / //! (400)."
`…/src/ops/list_routing_controls.rs:157-158`: "/// opaque token the model describes rather than parsing it. The encoding carries no / /// integrity protection and is not meant to: what a token may do is decided when it is read"

Siblings that do use the shared module —
`services/service-com-amazonaws-xray-awsxray/src/state/trace_pages.rs:336`: "::service_common::page_tokens::page_token(key, &cursor)"
`services/service-com-amazonaws-context-context/src/state.rs:732`: "let cursor = ::service_common::page_tokens::page_cursor(key, token)?;"

Test coverage that must keep passing unchanged:
- `tests/all/routing_control_toggle.rs:410` `a_next_token_is_only_valid_for_the_call_that_issued_it` — the "not a token at all", "a token in a version this build does not know", "a token carrying more fields than the encoding has" and replayed-under-another-filter rows all assert 400 `ValidationException`.
- `tests/all/routing_control_toggle.rs:520+` `a_page_resumes_at_the_position_a_decodable_token_names` and the deleted-resume-control row — a genuine token still names a position.
- `tests/all/page_token_listing_binding.rs:240` — a token is served only by a call asking for the listing it was issued for.
- the in-module unit test `a_cursor_decodes_only_for_the_listing_it_was_issued_for` (`src/ops/list_routing_controls.rs:467`) — same assertions, with the store's key threaded in.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/src/ops/list_routing_controls.rs` and read `cursor_scope` (line 148), `encode_cursor` (line 173) and `decode_cursor` (line 191): the cursor's four-field layout is written once as a `format!` and once as a `split('|')` with three field comparisons.
2. Open `services/common/src/page_tokens.rs` and read lines 3-23 and 245-291: `page_token` / `page_cursor` / `scope_digest` are the workspace's declared single implementation of exactly that span (opaque rendering, read-back, and a fixed-width identity for the sequence a cursor belongs to).
3. Confirm the dependency is already present: `services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/Cargo.toml:16` names `service-common`.
4. Confirm the hand-rolled codec and the handler's own doc disagree: line 27-30 says a token this service did not issue is refused 400, while `decode_cursor` accepts any hex of `v2|<scope>|<panel>|<anything>` — as line 157-158 admits ("carries no integrity protection").
5. Grep `rg 'page_tokens::(page_token|page_cursor|scope_digest)' services` to see the sibling services that reach for the shared module instead of writing the span again.
