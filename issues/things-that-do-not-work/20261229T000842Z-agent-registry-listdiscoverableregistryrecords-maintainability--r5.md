Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.agentregistry#AgentRegistry
Issue-Commit: 2dc233c6ac01a3d57e32c63c02f8ad40808f405d

# The "judge a discovery read against the registry's resolved ARN" composition is spelled three times, two of them outside the module that owns the rule

_Filed: 2026-12-29T00:08:42Z_
_Operation: ListDiscoverableRegistryRecords | Class: maintainability_

> _Note: this issue was identified against the code base at commit `2dc233c6ac01a3d57e32c63c02f8ad40808f405d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::authorization` declares, in prose, the single rule every discovery read of this crate authorizes by: the resource a read is judged against is the registry's own published ARN, resolved from the `RegistryIdentifier` the request carried. The module then implements that composition (`resolved_registry_resource(..)` feeding `authorize(..)`) once for the batch read, inside `authorize_batch_entry`. But the two registry-scoped reads each spell the same two-step composition inline in their own handler file, so the rule exists three times in code and the two handler copies live outside the module that states it.

Nothing about the two inline copies is operation-specific except the error variant the refusal is lifted into: both pass `&*self.engine`, `ctx`, `Self::NAME` and the request's registry identifier in exactly the same order, and both differ from the module's own copy only in the sentence the refusal carries. A change to how a registry-scoped read resolves its judged resource (which is precisely what a previously fixed issue in this crate already moved once — "Registry-scoped discovery reads authorize against a Region-substituted ARN while resolving the registry Region-blind") has to be made in two handler files plus the module, and a copy left behind would silently judge one read against a different resource than its sibling.

The fix is a single `authorize_registry(engine, ctx, operation, identifier)` in `state/authorization.rs` — beside `authorize_batch_entry`, which would call it too — that each handler invokes and only lifts the refusal into its own error channel. No response body, status, message or ordering changes, and no existing test changes: the composition that runs is identical.

## Evidence

The rule, stated once in the module that owns it — `services/service-com-amazonaws-agentregistry-agentregistry/src/state/authorization.rs:42-45`:
```
//! identity-based one alone. Every discovery read addresses one registry, and the resource
//! it is judged against is that registry's OWN ARN, the one the owning plane published for
//! it and every response of either plane reports it under
//! ([`resolved_registry_resource`]): a registry is a regional resource held in the Region
```

Copy 1 — inside the module, for the batch read (`src/state/authorization.rs:178-181`):
```
    let resource = resolved_registry_resource(engine, ctx, identifier);
    authorize(engine, ctx, operation, &resource).map_err(|_| AccessDeniedException {
        message: Some(BATCH_READ_NOT_AUTHORIZED.to_string()),
    })
```

Copy 2 — `src/ops/list_discoverable_registry_records.rs:273-283`:
```
        crate::state::authorization::authorize(
            &*self.engine,
            ctx,
            Self::NAME,
            &crate::state::authorization::resolved_registry_resource(
                &*self.engine,
                ctx,
                &input.registry_id,
            ),
        )
        .map_err(ListDiscoverableRegistryRecordsErrorModeled::AccessDeniedException)?;
```

Copy 3 — `src/ops/search_discoverable_registry_records.rs:262-272`, character-for-character the same composition with the other read's error variant:
```
            crate::state::authorization::authorize(
                &*self.engine,
                ctx,
                Self::NAME,
                &crate::state::authorization::resolved_registry_resource(
                    &*self.engine,
                    ctx,
                    registry_id,
                ),
            )
            .map_err(SearchDiscoverableRegistryRecordsErrorModeled::AccessDeniedException)?;
```

That the module — not the handlers — is where this crate intends the rule to live is also stated at `src/state/authorization.rs:196-204`, whose doc for `authorize` tells a caller which helper supplies the resource: "`resource` the resource it addresses ([`resolved_registry_resource`] / [`carried_registry_resource`])".

Existing test coverage that the fix must leave untouched (all in `tests/all/discovery_read_authorization.rs`): `every_discovery_read_is_authorized_against_its_own_action` (line 564), `authorization_is_decided_before_the_registry_is_resolved` (line 621), `the_resource_judged_is_the_one_each_read_names` (line 680), `the_resource_judged_carries_the_registrys_own_region_not_the_readers` (line 819), and `the_batch_read_decides_only_for_an_entry_naming_its_registry_by_arn` (line 941).

## Steps to Reproduce

1. Open services/service-com-amazonaws-agentregistry-agentregistry/src/state/authorization.rs and read the module doc at lines 42-45: the resource every discovery read is judged against is the registry's own published ARN, resolved through resolved_registry_resource.
2. Read authorization.rs:178-181 — authorize_batch_entry composes resolved_registry_resource + authorize inside the module.
3. Read src/ops/list_discoverable_registry_records.rs:273-283 — the same composition spelled inline in the handler.
4. Read src/ops/search_discoverable_registry_records.rs:262-272 — the same composition spelled inline a second time, differing only in the AccessDeniedException variant it is lifted into.
5. Observe that changing how a registry-scoped read resolves its judged resource requires editing three places, and that a copy left behind would judge one read against a different resource than its sibling with no test or type error.
6. Confirm the fix is behaviour-preserving: a shared authorize_registry(engine, ctx, operation, identifier) in state/authorization.rs runs exactly the same two calls in the same order, so every response and every test named above is unchanged.
