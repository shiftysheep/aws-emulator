Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: a84be5c425c169bd1a26b30cc0b0fe6c07d5622c

# DeleteHypervisor's own file says "a success says what was really deleted" while the store call it makes also destroys every virtual-machine record of that hypervisor's inventory and the client tags on them

_Filed: 2026-12-29T10:04:38Z_
_Operation: DeleteHypervisor | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `a84be5c425c169bd1a26b30cc0b0fe6c07d5622c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`delete_hypervisor.rs` is declared "the ONLY file to touch for this operation", and everything it says about what the call destroys is singular: the `@op` summary says it "removes the record [`crate::state`] holds for the ARN and hands back the ARN that was removed", and the handler's one inline comment says "The ARN comes back off the REMOVED record, so a success says what was really deleted".

The store method it calls does more than that. `ComAmazonawsBackupgatewayBackuponpremisesV20210101State::remove_hypervisor` removes the hypervisor AND then `retain`s away every `StoredVirtualMachine` whose `hypervisor_arn` is that ARN. So one `DeleteHypervisor` call deletes N further records of a DIFFERENT resource class — records that `GetVirtualMachine`, `ListVirtualMachines`, `ListTagsForResource`, `TagResource` and `UntagResource` all resolve, and which carry the AWS tags a client wrote on them through `TagResource`. Those tags are state the crate deliberately protects elsewhere: `record_virtual_machine` keeps a machine's `tags` across a re-sync precisely "because a tag is written through `TagResource` and belongs to the resource". After a delete they are gone, and a later import of the same host plus a sync mints machines under fresh ARNs with empty tag maps, so the loss is not recoverable.

The cascade itself is deliberate and is documented in two other places in this crate — `remove_hypervisor`'s own doc and `GetVirtualMachine`'s `## Errors` census, which explicitly lists "a machine whose hypervisor is gone — its inventory went with it" as a cause of its not-found refusal. What is wrong is that the operation that CAUSES it states the opposite scope in the one file a maintainer or caller reads for this operation: its summary and its `## Errors` census name one record, and the sentence "a success says what was really deleted" is false of a response that names only the hypervisor ARN. The crate's own top-level virtual-machine paragraph in `state.rs`, which enumerates how a machine record gets into the store and which operations report it, is silent on removal too, so nothing on the delete side of the crate records that a second resource class is destroyed.

The fix is to state the cascade where the cascade is caused (the `@op` doc and the handler comment of `delete_hypervisor.rs`, and the virtual-machine paragraph of `state.rs`), matching the wording `remove_hypervisor` and `get_virtual_machine.rs` already use. Every response and every existing test stays unchanged.

## Evidence

The operation's own file, claiming one record — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/delete_hypervisor.rs:3-5`:
```
//! @op DeleteHypervisor
//! Deletes a hypervisor: removes the record [`crate::state`] holds for the ARN and hands
//! back the ARN that was removed. This is the ONLY file to touch for this operation.
```
and the handler's only inline comment — same file `:189-196`:
```
        // The ARN comes back off the REMOVED record, so a success says what was really
        // deleted. An ARN with no record — never imported, or deleted by an earlier call
        // — is the `ResourceNotFoundException` the model declares for this operation,
        // which this service answers for a hypervisor at HTTP 400 with `ErrorCode`
        // `HypervisorNotFound` (`crate::state::MissingResource`); @idempotent describes
        // the effect of repeating the call, not a success for a resource that is not
        // there.
        let removed = state.lock().remove_hypervisor(&input.hypervisor_arn);
```
Its `## Errors` census names no other resource either — same file `:59-78` (the `ResourceNotFoundException` entry speaks only of "a well-formed `HypervisorArn` the store holds no hypervisor under").

The other side — the cascade the call really performs, `src/state.rs:2621-2626` and `:2640-2644`:
```
    /// Remove the hypervisor stored under `arn`, returning the record that was removed.
    ///
    /// The machines of its inventory go with it: a [`StoredVirtualMachine`] is a machine
    /// ON a hypervisor, so once the hypervisor is gone the service holds no inventory for
    /// it and `ListVirtualMachines` reports none — rather than machines whose
    /// `HypervisorId` names nothing.
```
```
    pub fn remove_hypervisor(&mut self, arn: &str) -> Option<StoredHypervisor> {
        let removed = self.hypervisors.remove(arn)?;
        self.virtual_machines
            .retain(|_, machine| machine.hypervisor_arn != arn);
        Some(removed)
    }
```

