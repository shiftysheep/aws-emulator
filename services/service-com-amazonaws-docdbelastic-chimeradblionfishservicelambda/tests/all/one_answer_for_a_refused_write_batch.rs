// SPDX-License-Identifier: CC0-1.0

//! What a write of a SHARDED collection is answered when the shared command layer refuses the
//! whole command, and what the shard-key screening may add to such a reply.
//!
//! RULE: a refusal of ONE entry of a write command is reported in the `writeErrors` array of a
//! reply that is otherwise a success (`ok: 1`), because the command was served and this much of
//! it did not go in; a command that could not be run at all is answered `ok: 0`, and nothing of
//! it went in — including every entry nothing screened — so a reply is one or the other and never
//! both. A reply the command layer refused the whole command with is therefore what the client
//! reads, exactly as that layer worded it: a sharded collection answers such a command as a
//! collection nobody sharded does.
//!
//! The rows span what the rule generalises over: the command (`insert`, `update`), what makes the
//! layer refuse the whole command (an entry it will not read as an entry at all — a string, a
//! number, a boolean, null, an array — and a statement member it will not take as a document),
//! where in the batch that entry sits, whether the batch is ordered, and whether the collection is
//! sharded.
//!
//! Every assertion goes over a real socket the core opened for the cluster, dialled at the address
//! the control plane published; nothing reaches into the service's state.

use ::bson::{doc, Bson, Document};

use crate::cluster_mongo_data_plane::{
    errmsg, first_batch, member, ok, write_errors, Emulator, Session, ADMIN_PASSWORD, ADMIN_USER,
    SCRAM_SHA_1,
};

/// The database the suite's collections live in.
const DATABASE: &str = "shop";

/// The collection the suite shards, and the field it is sharded on.
const SHARDED: &str = "keyed";
const SHARD_KEY: &str = "tenant";

/// A collection of the same cluster nobody sharded, which every command is also sent to: what it
/// is answered is what a sharded collection has to be answered for a command the shared layer
/// refuses in whole.
const UNSHARDED: &str = "carts";

/// The tenant the document each collection is set up with carries at its shard key.
const TENANT: &str = "acme";

/// The code a command the endpoint could not read as the command it names is refused with, and
/// the name the engine publishes for it.
const FAILED_TO_PARSE: i32 = 9;
const FAILED_TO_PARSE_NAME: &str = "FailedToParse";

/// The code the shard-key screening refuses ONE entry with: a document carrying no value at the
/// shard key for an `insert`, and a statement that would move a stored document between shards
/// outside a write the cluster can replay for an `update`.
const NO_SHARD_KEY: i32 = 61;
const SHARD_KEY_MOVE: i32 = 20;

/// A cluster with `shop.keyed` sharded on `tenant`, one document in it and one in the unsharded
/// `shop.carts`, and an authenticated session on its endpoint.
async fn cluster_with_a_sharded_collection(emulator: &Emulator, case: &str, name: &str) -> Session {
    let created = emulator
        .create_cluster(case, name, ADMIN_USER, ADMIN_PASSWORD)
        .await;
    let endpoint = member(case, &created, "clusterEndpoint");
    let mut session = Session::open(emulator, case, &endpoint).await;
    session
        .authenticate(case, SCRAM_SHA_1, ADMIN_USER, ADMIN_PASSWORD)
        .await;
    let sharded = session
        .command(
            case,
            "admin",
            doc! {
                "shardCollection": format!("{DATABASE}.{SHARDED}"),
                "key": { SHARD_KEY: "hashed" },
            },
        )
        .await;
    assert_eq!(
        ok(&sharded),
        1.0,
        "case {case}: the collection under test must be sharded, got {sharded:?}"
    );
    for collection in [SHARDED, UNSHARDED] {
        let stored = session
            .command(
                case,
                DATABASE,
                doc! {
                    "insert": collection,
                    "documents": [ doc! { SHARD_KEY: TENANT, "total": 1_i32 } ],
                },
            )
            .await;
        assert_eq!(
            stored.get_i32("n").ok(),
            Some(1),
            "case {case}: the document of {collection} must be stored, got {stored:?}"
        );
    }
    session
}

