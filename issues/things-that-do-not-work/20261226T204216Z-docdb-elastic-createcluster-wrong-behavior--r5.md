Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.docdbelastic#ChimeraDbLionfishServiceLambda
Issue-Commit: d96480be0b6566f79245198a701d1f732e00fae3

# sharding.rs states twice that "this endpoint's own refusals" carry no codeName, while refusal.rs's own module doc and two of its own constructors (both test-pinned) carry one

_Filed: 2026-12-26T20:42:16Z_
_Operation: CreateCluster | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d96480be0b6566f79245198a701d1f732e00fae3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The elastic data plane words its own MongoDB-wire refusals in two files of this crate, and the two disagree about a member the wire reply actually carries.

`state/cluster_data_plane/sharding.rs` justifies the absence of `codeName` on its refusals by a GENERAL rule about the endpoint: "It carries no `codeName` either, as this endpoint's own refusals do not" (stated at sharding.rs:338-339 and again at sharding.rs:389-390).

`state/cluster_data_plane/refusal.rs` — the module whose header is "How an elastic cluster's endpoint REFUSES a command" — states the opposite in prose ("some of them carry no `codeName` at all", i.e. only some) and builds two of this endpoint's OWN refusals with one: `authorization_failed()` carries `code_name: Some("AuthorizationFailed")` and `invalid_namespace()` carries `code_name: Some("InvalidNamespace")`. A third group — `failed_to_parse`, `illegal_operation`, `command_not_found` — is `Refusal::from(document_engine::fault::…)`, and the engine's builders always set a `code_name`, so even a refusal raised by THIS endpoint's own reading of its own command (`refusal::failed_to_parse("shardCollection needs a key")`, sharding.rs:174) answers `codeName: "FailedToParse"`.

The divergence is visible on one command. `shardCollection` of a malformed namespace answers `codeName: "InvalidNamespace"` (via `split_namespace`, sharding.rs:116/118), `shardCollection` with no `key` member answers `codeName: "FailedToParse"`, and `shardCollection` with a two-field key answers NO `codeName` — three refusals of the same command, worded under one stated rule that only the third obeys.

The BEHAVIOUR is pinned on both sides and must not move: tests assert that the key-shape refusals carry no `codeName`, and other tests assert `codeName: "AuthorizationFailed"`. What is wrong is the rule the crate writes down: sharding.rs generalises its own per-refusal choice into a false claim about the whole endpoint, contradicting refusal.rs's own header sentence. Fixing the stated rule (per-refusal, not per-endpoint) changes no response body, no status and no existing test.

## Evidence

The general rule sharding.rs states for the whole endpoint — `src/state/cluster_data_plane/sharding.rs:336-339`:
```
/// The sentence is this endpoint's own and is FIXED text: it carries no part of the request,
/// and it says what failed — the collection was not created — rather than naming a key that
/// was not found, which is what the numeric code alone would read as. It carries no `codeName`
/// either, as this endpoint's own refusals do not.
```
…and again at `src/state/cluster_data_plane/sharding.rs:388-390`:
```
/// An upserting statement whose filter pins no shard key, so the document it would insert
/// belongs to no shard the cluster could send it to. Fixed text, carrying no `codeName`, as
/// this endpoint's own refusals do not.
```

The refusal module's own header says only SOME do — `src/state/cluster_data_plane/refusal.rs:10-12`:
```
//! An elastic cluster words some of those refusals differently from an Amazon DocumentDB
//! cluster of instances, and some of them carry no `codeName` at all, so an elastic refusal is
//! built by this endpoint and never taken from the document engine's own builders.
```