The destroyed records are client-tagged state the crate protects on every other path — `src/state.rs:2927-2930`:
```
        // A machine's AWS tags are kept across a re-sync, exactly as its
        // `discovered_time` is: a tag is written through `TagResource` and belongs to the
        // resource, so re-reporting the hypervisor's inventory does not clear what a
        // client tagged the machine with.
```
and they are taggable resources of this service — `src/state.rs:74-80`:
```
//! to it, which no listing carries. A machine is as taggable as the other two resources:
//! the tagging operations resolve their one `ResourceARN` member against every map this
//! store owns ([`ComAmazonawsBackupgatewayBackuponpremisesV20210101State::resource_tags`]),
//! so the AWS tags a client writes on a machine ([`StoredVirtualMachine::tags`], which
//! are not the VMware tags its inventory reported) live on the record beside the rest of
//! it, and a resource a read of this service resolves is one the tagging operations
//! resolve too.
```

A third place in the crate DOES state the cascade, which is why the silence in the delete's own file is an inconsistency rather than an undocumented design — `src/ops/get_virtual_machine.rs:71-74`:
```
//!   the lookup below). So the refusal is answered for an id no inventory ever reported a
//!   machine under, for a machine whose hypervisor is gone — its inventory went with it
//!   ([`crate::state::ComAmazonawsBackupgatewayBackuponpremisesV20210101State::remove_hypervisor`])
//!   — and for a machine this store DOES hold a record under whose discovering metadata sync
```
while the crate's own virtual-machine paragraph, which enumerates how such a record enters the store and who reports it, says nothing about anything removing one — `src/state.rs:59-67`:
```
//! The third resource this store owns is the **virtual machine**
//! ([`StoredVirtualMachine`]), keyed by its own ARN. A virtual machine is not minted by a
//! request — no operation of this model creates one; it is part of the INVENTORY of the
//! hypervisor it runs on, and the service event that materialises that inventory is a
//! METADATA SYNC of the hypervisor
//! ([`ComAmazonawsBackupgatewayBackuponpremisesV20210101State::start_metadata_sync`]),
//! which records every machine the hypervisor reports through
//! [`ComAmazonawsBackupgatewayBackuponpremisesV20210101State::record_virtual_machine`] —
//! the one way a record gets here, and only for a hypervisor this store holds.
```

Test coverage: the cascade's behaviour is exercised by `tests/all/virtual_machine_inventory_sync.rs` and `tests/all/synced_inventory_is_per_hypervisor_record.rs`, and the hypervisor delete itself by `tests/all/hypervisor_reads.rs` / `tests/all/negative_paths.rs`; no suite holds `delete_hypervisor.rs`'s own doc to what the call destroys, which is why the single-record wording survived.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/delete_hypervisor.rs:3-5` and read the operation summary: the call "removes the record [`crate::state`] holds for the ARN and hands back the ARN that was removed", in a file that declares itself "the ONLY file to touch for this operation".
2. Read the handler's only inline comment at the same file `:189-190`: "The ARN comes back off the REMOVED record, so a success says what was really deleted."
3. Read its `## Errors` census at `:59-78`: the `ResourceNotFoundException` entry speaks only of a `HypervisorArn` the store holds no hypervisor under; no entry and no sentence in the file mentions a second resource class.
4. Open `src/state.rs:2640-2644` and read what `remove_hypervisor` actually does: after `self.hypervisors.remove(arn)?` it runs `self.virtual_machines.retain(|_, machine| machine.hypervisor_arn != arn)`, deleting every virtual-machine record of that hypervisor.
5. Open `src/state.rs:2927-2930` and confirm those records carry client state the crate otherwise preserves: a machine's AWS `tags` are kept across a re-sync "because a tag is written through `TagResource` and belongs to the resource".
6. Open `src/ops/get_virtual_machine.rs:71-74` and confirm another operation's census DOES state the cascade ("for a machine whose hypervisor is gone — its inventory went with it"), so the two operation files disagree about what `DeleteHypervisor` destroys.
7. Open `src/state.rs:59-67` and confirm the crate's virtual-machine paragraph enumerates "the one way a record gets here" and never says anything removes one.
8. Concretely: import a hypervisor, put its property mappings, start a metadata sync, wait for it to fall due, `TagResource` one of the reported machines, then `DeleteHypervisor`. The 200 names only the hypervisor ARN, while `GetVirtualMachine` / `ListTagsForResource` on the tagged machine now refuse — state the operation's own file never says the call removes.
