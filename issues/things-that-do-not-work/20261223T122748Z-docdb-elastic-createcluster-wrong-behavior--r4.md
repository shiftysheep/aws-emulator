Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.docdbelastic#ChimeraDbLionfishServiceLambda
Issue-Commit: a300498405c9eeed4fc13c1cad56e26d053b15da

# A partly screened sharded write decorates the engine's ok:0 command refusal with a writeErrors array, a reply shape the module's own rule says only an ok:1 reply carries

_Filed: 2026-12-23T12:27:48Z_
_Operation: CreateCluster | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `a300498405c9eeed4fc13c1cad56e26d053b15da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every elastic cluster's MongoDB data plane is opened by this handler (`state::cluster_data_plane::open_cluster_plane`, src/ops/create_cluster.rs:304), and the endpoint screens each entry of an `insert`/`update` of a SHARDED collection against the collection's shard key before handing the surviving entries on.

The screening module states the rule it implements: a per-entry refusal is reported "in the `writeErrors` array of a reply that is otherwise a success (`ok: 1`)" and "only a command that could not be run at all is answered `ok: 0`". But `Screening::report` is applied UNCONDITIONALLY to whatever `delegate` handed back, and `delegate` hands back the shared command layer's REFUSAL replies too: `engine_commands::execute` renders a `WireFault` as an `ok: 0` reply document rather than as an `Err`. So when a batch mixes (a) an entry the shard key refuses and (b) an entry the shared layer refuses the WHOLE command for, the client is answered a document that is simultaneously `ok: 0` with the engine's `errmsg`/`code` AND carries a `writeErrors` array naming only the screened entry.

The mix is directly reachable because the screening deliberately ADMITS an entry it will not judge — `document_carries_the_shard_key` returns `Ok(())` for a value that is not a document at all, "the shared command layer's to refuse" — and the shared layer refuses the whole command for exactly such a value ("every inserted value must be an object" / "every update statement must be an object"). The narrowed command therefore still contains the offending entry, comes back `ok: 0`, and is then decorated.

The resulting reply is a shape the wire never produces: a driver reading `ok: 0` raises a command failure, while a driver that reads `writeErrors` first is told that only the screened entry failed — when in fact nothing at all was written, including every admitted entry. The same `report` call also remaps `writeErrors`/`upserted` indexes of a reply that carries neither, and sorts a refusal array onto a failed command.

## Evidence

The rule the screening module states for itself — `src/state/cluster_data_plane/sharded_writes.rs:7-11`:

```
//! A write command carries a LIST — the documents an `insert` stores, the statements an
//! `update` applies — and this wire reports a refusal of one ENTRY of that list per entry: in
//! the `writeErrors` array of a reply that is otherwise a success (`ok: 1`), carrying the index
//! of the entry it is about. The command was served and this much of it did not go in, which is
//! what a driver raises as a bulk-write error rather than as a failed command; only a command
//! that could not be run at all is answered `ok: 0`.
```

The code that breaks it — `report` is applied to whatever came back, with no check that the reply is a success — `src/state/cluster_data_plane/commands.rs:192-194` (`insert`) and `:241-243` (`update`):

```
            let narrowed = screening.narrowed(command, "documents", documents);
            let reply = delegate(socket, session, &facts, database, &narrowed)?;
            Ok(screening.report(reply))
```

```
            let narrowed = screening.narrowed(command, "updates", statements);
            let reply = delegate(socket, session, &facts, database, &narrowed)?;
            Ok(screening.report(reply))
```

`delegate` returns a refusal reply as `Ok(...)`, so the `?` above never short-circuits on one — `src/state/cluster_data_plane/commands.rs:284-287`:

```
    let mut volume = socket.storage.lock_documents();
    Ok(engine_commands::execute(
        served, facts, &mut volume, database, command,
    ))
