Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: 5bdf4970c4243ef1f703f42a68be5e7d0acd8b38

# gateway_lifecycle.rs states that EVERY operation taking an ARN answers a record-less ARN with ResourceNotFoundException and "not a 200 with an empty body", while three handlers of this crate deliberately do otherwise — ListVirtualMachines answers exactly that empty 200

_Filed: 2026-12-20T00:59:56Z_
_Operation: ListVirtualMachines | Class: error-response_

> _Note: this issue was identified against the code base at commit `5bdf4970c4243ef1f703f42a68be5e7d0acd8b38`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/gateway_lifecycle.rs` opens its record-less-ARN suite with a rule stated over the WHOLE class of operations that take one of this service's ARNs: every such operation "resolves it in the store", so an ARN with no record behind it is `ResourceNotFoundException` at HTTP 400 — explicitly "not a 200 with an empty body, and not a 501". The table under that sentence drives 5 of the 13 operations whose request can carry one of this service's ARNs, and for three of the operations the sentence spans but the table omits, this crate deliberately answers something else:

* `ListVirtualMachines` answers a 200 whose `VirtualMachines` list is EMPTY for a well-formed, in-region `HypervisorArn` the store holds no record under — precisely the "200 with an empty body" the sentence rules out. Its own handler comment states that choice, and `src/state.rs`'s `MissingResource::Hypervisor` doc states it as a carve-out of the missing-resource answer.
* `StartVirtualMachinesMetadataSync` answers `AccessDeniedException` / `MappingsNotConfigured` for an ARN naming no record, because its precondition gate is asked before any existence lookup.
* `TestHypervisorConfiguration` answers `ValidationException` / `InvalidParameter` for a `GatewayArn` — a gateway ARN, the very member the suite's rule is about — that the store holds no gateway under.

So the crate carries two contradicting statements of one rule: `state.rs` enumerates the carve-outs and the handlers implement them, while this suite's rule sentence asserts there are none. A reader of `gateway_lifecycle.rs` is told the service answers `ResourceNotFoundException` wherever an ARN resolves to nothing, and three handlers under that claim answer a different shape, a different `ErrorCode`, or no refusal at all. The crate has already hardened the sibling censuses of this same rule against exactly this drift (`a_resolved_hypervisor_is_not_always_the_subject.rs` derives and asserts the two hypervisor carve-outs; `missing_resource_refusal_has_one_constructor.rs` was corrected for the same over-claim), which is why this remaining unqualified sentence is the outlier rather than the rule.

The fix is a statement, not a behaviour change: narrow the suite's rule to the class its table really drives (the operations the record is the SUBJECT of) and name the three carve-outs the way `state.rs` already does. No response and no existing assertion changes.

## Evidence

The universal claim — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/tests/all/gateway_lifecycle.rs:814-816`:
```
/// Every operation that takes an ARN resolves it in the store, so a well-formed ARN with
/// no record behind it is `ResourceNotFoundException` (HTTP 400, the status this service
/// answers its client refusals with) — not a 200 with an empty body, and not a 501.
#[tokio::test]
async fn an_arn_with_no_record_is_resource_not_found() {
```
and the table under it, `tests/all/gateway_lifecycle.rs:827-845`, which holds exactly five rows: `GetGateway`, `UpdateGatewayInformation`, `DeleteGateway`, `TagResource`, `ListTagsForResource`.

The handler that answers the excluded outcome — `src/ops/list_virtual_machines.rs:229-236`:
```
        // `HypervisorArn` is an optional FILTER on the listing, not a resource this
        // operation resolves: the model declares no `ResourceNotFoundException` for it
        // … so an
        // ARN this endpoint CAN identify a hypervisor by and holds no record for selects no
        // machine and the listing is empty rather than refused — a fact of the STORE, unlike
        // the region and kind of the ARN itself, which the gate above answered.
```

