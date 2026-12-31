Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.agentregistrycontrol#AgentRegistryControl
Issue-Commit: f4ff03b27d63bb66cdf7b071dc0915b9dd0a1210

# The association store is keyed by the record's canonical ARN but the decision and the disassociation look it up by the raw request ARN

_Filed: 2026-12-27T08:32:08Z_
_Operation: UpdatePublisherAssociationApprovalStatus | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f4ff03b27d63bb66cdf7b071dc0915b9dd0a1210`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`AssociatePublisher` resolves the `recordArn` it is given through `crate::state::taggable_resource` — which it calls "the one place this service tells the ARN of a registry record from any other value" — and then keys the association store by the ARN the STORED record carries (`record.record_arn`), not by the string the request supplied. `taggable_resource` accepts any region of the shape the model's `RegistryRecordArn` pattern admits (`[a-z0-9-]+`), so a record ARN whose region is not the one the record's own ARN was minted in resolves to this account's record and the association is created under the canonical key.

The two operations that act on an existing association never resolve anything: `UpdatePublisherAssociationApprovalStatus` does `state.associations.get_mut(&input.record_arn)` and `DisassociatePublisher` does `state.associations.remove(&input.record_arn)`, both on the raw label. So the very ARN `AssociatePublisher` accepted and created an association for is refused by the decision operation with the opaque 403 that is supposed to mean "no association for the registry record", and the disassociation answers its documented 204 while removing nothing and leaving the association (and the public identifier it holds) in place — a later `AssociatePublisher` for the same record then answers 409 "already associated with publisher …" after the caller was told the disassociation succeeded. Every READ of the association resolves through the canonical ARN (`state.record_publisher_association(&record.record_arn)`), so the store, the reads and the create agree on one key and only these two writers disagree.

## Evidence

The create resolves and keys canonically — src/ops/associate_publisher.rs:271-276:
```
        // The record's ARN is resolved through the one place this service tells the ARN of a
        // registry record from any other value.
        let Some(crate::state::TaggableResource::Record {
            registry_id,
            record_id,
        }) = crate::state::taggable_resource(&input.record_arn)
```
src/ops/associate_publisher.rs:324: `let record_arn = record.record_arn.clone();`
src/ops/associate_publisher.rs:440: `state.associations.insert(record_arn.clone(), association);`

The resolver accepts ANY region of the modelled shape — src/state.rs:1314-1318:
```
    let regional = !parsed.region.is_empty()
        && parsed
            .region
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
```
(the registry/record arms below it then match on `registry_id`/`record_id` alone), while the canonical ARN is built from the request's own credential scope — src/state.rs:1450-1459 (`request_region`) via `registry_arn(&region, &registry_id)` at src/ops/create_registry.rs:269.

The two writers that skip the resolution — src/ops/update_publisher_association_approval_status.rs:175:
```
        let Some(association) = state.associations.get_mut(&input.record_arn) else {
```
with the refusal it then answers documented at :168-174 as "If the caller has no publisher association for the registry record, the request fails with AccessDeniedException"; and src/ops/disassociate_publisher.rs:180-184:
```
        // "Disassociating a registry record that has no association succeeds": the record's
        // public identifier is released either way, so the answer does not depend on
        // whether there was one to remove. The association store is keyed by the record's
        // ARN, so one removal is all of it.
        state.associations.remove(&input.record_arn);
```
— "the record's public identifier is released either way" is exactly what does not happen here.

The reads use the canonical key — src/ops/get_registry_record.rs:294-295 `publisher_association: state.record_publisher_association(&record.record_arn),` and src/state.rs:1092-1099.

Test coverage: every association test addresses `/associations/{record_arn}` with the ARN taken out of the create's own answer (tests/all/publisher_surface.rs:1099-1163, tests/all/record_publisher_association_report.rs:405-480, tests/all/registry_lifecycle.rs:3320-3339), so no test presents a record ARN in any other admitted form and nothing pins today's behaviour.

## Steps to Reproduce

1. CreateRegistry, create a record in it, drive it to APPROVED, and CreatePublisher a domain and wait until it is ACTIVE (sign every request in us-east-1).
2. Take the record's ARN from the create's answer and replace the region segment with another well-formed region, e.g. arn:aws:agent-registry:us-west-2:000000000000:registry/<registryId>/record/<recordId>.
3. POST /associations with {"recordArn":"<that ARN>","publisherArn":"<publisherArn>"} — observe 201; the answer's recordArn is the canonical us-east-1 ARN and the association is stored under it.
4. PATCH /associations/<that same ARN> with {"approvalStatus":"APPROVED","approvalStatusReason":"ok"} — observe 403 AccessDeniedException "Access denied.", for the association the previous call just created.
5. DELETE /associations/<that same ARN> — observe 204, then GET /associations and see the association still listed.
6. POST /associations again with the same body — observe 409 ConflictException "… is already associated with publisher …", after the caller was told the disassociation succeeded.