/// The entry a sharded collection's shard-key screening refuses, per command: a document carrying
/// no value at the shard key for an `insert`, and a statement that would leave a stored document's
/// shard key with another value for an `update` sent outside a write the cluster can replay.
fn screened_out(command: &str) -> Bson {
    match command {
        "insert" => Bson::Document(doc! { "total": 2_i32 }),
        _ => Bson::Document(doc! {
            "q": doc! { SHARD_KEY: TENANT },
            "u": doc! { "$set": { SHARD_KEY: "globex" } },
        }),
    }
}

/// The code the screening refuses that entry with.
fn screened_out_code(command: &str) -> i32 {
    match command {
        "insert" => NO_SHARD_KEY,
        _ => SHARD_KEY_MOVE,
    }
}

/// The member a command carries its entries in.
fn entries_member(command: &str) -> &'static str {
    match command {
        "insert" => "documents",
        _ => "updates",
    }
}

/// One write command over `collection`: a batch of two entries, the one the shared command layer
/// refuses the whole command for placed first or last and the screened-out one beside it.
fn mixed_batch(
    command: &str,
    collection: &str,
    refused: &Bson,
    first: bool,
    ordered: bool,
) -> Document {
    let screened = screened_out(command);
    let entries = match first {
        true => vec![refused.clone(), screened],
        false => vec![screened, refused.clone()],
    };
    let mut sent = doc! { command: collection, "ordered": ordered };
    sent.insert(entries_member(command), Bson::Array(entries));
    sent
}

/// Assert that a reply is the shared command layer's refusal of the whole command, carrying the
/// sentence it words for it and no write error of any entry.
fn is_the_whole_commands_refusal(case: &str, collection: &str, reply: &Document, sentence: &str) {
    assert_eq!(
        ok(reply),
        0.0,
        "case {case}: expected {collection} to refuse the whole command, got {reply:?}"
    );
    assert_eq!(
        reply.get_i32("code").ok(),
        Some(FAILED_TO_PARSE),
        "case {case}: expected {collection} to answer the parse code {FAILED_TO_PARSE}, got \
         {reply:?}"
    );
    assert_eq!(
        reply.get_str("codeName").ok(),
        Some(FAILED_TO_PARSE_NAME),
        "case {case}: expected {collection} to answer the parse code name, got {reply:?}"
    );
    assert_eq!(
        errmsg(reply),
        sentence,
        "case {case}: expected {collection} to answer {sentence:?}, got {reply:?}"
    );
    assert_eq!(
        write_errors(reply),
        Vec::new(),
        "case {case}: expected {collection} to report no write error about a command it did not \
         run, got {reply:?}"
    );
}

/// The documents a collection holds, read back over the same session.
async fn documents_of(session: &mut Session, case: &str, collection: &str) -> Vec<Document> {
    let found = session
        .command(case, DATABASE, doc! { "find": collection })
        .await;
    first_batch(case, &found)
}

