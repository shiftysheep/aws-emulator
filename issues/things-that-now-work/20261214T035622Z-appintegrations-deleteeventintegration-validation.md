Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: af2eab6926c17f1ba3068dd92fe20a13336bcd69

# DeleteEventIntegration deletes an associated event integration and orphans its association records

_Filed: 2026-12-14T03:56:22Z_
_Operation: DeleteEventIntegration | Class: validation_

> _Note: this issue was identified against the code base at commit `af2eab6926c17f1ba3068dd92fe20a13336bcd69`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The model documents that a `DeleteEventIntegration` for an integration that still has client associations must be REJECTED. The handler never looks at the association store: it removes the record unconditionally and answers 200.

Two consequences:

1. The spec-required refusal never happens — a delete of an associated integration succeeds.
2. The association records are left behind. `ListEventIntegrationAssociations` keys associations by `event_integration_name` (`crate::state::event_integration_associations_of`), so after the delete those records still resolve and are reported for an integration that `GetEventIntegration` now answers 404 for — stored state pointing at a resource no read resolves.

Both sibling deletes in THIS crate implement exactly this rule from their own doc sentence, and both use a state helper the crate already has (`has_application_associations`, `has_data_integration_associations`). The event-integration equivalent, `event_integration_associations_of`, already exists in `state.rs` and is already called by `ListEventIntegrationAssociations` — so this is a skipped check, not a new feature. `DeleteApplication` additionally cleans up the dependent records so none are orphaned; `DeleteEventIntegration` does neither.

## Evidence

Smithy (`smithy_query(query="doc", shape="DeleteEventIntegration")`), reproduced verbatim in the handler's own header at `src/ops/delete_event_integration.rs:47-48`:

    //! Deletes the specified existing event integration. If the event integration is associated
    //! with clients, the request is rejected.

The handler, `src/ops/delete_event_integration.rs:148-154` — the FIRST and ONLY thing it does with the store is remove:

    let removed = state.event_integrations.remove(&input.name).ok_or_else(|| {
        DeleteEventIntegrationErrorModeled::ResourceNotFoundException(
            ResourceNotFoundException {
                message: Some(crate::state::event_integration_not_found(&input.name)),
            },
        )
    })?;

Sibling that DOES apply the rule — `src/ops/delete_data_integration.rs:164-177`:

    // "Only DataIntegrations that don't have any DataIntegrationAssociations can be
    // deleted" (this operation's own documentation). ...
    if state.has_data_integration_associations(&id) {
        return Err(DeleteDataIntegrationErrorModeled::InvalidRequestException(

Sibling that DOES apply the rule AND cleans up — `src/ops/delete_application.rs:178-205`:

    // "If the application has associations, you must delete them first. ..."
    if !input.force && state.has_application_associations(&id) {
    ...
    // An association exists only as part of the application it belongs to, so a
    // forced delete takes its associations with it rather than leaving records
    // pointing at an application no read resolves.
    let dropped_associations = state.remove_application_associations_of(&id);

The helper this handler skips already exists and is already used elsewhere in the crate — `src/state.rs:1070-1074`:

    pub fn event_integration_associations_of<'a>(

and `src/ops/list_event_integration_associations.rs:185`:

    .event_integration_associations_of(&input.event_integration_name)

Test coverage: `tests/all/event_integrations.rs:737 delete_removes_the_resource_and_only_that_resource` and `:979 an_integration_with_no_associations_and_an_unknown_name_report_the_same_empty_page` both delete integrations that have NO seeded associations, so no existing test pins the permissive behaviour for an associated integration. Associations are seedable via `Emulator::seed_event_integration_associations` (`tests/all/harness.rs:169`).

## Steps to Reproduce

1. CreateEventIntegration with Name="assoc-target".
2. Place an EventIntegrationAssociation for "assoc-target" in the store (the crate's own test seam `Emulator::seed_event_integration_associations("assoc-target", ...)`, tests/all/harness.rs:169).
3. GET /eventIntegrations/assoc-target/associations — the association is reported.
4. DELETE /eventIntegrations/assoc-target — observe HTTP 200. Expected per the operation's documentation: the request is rejected (the modelled InvalidRequestException, as DeleteDataIntegration answers for the same class of refusal).
5. GET /eventIntegrations/assoc-target — 404 ResourceNotFoundException (the integration is gone).
6. GET /eventIntegrations/assoc-target/associations — the association is STILL reported, now pointing at an integration no read resolves.
