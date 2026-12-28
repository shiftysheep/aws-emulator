Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: a172f4a37eda13dfe11ffa6c3ae5e0eb86fef35e

# Two handler censuses still say HypervisorNotFound is the answer "on every operation that resolves" a hypervisor, the scope state.rs explicitly disclaims and StartVirtualMachinesMetadataSync contradicts

_Filed: 2026-12-23T14:29:55Z_
_Operation: PutHypervisorPropertyMappings | Class: error-response_

> _Note: this issue was identified against the code base at commit `a172f4a37eda13dfe11ffa6c3ae5e0eb86fef35e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate keeps the missing-hypervisor refusal in ONE place (`crate::state::HYPERVISOR_NOT_FOUND` / `crate::state::MissingResource::Hypervisor`), and that one place carries an explicit CARVE-OUT: the code is the answer only of the operations the hypervisor record is the SUBJECT of, and there are two operations that resolve a `HypervisorArn` for something else and answer it nowhere — `StartVirtualMachinesMetadataSync` (whose mappings precondition is decided before any existence lookup) and `ListVirtualMachines` (whose `HypervisorArn` only narrows the page).

Two handler `## Errors` censuses still restate the UNQUALIFIED total claim the store disclaims. `PutHypervisorPropertyMappings` says its refusal is "the status and code this service answers a missing hypervisor with on every operation that resolves one", and `TestHypervisorConfiguration` says it is "the same answer … every other operation of this service that resolves a hypervisor gives". `StartVirtualMachinesMetadataSync` resolves a hypervisor ARN through the very same shared gate (`resolve_resource_arn` with `&[MintedResource::Hypervisor]`) and then reads the `hypervisors` map (`property_mappings_configured`), yet its own census states outright that `ResourceNotFoundException` "is not answered here" — so the two sentences above are false of this crate as it stands.

Nothing about the wire behaviour is wrong: the put and the test both answer HypervisorNotFound correctly, and the sync correctly answers MappingsNotConfigured. What is wrong is that the per-operation censuses are the contract a maintainer reads for "which refusal must an operation that resolves a hypervisor answer?", and these two copies survived the correction that was applied to the single source they point at — so the crate now states one refusal's scope two incompatible ways. The fix is to qualify both sentences the way `HYPERVISOR_NOT_FOUND`'s own doc now does (the record is the SUBJECT of the call), leaving every response and every existing test unchanged.

## Evidence

The single source, already carrying the carve-out — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/state.rs:338-349`:
```
/// Read that scope like [`GATEWAY_NOT_FOUND`]'s own: this is the answer of the operations
/// the record is the SUBJECT of, not of every member that carries a hypervisor ARN. An
/// operation that resolves such an ARN for something else settles that something else
/// first and never reaches the lookup, so it answers this nowhere. There are two:
/// `StartVirtualMachinesMetadataSync` resolves its `HypervisorArn` only to ask the sync's
/// own precondition, which is decided before any existence lookup, so an ARN this service
/// holds no property mappings under takes the permission refusal
/// [`MAPPINGS_NOT_CONFIGURED`] states whether or not it names a record; and
/// `ListVirtualMachines`'s `HypervisorArn` only NARROWS the page, …
```
and the same carve-out on the enum arm — `src/state.rs:3875-3882`:
```
    /// Nor is an operation that resolves a `hypervisor/<id>` ARN for something OTHER than
    /// the record it names: that something else is settled first, so the store is never
    /// asked whether it holds a record and this arm is not reached whether it does or not.
    /// Two operations of this service resolve one that way. `StartVirtualMachinesMetadataSync`
