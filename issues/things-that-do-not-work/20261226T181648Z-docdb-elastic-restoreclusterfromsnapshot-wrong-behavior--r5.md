Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.docdbelastic#ChimeraDbLionfishServiceLambda
Issue-Commit: 301a78aae877f6df74ffbe85360f648b90bc8c27

# name_conflict's doc claims every name-minting operation refuses a taken name through it, while RestoreClusterFromSnapshot — one of the crate's two cluster-minting operations — refuses one 400 through cluster_name_taken

_Filed: 2026-12-26T18:16:48Z_
_Operation: RestoreClusterFromSnapshot | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `301a78aae877f6df74ffbe85360f648b90bc8c27`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`state::name_conflict` is documented as the single constructor every name-minting operation of this service reaches for a duplicate name, and the duplicate-name test suite repeats the same census ("every name-minting operation of the implemented lifecycle"). Both are untrue of `RestoreClusterFromSnapshot`, which mints a NAMED cluster — the crate's own `minted_cluster_registration` suite calls it one of "the only two this service binds that answer with a newly minted `Cluster`" — and refuses a name already held with `state::cluster_name_taken`, a 400 `ValidationException` whose sentence interpolates BOTH the requested and the stored name, not the fixed 409 sentence `name_conflict` builds.

The divergent BEHAVIOUR is recorded and must not move: `cluster_name_taken`'s own doc states it ("nor as the duplicate-name conflict a create answers"), the restore handler states it inline ("the recorded refusal of a restore under an existing cluster's name is HTTP 400 `ValidationException`, where `CreateCluster` answers 409"), and `tests/all/restore_name_taken_wording.rs` pins it. What is wrong is the rule the crate writes down beside it: `name_conflict`'s doc asserts a universal that the same file's next helper contradicts, so a reader (or a future minting operation) is told the 409 constructor covers a case it does not. The fix is to state the real scope — the three operations that actually reach it (`CreateCluster`, `CreateClusterSnapshot`, `CopyClusterSnapshot`) and the restore's own exception — and to correct the suite's census; no response body, status or existing test changes.

## Evidence

The universal census — `src/state.rs:1576-1584`:
```
/// The `ConflictException` (HTTP 409) for a create whose requested name is already held
/// by the resource `existing_arn` of kind `kind`.
///
/// Every operation that mints a NAMED resource of a kind this service owns refuses a
/// name already in use through this one constructor, so the duplicate-name conflict is
/// worded identically wherever it is raised: the fixed sentence of the colliding
/// resource's class ([`ResourceKind::duplicate_name_message`]), with the requested name
/// nowhere in it and the ARN of the resource that already holds the name in `resourceId`.
pub fn name_conflict(kind: ResourceKind, existing_arn: &str) -> ConflictException {
```

The operation that mints a named cluster and does NOT reach it — `src/ops/restore_cluster_from_snapshot.rs:421-443`:
```
/// Refuse a restore under a name a cluster already holds.
///
/// `stored_name` is the name as this service stores it (lower-cased) and `requested` the name
/// exactly as the request spelled it, which is what the refusal states beside the stored name
/// of the cluster holding it ([`state::cluster_name_taken`]).
fn name_is_free(
...
    Err(RestoreClusterFromSnapshotErrorModeled::ValidationException(
        crate::state::cluster_name_taken(requested, &existing_name),
    )
    .into())
```

…called from the mint path — `src/ops/restore_cluster_from_snapshot.rs:248-253`:
```
            // A name already in use is refused as request validation here, not as a state
            // conflict: the recorded refusal of a restore under an existing cluster's name
            // is HTTP 400 `ValidationException`, where `CreateCluster` answers 409. The
            // comparison is case-insensitive, which is the rule the refusal states, so it
            // names both the name the request spelled and the stored name holding it.
            name_is_free(&guard, &cluster_name, &input.cluster_name)?;
```

The same file's next helper states the exception explicitly — `src/state.rs:1211-1220`:
```
/// The `ValidationException` (HTTP 400) for a restore asked to mint a cluster under a
/// name an existing cluster already holds.
///
/// A restore does not word this as the `Invalid Input - '<subject>'. <rule>` sentence
/// [`invalid_input`] builds, nor as the duplicate-name conflict a create answers
/// ([`ResourceKind::duplicate_name_message`]): it states the rule that was broken —
```

That restore IS a name-minting operation of a class this service owns — `tests/all/minted_cluster_registration.rs:12-16`:
```
//! The rows span what the rule generalises over: which operation minted the cluster
//! (`CreateCluster`, `RestoreClusterFromSnapshot` — the only two this service binds that
//! answer with a newly minted `Cluster`, per
//! `smithy_query(query="digest")`), and which operation then tries to take the
//! name it holds (either of those two again).
```

The suite repeating the false census — `tests/all/duplicate_name_conflict_wording.rs:11-16`:
```
//! The rule generalises over the operation that mints the resource, over the resource
//! class and over the NAME asked for, so the tables below span every name-minting
//! operation of the implemented lifecycle and, for each, names differing in length (both
//! published bounds of the modelled member), in case, in character set and in which
//! request member carries them: one sentence per class must serve all of them, which is
//! exactly what a name-interpolated message cannot do.
```
…whose tables drive only `POST /cluster`, `POST /cluster-snapshot` and `POST /cluster-snapshot/{arn}/copy` (`tests/all/duplicate_name_conflict_wording.rs:301-311, 344-389, 438-465`) and never `POST /cluster-snapshot/{arn}/restore`.

Test coverage that pins the behaviour as it stands (and must not move): `tests/all/restore_name_taken_wording.rs`, `tests/all/duplicate_name_conflict_wording.rs`, `tests/all/minted_cluster_registration.rs`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/state.rs` at line 1579 and read the census: "Every operation that mints a NAMED resource of a kind this service owns refuses a name already in use through this one constructor".
2. Grep the crate for `name_conflict(`: it is reached only from `src/ops/create_cluster.rs:287`, `src/ops/create_cluster.rs:352`, `src/ops/create_cluster_snapshot.rs:229` and `src/ops/copy_cluster_snapshot.rs:248`.
3. Read `tests/all/minted_cluster_registration.rs:12-16`: `RestoreClusterFromSnapshot` is one of exactly two operations of this service that mint a named `Cluster`.
4. Read `src/ops/restore_cluster_from_snapshot.rs:253` and `:426-443`: the restore refuses a taken cluster name through `name_is_free` -> `state::cluster_name_taken`, a 400 `ValidationException` with both names interpolated, never through `name_conflict`.
5. Read `src/state.rs:1211-1220`: the same file's `cluster_name_taken` doc states the restore does NOT word it "as the duplicate-name conflict a create answers", directly contradicting the universal at line 1579.
6. Read `tests/all/duplicate_name_conflict_wording.rs:11-16` and then its three test bodies (lines 301, 344, 438): the suite claims to span "every name-minting operation of the implemented lifecycle" and never issues a restore request.