```

and that `execute` renders a refusal as an `ok: 0` DOCUMENT — `services/service-com-amazonaws-docdb-amazonrdsv19/src/state/cluster_data_plane/commands.rs:299-308`:

```
    match run(session, facts, volume, database, name, argument, command) {
        Ok(mut reply) => {
            // Every reply carries `ok`, which is what a client reads first.
            if !reply.contains_key("ok") {
                reply.insert("ok".to_string(), Bson::Double(1.0));
            }
            reply
        }
        Err(refusal) => refusal.to_reply(),
    }
```

`report` then inserts `writeErrors` into it regardless — `src/state/cluster_data_plane/sharded_writes.rs:82-110`:

```
    pub fn report(&self, mut reply: Document) -> Document {
        if self.refused.is_empty() {
            return reply;
        }
...
        errors.extend(
            self.refused
                .iter()
                .map(|(position, refusal)| Bson::Document(write_error(*position, refusal))),
        );
        // Reported in the order the client sent the entries, as a write error array is.
        errors.sort_by_key(index_of);
        reply.insert("writeErrors".to_string(), Bson::Array(errors));
```

Why the mix is reachable: the screening admits an entry it refuses to judge — `src/state/cluster_data_plane/sharding.rs:201-205`:

```
    // A value that is not a document at all is the shared command layer's to refuse, as it is
    // for an unsharded collection.
    let Bson::Document(document) = value else {
        return Ok(());
    };
```

and the shared layer refuses the WHOLE command for such a value — `services/service-com-amazonaws-docdb-amazonrdsv19/src/state/cluster_data_plane/commands.rs:713-717`:

```
    for value in values {
        match value {
            Bson::Document(document) => to_store.push(document.clone()),
            _ => return Err(fault::failed_to_parse("every inserted value must be an object")),
        }
```

and `:957-960` for `update`:

```
    for (index, statement) in statements.iter().enumerate() {
        let Bson::Document(statement) = statement else {
            return Err(fault::failed_to_parse("every update statement must be an object"));
        };
```

Test coverage: the screening's own unit tests (`src/state/cluster_data_plane/sharded_writes.rs:204-291` and `:296-335`) only ever hand `report` a SUCCESS reply (`::bson::doc! { "n": ... }`, `{"n":2,"nModified":0,...}`), so no row pins what happens when the delegated command came back `ok: 0`; and `tests/all/sharded_write_statement_members.rs` / `tests/all/cluster_mongo_data_plane.rs` contain no batch mixing a shard-key-refused entry with an entry the shared layer rejects the command for.

## Steps to Reproduce

1. CreateCluster with authType PLAIN_TEXT, adminUserName=admin, adminUserPassword=Secret123!, shardCapacity=2, shardCount=1; poll GetCluster until status is ACTIVE and read `clusterEndpoint`.
2. Open a TLS session to that endpoint and authenticate as the administrator with SCRAM-SHA-1.
3. Shard a collection: send `{"shardCollection": "shop.keyed", "key": {"tenant": "hashed"}}` against `admin` and confirm ok:1.
4. Send a batch against `shop` whose FIRST document is a well-formed value and whose SECOND carries no shard key: `{"insert": "keyed", "documents": ["not-a-document", {"total": 1}], "ordered": true}`. Entry 0 is admitted by the screening (it is not a document, so sharding.rs:203 returns Ok), entry 1 is refused for the missing shard key.
5. Observe the reply: the shared layer refused the narrowed command outright, so it carries `ok: 0` with `errmsg: "every inserted value must be an object"`, AND — inserted by `Screening::report` — a `writeErrors` array holding `{index: 1, code: 61, errmsg: "Insert for sharded collection must have shardKey"}`. Per sharded_writes.rs:7-11 a reply carrying `writeErrors` is "otherwise a success (ok: 1)" and "only a command that could not be run at all is answered ok: 0"; this reply is both at once.
6. Repeat with `{"update": "keyed", "updates": ["not-a-document", {"q": {}, "u": {"$set": {"tenant": "x"}}}], "ordered": true}` for the same mixed reply on the update path (commands.rs:241-243).
