Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.docdbelastic#ChimeraDbLionfishServiceLambda
Issue-Commit: 04022f7f0762bbc685784e634d6386be2787cb86

# The shard-key write-screening pipeline is spelled twice, once in the `insert` branch and once in the `update` branch

_Filed: 2026-12-28T22:02:38Z_
_Operation: CreateCluster | Class: maintainability_

> _Note: this issue was identified against the code base at commit `04022f7f0762bbc685784e634d6386be2787cb86`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`commands::run` implements the SAME nine-step screened-write pipeline twice, once per write command it screens. Both copies do, in the same order: read the collection out of the command's first field, take the entry array out of its own member or hand the command on, refuse to screen a batch past the write-batch ceiling by handing it on, build the namespace, screen every entry under the shard-key lock, hand the command on untouched when nothing is screened out, narrow the member to the admitted entries, delegate, and report. The only parts that differ are the member name (`"documents"` vs `"updates"`) and the per-entry judge.

The crate itself states this as ONE rule, not two: `sharded_writes.rs`'s module doc words the whole pipeline once over "a write command [that] carries a LIST — the documents an `insert` stores, the statements an `update` applies", and the integration suite that pins it says the rule "generalises over … the command (`insert`, `update`)". The crate also centralises every other rule of this kind in exactly one place and says so — `page_of` ("Every list operation produces its page the same way, so the rule lives here once"), `page_start_bound`, `page_size`, `register_minted_cluster`, `ClusterRecord::write_status` ("The one writer of a cluster's status") — and several of those were centralised in response to earlier maintainability issues of this very crate.

Because the two copies are separate, a change to the pipeline has to be made twice or the two write commands drift: the FIXED issue "A partly screened sharded write decorates the engine's ok:0 command refusal with a writeErrors array" and the FIXED issue "Sharded-collection update screening reads a non-document `u` as an empty replacement" are both changes that had to be reasoned about per branch. Collapsing the two into one helper parameterised by the member name and the judge closure leaves every reply byte-identical: the steps, their order and the values handed to `Screening::of`/`narrowed`/`report` are already the same in both branches.

## Evidence

Copy 1 — the `insert` branch, `src/state/cluster_data_plane/commands.rs:173-195`:
```
        "insert" => {
            let collection = collection_of(argument, name)?;
            let Some(Bson::Array(documents)) = command.get("documents") else {
                // A command carrying no documents array is the shared layer's to refuse.
                return delegate(socket, session, &facts, database, command);
            };
            if !within_the_write_batch(documents) {
                return delegate(socket, session, &facts, database, command);
            }
            let namespace = format!("{database}.{collection}");
            let screening = {
                let keys = socket.storage.lock_shard_keys();
                Screening::of(documents, ordered(command), |document| {
                    sharding::document_carries_the_shard_key(&keys, &namespace, document)
                })
            };
            if screening.admits_everything() {
                return delegate(socket, session, &facts, database, command);
            }
            let narrowed = screening.narrowed(command, "documents", documents);
            let reply = delegate(socket, session, &facts, database, &narrowed)?;
            Ok(screening.report(reply))
        }
```

Copy 2 — the `update` branch, same file, `src/state/cluster_data_plane/commands.rs:196-246` (same nine steps, different member and judge):
```
        "update" => {
            let collection = collection_of(argument, name)?;
            let Some(Bson::Array(statements)) = command.get("updates") else {
                return delegate(socket, session, &facts, database, command);
            };
            if !within_the_write_batch(statements) {
                return delegate(socket, session, &facts, database, command);
            }
            let namespace = format!("{database}.{collection}");
            …
            let screening = {
                let keys = socket.storage.lock_shard_keys();
                Screening::of(statements, ordered(command), |statement| {
                    …
                })
            };
            if screening.admits_everything() {
                return delegate(socket, session, &facts, database, command);
            }
            let narrowed = screening.narrowed(command, "updates", statements);
            let reply = delegate(socket, session, &facts, database, &narrowed)?;
            Ok(screening.report(reply))
        }
```

The crate states it as ONE rule — `src/state/cluster_data_plane/sharded_writes.rs:6-18`:
```
//! A write command carries a LIST — the documents an `insert` stores, the statements an
//! `update` applies — and this wire reports a refusal of one ENTRY of that list per entry: in
//! the `writeErrors` array of a reply that is otherwise a success (`ok: 1`), carrying the index
//! of the entry it is about.
…
//! Either way what remains is handed to the shared command layer as the command the client sent
//! with its list narrowed to those entries, so the engine answers for them exactly as it does
//! for a write nothing screened — and every index it reports about them is mapped back to the
//! position the client sent ([`Screening::report`]).
```

…and the suite that pins it treats the command as a dimension of one rule — `tests/all/one_answer_for_a_refused_write_batch.rs:14-18`:
```
//! The rows span what the rule generalises over: the command (`insert`, `update`), what makes the
//! layer refuse the whole command (an entry it will not read as an entry at all …
```

The crate's own precedent for one-place rules — `src/state.rs:997` (`page_of`):
```
/// Every list operation produces its page the same way, so the rule lives here once,
```
and `src/state.rs:562-563` (`ClusterRecord::write_status`):
```
    /// The one writer of a cluster's status: a status written on the cluster is written on
    /// every shard it owns, …
```

Test coverage that must stay unchanged (all go over a real socket and would be byte-identical after the two copies are merged): `tests/all/one_answer_for_a_refused_write_batch.rs` (loops `for command in ["insert", "update"]`, line 245), `tests/all/sharded_write_statement_members.rs` (rows for both `"insert"` and `"update"`, lines 84/144/240/255/284/375), `tests/all/shard_key_value_moves_only_on_a_replayable_write.rs` (lines 209/221), `tests/all/cluster_mongo_data_plane.rs`, plus the unit tests in `sharded_writes.rs` (`an_ordered_write_stops_at_its_first_refused_entry`, `a_refused_command_is_answered_as_the_command_layer_answered_it`, `a_reported_index_is_the_position_the_client_sent`).

## Steps to Reproduce

1. Open `services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/state/cluster_data_plane/commands.rs` and read the `"insert"` arm at line 173 and the `"update"` arm at line 196 side by side: the same nine steps in the same order, differing only in the member name passed to `Screening::narrowed` and in the per-entry judge closure.
2. Read `src/state/cluster_data_plane/sharded_writes.rs:6-18`: the pipeline is documented once, as one rule over "the documents an `insert` stores, the statements an `update` applies".
3. Read `tests/all/one_answer_for_a_refused_write_batch.rs:14-18` and line 245 (`for command in ["insert", "update"]`): the suite asserts it as one rule parameterised by the command.
4. Compare with how this crate centralises its other cross-path rules in a single site — `src/state.rs:997` (`page_of`: "the rule lives here once"), `src/state.rs:966` (`page_start_bound`), `src/state.rs:1068` (`page_size`), `src/state.rs:267` (`register_minted_cluster`), `src/state.rs:568` (`write_status`: "The one writer of a cluster's status") — several of which were centralised by earlier FIXED maintainability issues of this same crate.
5. Confirm the merge is behaviour-preserving: both copies call `Screening::of(entries, ordered(command), judge)`, `screening.admits_everything()`, `screening.narrowed(command, member, entries)`, `delegate(...)` and `screening.report(reply)` with the same arguments in the same order, so one helper taking `(member, entries, judge)` answers every existing test identically.