Two of this endpoint's own refusals that DO carry one — `src/state/cluster_data_plane/refusal.rs:91-97`:
```
pub fn authorization_failed() -> Refusal {
    Refusal {
        code: 13,
        code_name: Some("AuthorizationFailed"),
        message: "Authorization failed.".to_string(),
    }
}
```
and `src/state/cluster_data_plane/refusal.rs:152-158`:
```
pub fn invalid_namespace(namespace: &str) -> Refusal {
    Refusal {
        code: 73,
        code_name: Some("InvalidNamespace"),
        message: format!("Invalid namespace specified '{namespace}'"),
    }
}
```
`invalid_namespace` is raised by sharding.rs's own rule — `src/state/cluster_data_plane/sharding.rs:113-119`:
```
pub fn split_namespace(namespace: &str) -> Result<(String, String), Refusal> {
    let (database, collection) = namespace
        .split_once('.')
        .ok_or_else(|| refusal::invalid_namespace(namespace))?;
    if database.is_empty() || collection.is_empty() {
        return Err(refusal::invalid_namespace(namespace));
    }
```

The three delegating constructors, which always inherit a name — `src/state/cluster_data_plane/refusal.rs:133-136` plus `impl From<WireFault> for Refusal` at :75-83 (`code_name: Some(fault.code_name)`):
```
pub fn failed_to_parse(message: impl Into<String>) -> Refusal {
    Refusal::from(document_engine::fault::failed_to_parse(message))
}
```
and the engine's builder it takes — `services/service-com-amazonaws-docdb-amazonrdsv19/src/state/cluster_data_plane/fault.rs:47-53`:
```
pub fn failed_to_parse(message: impl Into<String>) -> WireFault {
    WireFault {
        code: 9,
        code_name: "FailedToParse",
        message: message.into(),
    }
}
```
used for this endpoint's own reading of its own command — `src/state/cluster_data_plane/sharding.rs:173-175`:
```
    let Some(Bson::Document(key)) = command.get("key") else {
        return Err(refusal::failed_to_parse("shardCollection needs a key"));
    };
```

Test coverage pinning BOTH sides as they stand (so only the stated rule may move): `tests/all/cluster_mongo_data_plane.rs:853` and `:927` assert `!reply.contains_key("codeName")` for the shard-key refusals, while `tests/all/cluster_mongo_data_plane.rs:1306-1310` and `tests/all/cluster_credential_in_force.rs:86-90` assert `reply.get_str("codeName").ok() == Some("AuthorizationFailed")`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/state/cluster_data_plane/sharding.rs` at line 338 and read the rule it states for the whole endpoint: "It carries no `codeName` either, as this endpoint's own refusals do not"; the same claim is repeated at line 389.
2. Open `src/state/cluster_data_plane/refusal.rs` at line 11 and read the module header's weaker statement: "some of them carry no `codeName` at all".
3. Read `refusal.rs:91-97` (`authorization_failed`, `code_name: Some("AuthorizationFailed")`) and `refusal.rs:152-158` (`invalid_namespace`, `code_name: Some("InvalidNamespace")`): two refusals built by this endpoint that do carry the member sharding.rs says this endpoint's refusals do not.
4. Read `refusal.rs:133-136` and `impl From<WireFault> for Refusal` at `refusal.rs:75-83`: `failed_to_parse` takes the shared engine's builder, which sets `code_name: "FailedToParse"` (`services/service-com-amazonaws-docdb-amazonrdsv19/src/state/cluster_data_plane/fault.rs:47-53`).
5. Read `sharding.rs:116`, `:118`, `:168` and `:174`: the `shardCollection` path raises `invalid_namespace` and `failed_to_parse` itself, so the SAME command answers `codeName: "InvalidNamespace"` for a malformed namespace, `codeName: "FailedToParse"` for a missing `key`, and no `codeName` at all for a two-field key.
6. Confirm the behaviour is pinned and must not move: `tests/all/cluster_mongo_data_plane.rs:853`/`:927` assert no `codeName` on the key refusals, while `tests/all/cluster_mongo_data_plane.rs:1306-1310` and `tests/all/cluster_credential_in_force.rs:86-90` assert `codeName: "AuthorizationFailed"`.
