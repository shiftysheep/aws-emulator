Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.agentregistry#AgentRegistry
Issue-Commit: e534124a4e04c7173185c1349e0805a0e1ef9c2e

# A record ARN naming another partition/Region/account's registry is treated as in scope, though the handler's own comment says it does not resolve

_Filed: 2026-12-26T16:13:49Z_
_Operation: BatchGetDiscoverableRegistryRecord | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `e534124a4e04c7173185c1349e0805a0e1ef9c2e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`BatchGetDiscoverableRegistryRecord` decides whether a requested `RecordIdentifier` in ARN form belongs to the entry's registry by comparing ONLY the bare 12-16 character registry-id segment of the two identifiers. Everything else a registry ARN carries — partition, Region and account — is discarded before the comparison, so a record ARN such as `arn:aws-us-gov:agent-registry:us-gov-west-1:999999999999:registry/abc123def456/record/rec000000001` is treated as naming the same registry as the entry's `arn:aws:agent-registry:us-east-1:000000000000:registry/abc123def456`, and the LOCAL registry's record `rec000000001` is returned in `registryRecords` as if it were the record the caller asked for.

The handler states the opposite rule immediately above the comparison, and the same handler judges the entry's own registry ARN in full (partition, Region, account included) for the IAM decision through the crate's shared ARN parse. So one line of this handler reads a registry ARN as a fully-qualified ARN and the next reads it as a 12-character substring. The result is that an identifier naming a registry this service does not hold is answered with another registry's record (a 200 with a wrong record) instead of the per-record `RESOURCE_NOT_FOUND` entry every other out-of-scope identifier gets — an error turned into a success.

## Evidence

The rule the handler states, and the comparison under it — `services/service-com-amazonaws-agentregistry-agentregistry/src/ops/batch_get_discoverable_registry_record.rs:190-200`:
```
190            let registry_id = crate::state::registry_id_from_identifier(&entry.registry_id);
191            for requested in &entry.record_ids {
192                // A record ARN names its own registry; one that names a different
193                // registry than the entry does not resolve here, the same as any
194                // other identifier this registry does not expose.
195                let (named_registry, record_id) =
196                    crate::state::record_identifier_parts(requested);
197                let in_scope = named_registry.is_none_or(|named| named == registry_id);
```

Both sides of that `==` are reduced to the id segment alone — `src/state.rs:400-405` and `src/state.rs:235-240`:
```
400 pub fn record_identifier_parts(identifier: &str) -> (Option<&str>, &str) {
401     match identifier.split_once("/record/") {
402         Some((prefix, record_id)) => (Some(registry_id_from_identifier(prefix)), record_id),
...
235 pub fn registry_id_from_identifier(identifier: &str) -> &str {
236     match identifier.rsplit_once(":registry/") {
237         Some((_, registry_id)) => registry_id,
238         None => identifier,
239     }
```
So for `arn:aws-us-gov:agent-registry:us-gov-west-1:999999999999:registry/abc123def456/record/rec000000001` the comparison value is exactly `abc123def456`.

The same handler reads the entry's registry ARN in FULL for its authorization decision, through the shared ARN parse this crate already depends on — `src/state/authorization.rs:117-122`:
```
/// The ARN is judged as sent, read through the shared ARN parse
/// ([`::service_common::arn::parse_of`]) so this service and the ones that mint these ARNs
/// agree on what an ARN of it is.
pub fn carried_registry_resource(identifier: &str) -> Option<&str> {
    ::service_common::arn::parse_of(identifier, crate::state::ARN_SERVICE).map(|_| identifier)
}
```
and `services/common/src/arn.rs:353` `pub fn parse_of<'a>(value: &'a str, expected: &str) -> Option<Arn<'a>>` returns every field of the ARN, so the partition/Region/account the record-scope check throws away are available to it.

Test coverage: the out-of-scope case is pinned only for a record ARN whose registry ID differs — `tests/all/discovery_read_path.rs:966-978`:
```
966    // An existing record id, but under a registry the entry does not name.
967    let foreign_arn =
968        format!("arn:aws:agent-registry:us-east-1:000000000000:registry/{BULK_REGISTRY}/record/rec000000001");
...
977        // A record ARN scoped to a different registry than the entry names.
978        (foreign_arn.as_str(), false),
```
No case varies the partition, Region or account while holding the registry ID fixed, so the divergence is unpinned — even though cross-partition registry identifiers are an exercised input form for this very read (`tests/all/registry_read_refusals.rs:172` and `src/state/authorization.rs:435-447` both feed it `arn:aws-us-gov:agent-registry:us-gov-west-1:...`).

## Steps to Reproduce

1. Through the control plane, create a registry and a record in it, submit and approve the record so it is discoverable; note its registry id (e.g. `abc123def456`) and record id (e.g. `rec000000001`).
2. POST /discoverable-records-batch with body {"entries": [{"registryId": "arn:aws:agent-registry:us-east-1:000000000000:registry/abc123def456", "recordIds": ["arn:aws-us-gov:agent-registry:us-gov-west-1:999999999999:registry/abc123def456/record/rec000000001"]}]}.
3. Observe HTTP 200 with the LOCAL (aws/us-east-1/000000000000) registry's record in `registryRecords` and an empty `errors` list: `record_identifier_parts` reduced the requested ARN to `abc123def456` (state.rs:402) and `in_scope` (batch_get_discoverable_registry_record.rs:197) compared only that segment.
4. Compare with the pinned case: change only the registry-id segment of the same record ARN to another registry's id and the record is reported in `errors` with `RESOURCE_NOT_FOUND`, which is the outcome the handler's comment at lines 192-194 claims for every ARN naming a different registry.
5. Compare with the same handler's authorization half: `carried_registry_resource` (authorization.rs:120) judges the entry's `arn:aws-us-gov:...` ARN as sent, partition/Region/account included, so one identifier is read two different ways inside one request.
