Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.evs#AmazonElasticVMwareService
Issue-Commit: e8d8a1324c7f6b7626b1fc935b912fa7f0b64e84

# The listed_environment census says an environment-scoped list shares the addressing rule with "thirteen siblings", while the crate's own test table enumerates fourteen

_Filed: 2026-12-26T01:51:07Z_
_Operation: ListEnvironmentConnectors | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `e8d8a1324c7f6b7626b1fc935b912fa7f0b64e84`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ComAmazonawsEvsAmazonelasticvmwareserviceState::listed_environment` is the single-homed two-step every environment-scoped list applies (ListEnvironmentConnectors, ListEnvironmentHosts, ListEnvironmentVlans, ListVmEntitlements), and its doc states, as part of justifying that single-homing, how many OTHER operations of this crate resolve an environment through the same "a DELETED environment is gone for addressing purposes" rule: "thirteen siblings".

Fourteen handlers of this crate apply that rule. The crate's own integration test for the rule enumerates them: `tests/all/environment_addressing_rule.rs::rows()` holds seventeen operations and `delete_row()` adds `DeleteEnvironment` as an eighteenth ("DeleteEnvironment acts on an environment and applies the one rule above, but it cannot be a row of [`rows`]"). Of those eighteen, four are the environment-scoped lists the doc is written on, leaving FOURTEEN siblings — not thirteen.

The count was correct when it was written: a now-fixed issue single-homed the rule out of "thirteen handlers" (20261029T162730Z-evs-createenvironmentconnector-maintainability.md). `GetDepotUrl`'s handler later joined the rule (`get_depot_url.rs:210` resolves through `live_environment_in_region_mut`, and the test table's FIRST row is `GetDepotUrl`), and the census in the state module was not moved with it. So the crate now carries a self-description of its own single-homed rule that its own test contradicts, which is the thing a reader checks the single-homing against.

No response and no stored value changes; the fix is to make the count state what the handlers do.

## Evidence

The census, in the doc of the step the four lists share — services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/state.rs:3549-3555:

```
    /// A list is a request that acts on the environment it names, so it addresses exactly
    /// the records its thirteen siblings do: an environment that has reached `DELETED` is
    /// gone for a reader of its inventory as much as for a writer ("The resource might
    /// not be specified correctly, or it may have a `state` of `DELETED`",
    /// `ResourceNotFoundException` doc). The two readers that deliberately report a
    /// finished environment, `GetEnvironment` and `ListEnvironments`, are the only ones
    /// outside the rule, and neither is addressed to one environment's inventory.
```

The crate's own enumeration of the operations under that rule — tests/all/environment_addressing_rule.rs:255-257 and its rows:

```
/// Every operation of this service that acts on an environment, each asking about
/// `fixture`'s environment.
```

with `operation:` rows at lines 275 (`GetDepotUrl`), 284, 289, 294, 299 (the four lists), 308, 313, 318 (`ListTagsForResource`, `TagResource`, `UntagResource`), 323, 333, 342, 352, 362, 370, 379, 388, 400 (`CreateEnvironmentConnector`, `UpdateEnvironmentConnector`, `CreateEntitlement`, `DeleteEntitlement`, `DeleteEnvironmentConnector`, `AssociateEipToVlan`, `DisassociateEipFromVlan`, `CreateEnvironmentHost`, `DeleteEnvironmentHost`) — seventeen — plus tests/all/environment_addressing_rule.rs:573-581:

```
/// `DeleteEnvironment` acts on an environment and applies the one rule above, but it
/// cannot be a row of [`rows`]: it is the operation that MOVES a record through the
/// states the other rows are judged against...
fn delete_row(fixture: &Fixture) -> Row {
    Row {
        operation: "DeleteEnvironment",
```

Eighteen operations under the rule, four of which are the lists the doc is written on: fourteen siblings.

The fourteen call sites in the handlers, each resolving through the rule the doc counts:
- src/ops/associate_eip_to_vlan.rs:242 `live_environment_in_region`
- src/ops/create_entitlement.rs:235 `live_environment_in_region_mut`
- src/ops/create_environment_connector.rs:301 `live_environment_in_region`
- src/ops/create_environment_host.rs:290 `live_environment_in_region_mut`
- src/ops/delete_entitlement.rs:237 `live_environment_in_region_mut`
- src/ops/delete_environment.rs:204 `live_environment_in_region_mut`
- src/ops/delete_environment_connector.rs:240 `live_environment_in_region_mut`
- src/ops/delete_environment_host.rs:236 `live_environment_in_region_mut`
- src/ops/disassociate_eip_from_vlan.rs:220 `live_environment_in_region_mut`
- src/ops/get_depot_url.rs:210 `live_environment_in_region_mut`
- src/ops/list_tags_for_resource.rs:174 `tagged_environment`
- src/ops/tag_resource.rs:224 `tagged_environment_mut`
- src/ops/untag_resource.rs:198 `tagged_environment_mut`
- src/ops/update_environment_connector.rs:265 `live_environment_in_region_mut`

The ARN-addressed three reach the same predicate: state.rs:3685 `tagged_environment` -> `live_environment_by_arn`, and state.rs:3647-3648 filters on `StoredEnvironment::is_live`, the predicate state.rs:1999-2002 calls "The one predicate behind [`live_environment_in_region`] and its three siblings, so every path that resolves the environment a request ACTS ON resolves exactly the same records."

Test coverage: `tests/all/environment_addressing_rule.rs` pins the BEHAVIOUR of all eighteen operations (and `tests/all/deleted_environment_lists.rs` the two readers deliberately outside the rule); nothing pins the number in the doc, so no test states a reason for "thirteen".

## Steps to Reproduce

1. Read services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/state.rs:3549-3555 and note the claim that an environment-scoped list "addresses exactly the records its thirteen siblings do".
2. Open services/service-com-amazonaws-evs-amazonelasticvmwareservice/tests/all/environment_addressing_rule.rs and count the `operation:` rows in `rows()` (lines 275-400): seventeen.
3. Add `DeleteEnvironment`, which tests/all/environment_addressing_rule.rs:573-581 states "acts on an environment and applies the one rule above" but is driven separately: eighteen.
4. Subtract the four environment-scoped lists the doc is written on (ListEnvironmentVlans, ListEnvironmentHosts, ListEnvironmentConnectors, ListVmEntitlements): fourteen siblings, not thirteen.
5. Confirm the fourteen in the handlers: `grep -n 'live_environment_in_region\\|tagged_environment' services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/ops/*.rs` lists fourteen handler files once the four `listed_environment` callers are excluded.
6. Confirm the drift's origin: the fixed issue 20261029T162730Z-evs-createenvironmentconnector-maintainability.md single-homed the rule out of "thirteen handlers", and src/ops/get_depot_url.rs:210 joined it afterwards without the census being moved with it.