```

The surviving total claim — `src/ops/put_hypervisor_property_mappings.rs:107-112`:
```
//! * `ResourceNotFoundException` (HTTP 404) — A resource that is required for the action
//!   wasn't found. The hypervisor the `HypervisorArn` names IS that resource, so EVERY ARN
//!   this store holds no hypervisor under takes this refusal — never imported, imported and
//!   deleted, or deleted while a gateway was associated with it. Answered at HTTP 400 with
//!   `ErrorCode` `HypervisorNotFound` (`crate::state::MissingResource`), the status and code
//!   this service answers a missing hypervisor with on every operation that resolves one.
```

The second copy — `src/ops/test_hypervisor_configuration.rs:115-119`:
```
//!   all three parts of it are read off [`crate::state::MissingResource::Hypervisor`], the
//!   one place this service chooses how it refuses a hypervisor it holds no record of, so
//!   this is the same answer — status, `ErrorCode` and sentence alike — every other
//!   operation of this service that resolves a hypervisor gives (`get_hypervisor`,
//!   `delete_hypervisor`, `update_hypervisor`).
```

The operation that falsifies both — `src/ops/start_virtual_machines_metadata_sync.rs:101-104`:
```
//! * `ResourceNotFoundException` (HTTP 404) — A resource that is required for the action
//!   wasn't found. The only resource this operation resolves is the hypervisor, and an ARN
//!   of this region naming none takes the recorded permissions refusal above instead, so
//!   this shape is not answered here.
```
and that it really does resolve a hypervisor ARN and read the record map — `src/ops/start_virtual_machines_metadata_sync.rs:214-219`:
```
        crate::state::resolve_resource_arn(
            &input.hypervisor_arn,
            &[crate::state::MintedResource::Hypervisor],
            ctx.parts(),
            StartVirtualMachinesMetadataSyncErrorModeled::ValidationException,
        )?;
```
`src/ops/start_virtual_machines_metadata_sync.rs:244-246`:
```
        if !store.property_mappings_configured(&input.hypervisor_arn) {
            return Err(mappings_not_configured());
        }
```
`src/state.rs:2797-2801`:
```
    pub fn property_mappings_configured(&self, arn: &str) -> bool {
        self.hypervisors
            .get(arn)
            .is_some_and(|record| record.property_mappings.is_some())
    }
```

Test coverage: `tests/all/a_resolved_hypervisor_is_not_always_the_subject.rs:284-306` pins the carve-out census ("every operation of this service that resolves a hypervisor ARN … for something else must be driven"); `tests/all/metadata_sync_requires_property_mappings.rs` pins that the sync answers AccessDeniedException/MappingsNotConfigured for an ARN naming no record; `tests/all/error_census_states_what_the_handler_answers.rs:110-148` only checks that each census ENTRY says whether its own handler constructs the shape, so a cross-operation scope claim inside an entry is unchecked.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/state.rs:338-349` and read the carve-out on `HYPERVISOR_NOT_FOUND`: the code is the answer of "the operations the record is the SUBJECT of, not of every member that carries a hypervisor ARN", and it names `StartVirtualMachinesMetadataSync` and `ListVirtualMachines` as the two that answer it nowhere.
2. Open `src/ops/put_hypervisor_property_mappings.rs:107-112` and read its `ResourceNotFoundException` entry: "the status and code this service answers a missing hypervisor with on every operation that resolves one" — the unqualified claim the store disclaims.
3. Open `src/ops/test_hypervisor_configuration.rs:115-119` and read the same unqualified claim: "the same answer … every other operation of this service that resolves a hypervisor gives".
4. Open `src/ops/start_virtual_machines_metadata_sync.rs:101-104` and read its own census: `ResourceNotFoundException` "is not answered here".
5. Confirm that handler does resolve a hypervisor ARN and does read the record map: `src/ops/start_virtual_machines_metadata_sync.rs:214-219` (`resolve_resource_arn(.., &[MintedResource::Hypervisor], ..)`) and `:244-246` (`property_mappings_configured`, which reads `self.hypervisors` at `src/state.rs:2797-2801`).
6. Run `grep -n 'MissingResource' src/ops/start_virtual_machines_metadata_sync.rs` — no match, so the arm the two sentences claim is universal is never constructed there.
