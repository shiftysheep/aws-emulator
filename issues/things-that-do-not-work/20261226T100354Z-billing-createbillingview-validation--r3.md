Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Commit: e9a6c46251608ecb50de8470f56c7f22d214c6f9

# CreateBillingView applies no billing-view health gate, although the model declares BillingViewHealthStatusException for it and the crate states the gate is shared by every writer that declares it

_Filed: 2026-12-26T10:03:54Z_
_Operation: CreateBillingView | Class: validation_

> _Note: this issue was identified against the code base at commit `e9a6c46251608ecb50de8470f56c7f22d214c6f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate centralises the billing-view health gate in `crate::state::billing_view_not_healthy` and states that it is "Shared by every writer the model declares this error for". The model declares `BillingViewHealthStatusException (HTTP 400)` for FOUR writers of a stored billing view — CreateBillingView, UpdateBillingView, AssociateSourceViews and DisassociateSourceViews — and the gate is applied by three of them (plus the read ListBillingViewSegments). CreateBillingView applies it nowhere: the handler never calls `view_health`, `health_of` or `billing_view_not_healthy`, and the only occurrences of "health" in the file are the generated doc header, the generated error-enum variant, and the two `health_status_*` fields it stamps on the record it mints.

Concretely, CreateBillingView mints a view over the `sourceViews` it is given after checking only that each one RESOLVES (`unknown_source_view`), never what state it is in. Because `view_health` propagates a source's `UPDATING`/`UNHEALTHY` down the chain (`own_health`), a create over a source whose definition is still settling, or over an `UNHEALTHY` source, is answered 200 and the view it just minted reads back non-HEALTHY from `GetBillingView` — which is exactly the state the three sibling writers refuse to act in, and which the model declares this very operation's `BillingViewHealthStatusException` for. The crate's own health-gate test file compounds the gap: it says its rows span "every writing operation the model declares the error for" and then names three of the four, omitting CreateBillingView.

## Evidence

The shared gate claims to cover every declaring writer — `services/service-com-amazonaws-billing-awsbilling/src/state.rs:2763-2765`:
```
/// `action` is the infinitive of what the refused request would have done to the
/// view (`"associate source views"`, `"be updated"`), so the sentence names the
/// action the caller asked for. Shared by every writer the model declares this
/// error for, so no two of them can disagree about the same gate or report it in
/// two wordings.
pub fn billing_view_not_healthy(
```

The model declares the error for CreateBillingView — `services/service-com-amazonaws-billing-awsbilling/OPERATIONS.md:53`:
```
- **Errors:** `AccessDeniedException (HTTP 403)`, `BillingViewHealthStatusException (HTTP 400)`, `ConflictException (HTTP 409)`, ... (CreateBillingView)
```
and the handler carries the variant — `src/ops/create_billing_view.rs:145`: `BillingViewHealthStatusException(BillingViewHealthStatusException),` with the doc header at `:112-114`: "Exception thrown when a billing view's health status prevents an operation from being performed. This may occur if the billing view is in a state other than HEALTHY."

The three siblings DO take the gate:
- `src/ops/update_billing_view.rs:263-282`: `let health = state.health_of(...)` … `if !health.is_healthy() { return Err(... billing_view_not_healthy(&input.arn, &health.status_code, "be updated") ...) }`
- `src/ops/associate_source_views.rs:321-330`: `if !target_health.is_healthy() { return Err(AssociateSourceViewsErrorModeled::BillingViewHealthStatusException(crate::state::billing_view_not_healthy(&input.arn, &target_health.status_code, "associate source views")) ...`
- `src/ops/disassociate_source_views.rs:302-321`: same shape, action `"disassociate source views"`.

CreateBillingView takes it nowhere — the complete set of `health` occurrences in `src/ops/create_billing_view.rs` is lines 112-114 (doc header), 145 (error variant), and 436-439:
```
            health_status_code: crate::state::BILLING_VIEW_STATUS_HEALTHY.to_string(),
            // A view that is HEALTHY has nothing to explain, so it carries the
            // empty reason list: see `BillingView::health_status_reasons`.
            health_status_reasons: Vec::new(),
```
Its only check on the sources is existence — `src/ops/create_billing_view.rs:399-401`:
```
        if let Some(missing) = state.unknown_source_view(&source_views, &billing_group_views) {
            return Err(source_view_not_found(missing));
        }
```

Source health does propagate into the new view — `src/state/health.rs:285-297` (`own_health`): `if source.definition_settling(now) { source_updating = true; }` and `Some(BILLING_VIEW_STATUS_UNHEALTHY) => source_unhealthy = true`.

Test coverage, which names three of the four — `tests/all/billing_view_health_gate.rs:12-14`:
```
//! The rows span what the rule generalises over: every writing operation the
//! model declares the error for (`UpdateBillingView`, `AssociateSourceViews`,
//! `DisassociateSourceViews`), each of the non-`HEALTHY` `BillingViewStatus`
```
No row of that file, and no case in `tests/all/billing_view_health_propagation.rs`, exercises CreateBillingView against a non-HEALTHY state.

## Steps to Reproduce

1. CreateBillingView with name `A` and sourceViews = [the account's PRIMARY billing view ARN]; note the returned ARN (call it arnA).
2. UpdateBillingView on arnA with a `dataFilterExpression` that differs from the stored one — this sets `view_definition_last_updated_at` (update_billing_view.rs:324), so arnA's definition is settling for `SOURCE_VIEW_PROPAGATION` (3 s, state/health.rs:86).
3. Immediately (inside that window) call CreateBillingView with name `B` and sourceViews = [arnA]. Observed: HTTP 200 and a new ARN; expected, by the rule state.rs:2763-2765 states for every writer the model declares the error for: HTTP 400 BillingViewHealthStatusException.
4. GetBillingView on the new ARN: `billingView.healthStatus.statusCode` is `UPDATING` with reason `SOURCE_VIEW_UPDATING` — the view the create just minted is in the very state the gate exists for.
5. Still inside the window, call AssociateSourceViews (or UpdateBillingView) against that same new ARN: HTTP 400 BillingViewHealthStatusException — the asymmetry between the four declaring writers.
