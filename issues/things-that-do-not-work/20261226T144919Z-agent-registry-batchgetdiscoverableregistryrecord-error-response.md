Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.agentregistry#AgentRegistry
Issue-Commit: 0c1dd8696d135829e799cf8d571d9a3760cd7fe2

# registry_not_found concatenates the caller's identifier into a message member the model bounds at 2048, so a maximal RegistryIdentifier yields a 2068-character message

_Filed: 2026-12-26T14:49:19Z_
_Operation: BatchGetDiscoverableRegistryRecord | Class: error-response_

> _Note: this issue was identified against the code base at commit `0c1dd8696d135829e799cf8d571d9a3760cd7fe2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::registry_not_found` is the one place every discovery read words its 404, and it builds the message by prefixing a fixed 20-character sentence onto the identifier the request supplied, verbatim and unbounded. The model bounds `ResourceNotFoundException$message` at 2048 characters (it targets `NonBlankString`), while it bounds `RegistryIdentifier` at 2048 characters too. A request naming a registry at the identifier's own modelled maximum therefore produces a `message` of 20 + 2048 = 2068 characters — a response member outside the constraint its own member schema declares. The handler calls `owner::resolve` for every entry, so all three discovery reads emit it; nothing in the crate states a bound on the concatenated sentence, and the only comment on it insists the identifier is stated "exactly as the request supplied it ... so a caller reads its own value back", i.e. it rules out trimming at the point where the overflow happens. The identifier length is reachable within the pattern: both `(-[^:]+)?` (the partition suffix) and `[a-z0-9-]+` (the Region segment) are unbounded in the regex, so an ARN of exactly 2048 characters matches it.

## Evidence

Smithy (smithy_query shape=ResourceNotFoundException): `"message": {"target": "NonBlankString", "length": {"min": 1, "max": 2048}, "pattern": "^[\\s\\S]+$"}` — and `NonBlankString` itself: `{"type": "string", "length": {"min": 1, "max": 2048}}`.

Smithy (smithy_query shape=RegistryIdentifier): `{"type": "string", "length": {"min": 1, "max": 2048}, "pattern": "^(arn:aws(-[^:]+)?:agent-registry:[a-z0-9-]+:[0-9]{12}:registry/)?[a-zA-Z0-9]{12,16}$"}` — the same shape `RegistryRecordsEntry$registryId`, `ListDiscoverableRegistryRecordsRequest$registryId` and `RegistryIdList`'s member all target.

services/service-com-amazonaws-agentregistry-agentregistry/src/state.rs:373:
```
/// The fixed text of the refusal a discovery read answers for a registry this
/// service does not hold. The identifier follows it and is the only variable part.
const REGISTRY_NOT_FOUND: &str = "Registry not found: ";
```
(20 characters, including the trailing space.)

services/service-com-amazonaws-agentregistry-agentregistry/src/state.rs:379-386:
```
/// Shared by every operation that resolves a registry, so one refusal is worded
/// one way. The identifier is stated exactly as the request supplied it — a bare
/// registry id or the registry's full ARN — never the id parsed back out of it,
/// so a caller reads its own value back.
pub fn registry_not_found(identifier: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(format!("{REGISTRY_NOT_FOUND}{identifier}")),
    }
}
```
No length check anywhere between the input bound and this `format!`.

The call path, services/service-com-amazonaws-agentregistry-agentregistry/src/state/owner.rs:105-107:
```
        Ok(None) => Err(Refusal::registry_not_found(super::registry_not_found(
            identifier,
        ))),
```
reached from services/service-com-amazonaws-agentregistry-agentregistry/src/ops/batch_get_discoverable_registry_record.rs:186-189:
```
            let registry = crate::state::owner::resolve::<_, Self::Error>(
                &*self.engine,
                &entry.registry_id,
            )?;
```

Test coverage: `tests/all/discovery_read_path.rs:932 an_unknown_registry_is_reported_as_resource_not_found` and `tests/all/registry_read_refusals.rs:157 a_registry_this_service_does_not_hold_is_refused_by_every_read` / `:1348 every_read_states_a_registry_that_does_not_resolve_one_way` exercise this refusal only with short identifiers (`abc123def456`-style ids and short ARNs), so no existing test pins a message at or past the member's bound.

## Steps to Reproduce

1. Build a registry ARN of exactly 2048 characters that satisfies `RegistryIdentifier`'s pattern: `"arn:aws:agent-registry:" (23 chars) + "a".repeat(1990) + ":000000000000:registry/" (23 chars) + "abc123def456" (12 chars)`. The Region segment `[a-z0-9-]+` is unbounded in the pattern, so this value passes both the `@pattern` and the `@length(min:1,max:2048)` the framework checks before `handle` runs.
2. POST that value to `/discoverable-records-batch` as `{"entries":[{"registryId":"<the 2048-char ARN>","recordIds":["rec000000001"]}]}` against a store that holds no such registry.
3. The handler reaches `crate::state::owner::resolve` (batch_get_discoverable_registry_record.rs:186), which calls `crate::state::registry_not_found(identifier)` (state.rs:382).
4. Observe the 404 body's `message`: `"Registry not found: " + <2048 chars>` = 2068 characters, against `ResourceNotFoundException$message`'s declared `@length(max: 2048)`.
5. The same overflow is reachable through `SearchDiscoverableRegistryRecords` (`registryIds: ["<the 2048-char ARN>"]`) and `ListDiscoverableRegistryRecords` (the percent-encoded `{registryId}` label), since all three go through the one resolver.
