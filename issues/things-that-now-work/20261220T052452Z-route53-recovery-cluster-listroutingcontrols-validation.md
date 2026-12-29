Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.route53recoverycluster#ToggleCustomerAPI
Issue-Commit: 9860cb6d81bd358a4d0c8d2ca4f0b4d1a17764c3

# ListRoutingControls serves any caller-built NextToken of the right shape instead of refusing a token it did not issue

_Filed: 2026-12-20T05:24:52Z_
_Operation: ListRoutingControls | Class: validation_

> _Note: this issue was identified against the code base at commit `9860cb6d81bd358a4d0c8d2ca4f0b4d1a17764c3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListRoutingControls` mints its `NextToken` as a bare hex encoding of the plaintext cursor `"v2|<cluster id>|<ControlPanelArn>|<resume ARN>"` and reads it back with nothing but a hex decode, a field-count check, a literal version-tag comparison and two string comparisons against the listing the current request asks for. There is no authenticator over the cursor, so the check is a SHAPE check: any caller can hand-build `hex("v2|alpha-1111||arn:aws:route53-recovery-control::000000000000:controlpanel/p0/routingcontrol/r0")` and be served a page resuming at a position this service never offered (and, in particular, skipping every routing control that sorts below the ARN it wrote in).

Two things in the repo say that is not what should happen:

1. The handler's OWN module doc states the rule as a refusal of a token this service did not issue, which a shape-only check cannot deliver: a forged token is not one this service issued, yet it is answered with a 200 page rather than the documented `ValidationException` (400).
2. `service-common` — ALREADY a dependency of this crate (`Cargo.toml:16`) — carries `page_tokens::PageTokenKey`, documented as "The ONE way a service tells a continuation token it ISSUED from one a caller built", and its module doc names precisely this failure mode. Dozens of sibling services in the tree (athena, billing, glue, launchwizard, interconnect, chimesdkidentity, autoscaling, …) mint and verify their page tokens through it; this crate hand-rolled an unauthenticated codec beside it.

In fairness, `encode_cursor`'s own doc asserts "The encoding carries no integrity protection and is not meant to". That sentence states the fact but offers no reason for diverging from the shared facility the crate already links, and it sits directly against the handler doc's promise above — the workspace's designated answer to "is this a token I issued?" is `PageTokenKey`, and the crate never mentions it.

Fix is to mint/verify the cursor through `service_common::page_tokens` (a key held on this service's own state, as the other services hold it), keeping the existing listing binding (cluster scope + ControlPanelArn) inside the authenticated cursor so the already-pinned cross-listing refusal is unchanged. Only the opaque token bytes change.

## Evidence

SHARED FACILITY THIS CRATE ALREADY DEPENDS ON — `services/common/src/page_tokens.rs:3-17`:
```
//! The ONE way a service tells a continuation token it ISSUED from one a caller built.
//!
//! A paginated read hands back an opaque `NextToken` ... The position the token names
//! travels INSIDE it — there is no page kept on the side to look up — so a read that only
//! checks the token's SHAPE honours any value of that shape, and a caller can name a
//! position the service never offered: the first page of a report it was paging past, a
//! position far in the future, a position under another filter. What the services' APIs
//! document for such a value is a refusal (an invalid-token error), not a page.
//!
//! So a token carries an AUTHENTICATOR over its own cursor, computed under a secret the
//! issuing store draws from the system's randomness and never reveals ([`PageTokenKey`])
```
Already a dependency — `services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/Cargo.toml:16`:
```
service-common = { path = "../common" }
```

THE PROMISE — `services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/src/ops/list_routing_controls.rs:27-30`:
```
//! for — is a `ResourceNotFoundException`; a token this service did not issue — one it cannot
//! decode, one in a form this build does not know, or one issued for another listing
//! (another cluster endpoint, or another `ControlPanelArn`) — is a `ValidationException`
//! (400).
```
and `list_routing_controls.rs:185-187`:
```
/// The routing control ARN `token` resumes at, or `None` when it is not a token this
/// operation issued for this same listing — the same cluster endpoint AND the same
/// `ControlPanelArn` filter.
```

THE CODE THAT CANNOT KEEP IT — `list_routing_controls.rs:178-182` (mint) and `:196-214` (read back):
```
    hex::encode(format!(
        "{CURSOR_VERSION}|{}|{}|{resume_at}",
        cursor_scope(addressed),
        control_panel_arn.unwrap_or_default()
    ))
...
    let raw = hex::decode(token).ok()?;
    let decoded = String::from_utf8(raw).ok()?;
    let mut fields = decoded.split('|');
    let (version, scope, panel, resume_at) = (...);
    if version != CURSOR_VERSION || fields.next().is_some() { return None; }
    if scope != cursor_scope(addressed) { return None; }
    if panel != control_panel_arn.unwrap_or_default() { return None; }
    Some(resume_at.to_string())
```
No authenticator is computed or verified anywhere in the file, so every value of that shape decodes — including one no page ever issued.

SELF-ACKNOWLEDGED, WITHOUT A REASON — `list_routing_controls.rs:156-161`:
```
/// opaque so a caller treats it as the opaque token the model describes rather than parsing
/// it. The encoding carries no integrity protection and is not meant to: what a token may do
/// is decided when it is read back, where [`decode_cursor`] re-checks the version tag and
/// re-binds the token to the listing THIS request asks for.
```

TEST COVERAGE: `tests/all/page_token_listing_binding.rs:240-244` pins only the CROSS-LISTING case — "a `NextToken` is served only by a call asking for the listing it was issued for … presented to any other listing it is a token that call did not issue, refused with HTTP 400 `ValidationException`". No test in this crate presents a caller-BUILT token for the listing being asked for, so nothing pins today's acceptance of one; sibling suites that do pin it for other services (e.g. `services/service-com-amazonaws-launchwizard-launchwizard/tests/all/pagination_token_authentication.rs:26`, `services/service-com-amazonaws-interconnect-interconnect/tests/all/page_cursors_are_only_what_the_listing_minted.rs:59`) build their values from `service_common::page_tokens::AUTHENTICATOR_BYTES`.

## Steps to Reproduce

1. Mount both ARC planes over one engine as `tests/all/common.rs` does, create a cluster with a control panel holding three routing controls through the control plane, and note the three minted RoutingControlArns (sorted ascending) and the cluster id in the published data-plane endpoint `/_aws/route53-recovery-cluster/<cluster id>`.
2. Without ever calling ListRoutingControls, compute a token by hand: `hex::encode(format!("v2|{cluster_id}||{third_arn}"))` — i.e. the plaintext cursor format from `encode_cursor`, naming the LAST routing control as the resume point.
3. POST `X-Amz-Target: ToggleCustomerAPI.ListRoutingControls` to that cluster endpoint with `{"NextToken": "<the hand-built token>"}`.
4. Observe HTTP 200 with a page that starts at the third routing control — the first two are silently skipped — even though this service issued no such token.
5. Expected per `list_routing_controls.rs:27-30` and `services/common/src/page_tokens.rs:3-17`: a token this service did not issue is refused with `ValidationException` (400), not served as a page.
