Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.evs#AmazonElasticVMwareService
Issue-Commit: 56c0c42763b55af264342ba121378f9e4cab0e2a

# AssociateEipToVlan re-resolves the environment it WRITES to through the non-live lookup the state module reserves for the two readers outside the addressing rule

_Filed: 2026-12-27T13:22:21Z_
_Operation: AssociateEipToVlan | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `56c0c42763b55af264342ba121378f9e4cab0e2a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every handler of this crate that acts on an environment resolves it through `live_environment_in_region(_mut)` — the state module single-homes the "a record that has reached DELETED is gone for addressing purposes" rule there, and its doc names the only two operations deliberately outside it (GetEnvironment and ListEnvironments).

`AssociateEipToVlan` resolves the environment that way for its pre-checks (associate_eip_to_vlan.rs:241-242), but the lookup that actually APPLIES the change — pushing the new `EipAssociation` onto the HCX VLAN and re-stamping the environment — uses `state.environment_in_region_mut(..)`, the NON-live form (associate_eip_to_vlan.rs:398). It is the only write path in the crate whose environment lookup bypasses the single-homed rule: the sibling that performs the identical two-step (resolve as a read for the pre-checks, then re-resolve for writing) — `CreateEnvironmentConnector` — re-resolves through `live_environment_in_region_mut` and says so in the comment above it.

No response differs today, because the store guard is held without interruption between the two lookups, so the record cannot have moved to DELETED in between; that is also why the crate's own addressing-rule test cannot catch it. The defect is that the one write in this handler does not go through the rule the crate states every operation acting on an environment goes through, so a future path that drops or re-takes the guard (or a second caller of this block) writes into a record no request is supposed to address, and the comment above the lookup asserts the opposite of what the code asks for.

## Evidence

The census of which operations are OUTSIDE the rule — services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/state.rs:3696-3701, in the doc of `live_environment_in_region`:

```
    /// The two readers that deliberately report a finished environment —
    /// `GetEnvironment`, which describes the record whatever state it has reached, and
    /// `ListEnvironments`, which filters by `EnvironmentState` on request — resolve
    /// through [`Self::environment_in_region`] instead. Every other operation reaches
    /// this rule, the four lists addressed to one environment through
    /// [`Self::listed_environment`], which adds the initializing refusal on top of it.
```

The handler's own first lookup, which DOES reach the rule — src/ops/associate_eip_to_vlan.rs:237-247:

```
        // The environment this request addresses, resolved through the rule every handler
        // that acts on an environment shares (`live_environment_in_region`): an
        // environment exists at the endpoint of the Region it was created in, and one
        // that has reached DELETED is gone.
        let environment = state
            .live_environment_in_region(&region, &input.environment_id)
```

The lookup the association is actually WRITTEN through — src/ops/associate_eip_to_vlan.rs:392-408:

```
        // The environment and its HCX VLAN were both found above, so these lookups
        // resolve — the VLAN through the same shared gate, so the record written to is
        // the one that gate resolved. ...
        let recorded = match state.environment_in_region_mut(&region, &input.environment_id) {
            Some(environment) => {
                let wire = environment
                    .addressed_public_hcx_vlan_mut(
```

The sibling doing the identical read-then-re-resolve-for-writing step through the live form — src/ops/create_environment_connector.rs:418-428:

```
        // The environment resolved above, now for writing: the store's guard has been held
        // without interruption since that read, so this is the same record and it resolves.
        // Answering the modelled refusal rather than panicking if it somehow does not is
        // the honest answer, and nothing has been stored for it.
        let environment = state
            .live_environment_in_region_mut(&region, &input.environment_id)
```

Every other mutating handler resolves its write target the same way (`grep -n 'live_environment_in_region_mut' src/ops/*.rs`): create_entitlement.rs:235, create_environment_host.rs:290, delete_entitlement.rs:237, delete_environment.rs:204, delete_environment_connector.rs:240, delete_environment_host.rs:236, disassociate_eip_from_vlan.rs:220, get_depot_url.rs:210, update_environment_connector.rs:265. `associate_eip_to_vlan.rs:398` is the single exception.

Test coverage: tests/all/environment_addressing_rule.rs:17-22 states "Every operation of this service that acts on an environment applies that one rule through the state module's `live_environment_in_region(_mut)` / `live_environment_by_arn(_mut)`, so the table below spans ALL of them", and AssociateEipToVlan is one of its rows (tests/all/environment_addressing_rule.rs:203, 370) — but the row only exercises the FIRST lookup, which is why the second one's divergence is invisible to it. The association behaviour itself is pinned by tests/all/eip_association_existence.rs, tests/all/hcx_eip_associations.rs and tests/all/eip_vlan_gate.rs; switching the second lookup to `live_environment_in_region_mut` leaves every one of them, and every response, unchanged.

## Steps to Reproduce

1. Read services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/state.rs:3696-3701 and note the claim that only GetEnvironment and ListEnvironments resolve through the non-live `environment_in_region`, and that "Every other operation reaches this rule".
2. Open src/ops/associate_eip_to_vlan.rs and note the first lookup at line 242 uses `live_environment_in_region`, matching that claim.
3. Note that the lookup the association is written through — line 398 — uses `state.environment_in_region_mut(..)`, the non-live form, and that the comment above it nonetheless asserts "the record written to is the one that gate resolved".
4. Compare src/ops/create_environment_connector.rs:422-428, which performs the same read-then-re-resolve-for-writing step and uses `live_environment_in_region_mut`.
5. Run `grep -n 'environment_in_region_mut' services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/ops/*.rs`: associate_eip_to_vlan.rs:398 is the only handler call site that is not the `live_` form.