The store's own statement of the carve-outs the suite's sentence denies — `src/state.rs:3848-3858` (`MissingResource::Hypervisor`):
```
    /// Nor is an operation that resolves a `hypervisor/<id>` ARN for something OTHER than
    /// the record it names: that something else is settled first, so the store is never
    /// asked whether it holds a record and this arm is not reached whether it does or not.
    /// Two operations of this service resolve one that way. `StartVirtualMachinesMetadataSync`
    /// resolves it only to ask the sync's own PRECONDITION … so an
    /// ARN naming no record takes the permission refusal [`MAPPINGS_NOT_CONFIGURED`] states …
    /// `ListVirtualMachines`'s `HypervisorArn` only NARROWS the page …
    /// so an in-scope ARN naming no record selects no machine and the listing is empty.
```
and `src/state.rs:3877-3880` (`MissingResource::Gateway`):
```
    /// … An operation whose `GatewayArn` is one parameter of
    /// something it was asked to judge instead refuses the whole request
    /// ([`invalid_request_parameters`]), so it never reaches this arm — the reason is
    /// written out at [`INVALID_PARAMETER`].
```

The two handlers that implement those carve-outs — `src/ops/start_virtual_machines_metadata_sync.rs:244-246`:
```
        if !store.property_mappings_configured(&input.hypervisor_arn) {
            return Err(mappings_not_configured());
        }
```
and `src/ops/test_hypervisor_configuration.rs:263-267`:
```
        if store.gateway(&input.gateway_arn).is_none() {
            return Err(crate::state::invalid_request_parameters(
                TestHypervisorConfigurationErrorModeled::ValidationException,
            ));
        }
```

Test coverage that pins the contradicting behaviour (so the behaviour is settled and only the sentence is wrong) — `tests/all/a_resolved_hypervisor_is_not_always_the_subject.rs:303-308`:
```
    assert_eq!(
        carve_outs,
        BTreeSet::from(["ListVirtualMachines", "StartVirtualMachinesMetadataSync"]),
        "every operation that resolves a hypervisor ARN for something else must be driven, \
         got {carve_outs:?}"
    );
```
and `tests/all/configuration_under_test_is_judged_whole.rs:11-24`, which pins `TestHypervisorConfiguration`'s `GatewayArn` answer as `ValidationException` / `InvalidParameter` and asserts "No parameter of the configuration is ever answered with the missing-GATEWAY refusal".

## Steps to Reproduce

1. Read `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/tests/all/gateway_lifecycle.rs:814-816`: the rule is stated over "Every operation that takes an ARN", and excludes both "a 200 with an empty body" and a 501.
2. Read the table under it, `tests/all/gateway_lifecycle.rs:827-845`: it drives 5 operations (GetGateway, UpdateGatewayInformation, DeleteGateway, TagResource, ListTagsForResource).
3. Enumerate the operations whose request can carry one of this service's ARNs — GetGateway, DeleteGateway, UpdateGatewayInformation, UpdateGatewaySoftwareNow, PutMaintenanceStartTime, PutBandwidthRateLimitSchedule, GetBandwidthRateLimitSchedule, AssociateGatewayToServer, DisassociateGatewayFromServer, TestHypervisorConfiguration, StartVirtualMachinesMetadataSync, ListVirtualMachines, plus the three tagging operations.
4. Read `src/ops/list_virtual_machines.rs:229-236` and `:241-258`: an in-region `HypervisorArn` the store holds no record under selects no machine, and the handler answers 200 with an empty `VirtualMachines` list — the outcome step 1's sentence says it must not be.
5. Read `src/ops/start_virtual_machines_metadata_sync.rs:244-246`: an ARN naming no record is answered `AccessDeniedException` / `MappingsNotConfigured`, not `ResourceNotFoundException`.
6. Read `src/ops/test_hypervisor_configuration.rs:263-267`: a `GatewayArn` the store holds no gateway under is answered `ValidationException` / `InvalidParameter`, not `ResourceNotFoundException`.
7. Read `src/state.rs:3848-3858` and `src/state.rs:3877-3880`: the store documents all three as deliberate carve-outs of the missing-resource answer, contradicting the unqualified sentence in step 1.