/// RULE: a batch carrying an entry the shared command layer will not read as an entry at all is
/// refused by that layer in whole, and that refusal is the reply the client reads — the same reply
/// an unsharded collection is given, with no shard-key write error beside it and nothing written.
#[::tokio::test(flavor = "multi_thread")]
async fn an_entry_that_is_no_document_is_answered_with_the_layers_refusal_alone() {
    let emulator = Emulator::new();
    let mut session =
        cluster_with_a_sharded_collection(&emulator, "no document", "no-document-elastic").await;
    // What a malformed batch carries where an entry belongs: the scalars and the array a client
    // sends instead of a document.
    let values: Vec<(&str, Bson)> = vec![
        ("a string", Bson::String("not-a-document".to_string())),
        ("a number", Bson::Int32(7)),
        ("a boolean", Bson::Boolean(true)),
        ("a null", Bson::Null),
        (
            "an array",
            Bson::Array(vec![Bson::Document(doc! { SHARD_KEY: TENANT })]),
        ),
    ];
    // Where the entry sits and whether the batch is ordered, for the batches the layer is handed
    // that entry in: an unordered batch hands on every entry the shard key admits, and an ordered
    // one hands on the entries before its first refused one.
    let batches: Vec<(&str, bool, bool)> = vec![
        ("first, ordered", true, true),
        ("first, unordered", true, false),
        ("last, unordered", false, false),
    ];
    for (command, sentence) in [
        ("insert", "every inserted value must be an object"),
        ("update", "every update statement must be an object"),
    ] {
        for (value_case, value) in &values {
            for (batch_case, first, ordered) in &batches {
                let case = format!("{command} with {value_case} {batch_case}");
                let mut answers: Vec<Document> = Vec::new();
                for collection in [SHARDED, UNSHARDED] {
                    let sent = mixed_batch(command, collection, value, *first, *ordered);
                    let reply = session.command(&case, DATABASE, sent).await;
                    is_the_whole_commands_refusal(&case, collection, &reply, sentence);
                    answers.push(reply);
                }
                let sharded = &answers[0];
                let unsharded = &answers[1];
                assert_eq!(
                    sharded, unsharded,
                    "case {case}: expected the sharded collection to answer exactly as the \
                     unsharded one does, got {sharded:?} and {unsharded:?}"
                );
            }
        }
    }
    // An ORDERED batch whose FIRST entry the shard key refuses stops there, so the entry after it
    // is neither carried out nor read: the command ran, which is what its reply says, and the one
    // refused entry is reported as that entry's write error.
    for command in ["insert", "update"] {
        for (value_case, value) in &values {
            let case = format!("{command} with {value_case} after a refused entry, ordered");
            let sent = mixed_batch(command, SHARDED, value, false, true);
            let reply = session.command(&case, DATABASE, sent).await;
            assert_eq!(
                ok(&reply),
                1.0,
                "case {case}: expected the command to be served, got {reply:?}"
            );
            assert_eq!(
                write_errors(&reply),
                vec![(0, screened_out_code(command))],
                "case {case}: expected the write error of the one refused entry, got {reply:?}"
            );
        }
    }
    // Nothing of any of those commands went into the sharded collection, and nothing in it was
    // altered: it still holds the one document the setup stored, with the shard key and the total
    // it was stored with.
    let stored = documents_of(&mut session, "after the refusals", SHARDED).await;
    assert_eq!(
        stored.len(),
        1,
        "after the refusals: expected the sharded collection to hold the one document the setup \
         stored, got {stored:?}"
    );
    assert_eq!(
        stored[0].get_str(SHARD_KEY).ok(),
        Some(TENANT),
        "after the refusals: expected the stored document to keep its shard key, got {stored:?}"
    );
    assert_eq!(
        stored[0].get_i32("total").ok(),
        Some(1),
        "after the refusals: expected the stored document to be untouched, got {stored:?}"
    );
}

/// RULE: the same holds for a batch whose entries ARE documents and which the shared command layer
/// refuses only once it runs what it was handed — a statement member it will not take as a
/// document: the reply the client reads is that layer's refusal of the whole command, never that
/// refusal decorated with a screened entry's write error.
#[::tokio::test(flavor = "multi_thread")]
async fn a_refusal_of_the_narrowed_batch_is_answered_without_write_errors() {
    let emulator = Emulator::new();
    let mut session =
        cluster_with_a_sharded_collection(&emulator, "narrowed", "narrowed-elastic").await;
    // A statement the screening admits — its `u` is no document, which is the whole command's
    // refusal and not this statement's — beside a statement the shard key refuses. The screening
    // narrows the batch to the admitted statement, and running that is what refuses the command.
    let admitted = Bson::Document(doc! {
        "q": doc! { SHARD_KEY: TENANT },
        "u": Bson::String("$set".to_string()),
    });
    let rows: Vec<(&str, bool, bool)> = vec![
        ("the admitted statement first, ordered", true, true),
        ("the admitted statement first, unordered", true, false),
        ("the admitted statement last, unordered", false, false),
    ];
    for (case, first, ordered) in rows {
        let mut answers: Vec<Document> = Vec::new();
        for collection in [SHARDED, UNSHARDED] {
            let sent = mixed_batch("update", collection, &admitted, first, ordered);
            let reply = session.command(case, DATABASE, sent).await;
            is_the_whole_commands_refusal(case, collection, &reply, "u must be an object");
            answers.push(reply);
        }
        let sharded = &answers[0];
        let unsharded = &answers[1];
        assert_eq!(
            sharded, unsharded,
            "case {case}: expected the sharded collection to answer exactly as the unsharded one \
             does, got {sharded:?} and {unsharded:?}"
        );
        // The command was not run, so neither the admitted statement nor the screened one altered
        // the sharded collection's document.
        let stored = documents_of(&mut session, case, SHARDED).await;
        assert_eq!(
            stored.len(),
            1,
            "case {case}: expected the sharded collection to hold the one document the setup \
             stored, got {stored:?}"
        );
        assert_eq!(
            stored[0].get_str(SHARD_KEY).ok(),
            Some(TENANT),
            "case {case}: expected the stored document to keep its shard key, got {stored:?}"
        );
    }
}
