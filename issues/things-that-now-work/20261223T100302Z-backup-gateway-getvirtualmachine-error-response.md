Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: f263bc08b0bd5c86c3f28b18135b4ce087d3866b

# GetVirtualMachine's `## Errors` census says the not-found refusal is for an ARN "the store holds no virtual machine under" and enumerates two causes, while the handler and the store lookup it calls refuse a THIRD — a machine the store does hold whose discovering sync has not fallen due

_Filed: 2026-12-23T10:03:02Z_
_Operation: GetVirtualMachine | Class: error-response_

> _Note: this issue was identified against the code base at commit `f263bc08b0bd5c86c3f28b18135b4ce087d3866b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`get_virtual_machine.rs` carries a hand-written `## Errors` census that is the operation's own contract for each shape it names (the rule `tests/all/error_census_states_what_the_handler_answers.rs:6-13` states: "a census entry is the operation's own contract for the shape it names, so it has to state what THAT handler really answers it for — the condition, the status this service answers at and the `ErrorCode` the answer carries").

Its `ResourceNotFoundException` entry states the condition twice over, and both statements are wrong about one of the three ways the refusal is reached:

1. it says the refusal is for an ARN "the store holds no virtual machine under", and
2. it enumerates the ways that happens — "whether no inventory ever reported one under that id or the hypervisor that reported it is gone".

The handler does not resolve the ARN against the map; it resolves it through `crate::state::virtual_machine_as_of`, which is CLOCK-gated. A machine whose discovering metadata sync has not yet fallen due IS stored under its ARN and is still refused with `VIRTUAL_MACHINE_NOT_FOUND`. The handler's own comment twenty lines below the census says so ("a fact of the STORE and the clock"), and `state.rs` names `GetVirtualMachine` explicitly when it documents that third cause. So the file contradicts itself, and a reader holding the census alone concludes that a 200 from `ListVirtualMachines`/a stored record implies a 200 from `GetVirtualMachine`, which is exactly the case the crate deliberately refuses (the inventory and the hypervisor's `SUCCEEDED` become true at one instant — `state.rs:2820-2834`).

Nothing in the crate justifies the omission: the census is not describing a narrower sub-case, it opens by asserting the store holds no record at all.

## Evidence

The census, which states the condition and enumerates its causes — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/get_virtual_machine.rs:64-73`:
```
//! ## Errors
//!
//! * `ResourceNotFoundException` (HTTP 404) — A resource that is required for the action
//!   wasn't found: the refusal for a well-formed `ResourceArn` the store holds no virtual
//!   machine under, whether no inventory ever reported one under that id or the hypervisor
//!   that reported it is gone. Answered at HTTP 400 — not the 404 the shape declares — with
//!   `ErrorCode` [`crate::state::VIRTUAL_MACHINE_NOT_FOUND`] ...
```

The handler under it, naming a cause the census does not — `src/ops/get_virtual_machine.rs:178-197`:
```
        // `ResourceArn`'s length and pattern are refused by the boundary validator before
        // `handle` runs, so reaching here means the ARN is well formed; whether it names a
        // virtual machine this service reports is a fact of the STORE and the clock, which
        // is what this lookup asks: a machine is part of its hypervisor's inventory from
        // the instant the sync that discovered it fell due, the same instant the listing
        // that hands a client its ARN starts reporting it.
        let resolved =
            state.virtual_machine_as_of(&input.resource_arn, ::std::time::SystemTime::now());
        let Some(machine) = resolved else {
            ...
            return Err(crate::state::MissingResource::VirtualMachine.refusal(
                GetVirtualMachineErrorModeled::ResourceNotFoundException,
            ));
        };
```

The store lookup it calls, which names `GetVirtualMachine` and the third cause outright — `src/state.rs:2950-2965`:
```
    /// The virtual machine a read AT `now` resolves `arn` to: the record stored under it,
    /// once the sync that discovered it has reported it
    /// ([`StoredVirtualMachine::discovered_as_of`]).
    ///
    /// `None` — so `GetVirtualMachine` refuses the ARN — both for an ARN no machine is
    /// stored under and for a machine whose discovering sync has not fallen due yet: until
    /// then the machine is not part of any inventory this service holds, and the listing
    /// that would hand a client its ARN does not report it either.
    pub fn virtual_machine_as_of(
        &self,
        arn: &str,
        now: SystemTime,
    ) -> Option<&StoredVirtualMachine> {
        self.virtual_machine(arn)
            .filter(|machine| machine.discovered_as_of(now))
    }
```
and the predicate that makes the record present-but-unreported — `src/state.rs:1800-1802`:
```
    pub fn discovered_as_of(&self, now: SystemTime) -> bool {
        now >= self.discovered_time
    }
```

Why no test catches it: the census rule is enforced per ENTRY the census already has, and only for whether the shape is constructed at all — `tests/all/error_census_states_what_the_handler_answers.rs:116-140` walks `for entry in error_census(&source)` and asserts only `text.contains(&format!("Modeled::{shape}"))` against `states_it_is_not_answered(&entry)`; nothing holds the CONDITIONS an entry enumerates against the conditions the handler decides. The clock gate itself is exercised end-to-end (`tests/all/metadata_sync_publication_is_one_instant.rs:283-302` reads each machine back only once the listing reports it; `tests/all/metadata_sync_restart_supersedes_the_pending_sync.rs:183` asserts "GetVirtualMachine must resolve exactly the machines the listing reports"), so the behaviour is right and the census is the side that is wrong.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/get_virtual_machine.rs:64-73` and read what the `ResourceNotFoundException` entry says the refusal is for: an ARN "the store holds no virtual machine under", "whether no inventory ever reported one under that id or the hypervisor that reported it is gone" — two causes, both of which require the store to hold nothing.
2. Read the handler 110 lines below, `src/ops/get_virtual_machine.rs:178-185`: it calls `state.virtual_machine_as_of(&input.resource_arn, SystemTime::now())`, and its own comment says whether the ARN names a machine "is a fact of the STORE and the clock".
3. Read `src/state.rs:2950-2965`: `virtual_machine_as_of` answers `None` — "so `GetVirtualMachine` refuses the ARN" — "both for an ARN no machine is stored under AND for a machine whose discovering sync has not fallen due yet". The second case is a record the store DOES hold, so neither half of the census entry covers it.
4. Confirm the third cause is reachable over the wire: call `StartVirtualMachinesMetadataSync` on a hypervisor whose property mappings are configured, and immediately call `GetVirtualMachine` with the ARN of a machine the sync has recorded (it is in the store, `discovered_time = now + METADATA_SYNC_SUCCEEDS_AFTER`, `src/state.rs:2852`, `2864-2866`). The answer is 400 `ResourceNotFoundException` / `VirtualMachineNotFound` for an ARN the store holds a record under.
5. Confirm no test can see the mismatch: `tests/all/error_census_states_what_the_handler_answers.rs:116-140` only checks, per entry the census already carries, whether the handler constructs that shape — it never compares the conditions an entry enumerates with the conditions the handler decides.
