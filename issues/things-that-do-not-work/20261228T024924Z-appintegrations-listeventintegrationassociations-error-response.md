Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: 642d45b1d38838df3710e1056299c5f34ae222ca

# An association listing whose parent resource does not exist answers an empty 200 here and a 404 in the sibling listing of the same crate

_Filed: 2026-12-28T02:49:24Z_
_Operation: ListEventIntegrationAssociations | Class: error-response_

> _Note: this issue was identified against the code base at commit `642d45b1d38838df3710e1056299c5f34ae222ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate holds two OPPOSITE rules for the same question — what a paginated association listing answers when the PARENT resource the path names is not stored — and each is written down as if it were the rule.

`ListApplicationAssociations` resolves the parent and refuses an unknown one with the modelled `ResourceNotFoundException` (HTTP 404), stating the rule as "there is no resource to report them for".

`ListEventIntegrationAssociations` never resolves the parent at all: it filters the association store by the raw `EventIntegrationName` the request sent, so a name this account holds no event integration under answers HTTP 200 with an empty `EventIntegrationAssociations` page. Its module doc states the opposite rule: "a name this account holds no event integration for has no associations, which is an empty page rather than a refusal". The third sibling, `ListDataIntegrationAssociations`, states the same "resolved, not verified" rule as this one, so the crate is split 1-to-2 on one invariant.

Both operations declare the same `ResourceNotFoundException (HTTP 404)` in the model, and the crate already owns every piece this handler would need: `state.event_integrations` is keyed by exactly the name this request carries (`GetEventIntegration` and `DeleteEventIntegration` both refuse an unknown one through `crate::state::event_integration_not_found`), so the skipped check is a check the crate applies elsewhere, not a new feature. The consequence a client sees is that "this parent does not exist" and "this parent exists and has no associations" are indistinguishable on two of the three association listings while they are distinguishable on the third.

## Evidence

Sibling that DOES check (services/service-com-amazonaws-appintegrations-amazonappintegrationservice/src/ops/list_application_associations.rs:160-171):
```
        // The associations of an Application this account does not hold are not an empty
        // page: there is no resource to report them for. Both identifier forms the
        // `ArnOrUUID` label accepts resolve, exactly as every other application
        // operation resolves them.
        let application_id = state
            .application_id(&input.application_id)
            .ok_or_else(|| {
                ListApplicationAssociationsErrorModeled::ResourceNotFoundException(
```

This handler, which skips it (src/ops/list_event_integration_associations.rs:188-190) — the raw request value goes straight into the filter, with no existence check anywhere in `handle`:
```
        let mut remaining = state
            .event_integration_associations_of(&input.event_integration_name)
            .filter(|(id, _)| start_at.as_ref().is_none_or(|from| *id >= from));
```

Its module doc asserting the opposite rule (src/ops/list_event_integration_associations.rs:5-8):
```
//! Reports one page of the associations the event integration the request names holds,
//! in the deterministic order of the ids this service minted for them. The integration
//! is named rather than verified: a name this account holds no event integration for has
//! no associations, which is an empty page rather than a refusal.
```

The third sibling repeating that same rule (src/ops/list_data_integration_associations.rs:165-168):
```
        // The identifier is resolved, not verified: this operation reports the
        // associations the identifier names, and an identifier this account holds no
        // DataIntegration for simply has none of them — an empty page, not a refusal.
```

The check this handler skips exists in the crate for the very same key (src/ops/get_event_integration.rs:161-165):
```
        let record = state.event_integrations.get(&input.name).ok_or_else(|| {
            GetEventIntegrationErrorModeled::ResourceNotFoundException(ResourceNotFoundException {
                message: Some(crate::state::event_integration_not_found(&input.name)),
            })
```

Model: `smithy_query(query="digest")` declares `ResourceNotFoundException` on BOTH `ListApplicationAssociations` and `ListEventIntegrationAssociations` (OPERATIONS.md:102 and OPERATIONS.md:134: "`ResourceNotFoundException (HTTP 404)`").

Test coverage: no suite pins the unknown-parent answer of either listing — `tests/all/list_page_size.rs:226-231` and `tests/all/list_page_cursors.rs` only drive these listings under parents the harness seeded, so nothing in the crate exercises the divergence.

## Steps to Reproduce

1. Start the emulator with no event integrations and no applications stored.
2. GET /eventIntegrations/does-not-exist/associations — observe HTTP 200 with an empty `EventIntegrationAssociations` page (src/ops/list_event_integration_associations.rs:188-190 never consults `state.event_integrations`).
3. GET /applications/00000000-0000-0000-0000-000000000000/associations — observe HTTP 404 `ResourceNotFoundException` "Could not find Application with identifier: …" (src/ops/list_application_associations.rs:164-171).
4. Compare: two listings of the same crate, both declaring `ResourceNotFoundException`, answer the same condition (parent not stored) with 200 and with 404 respectively, each citing its own comment as the rule.
