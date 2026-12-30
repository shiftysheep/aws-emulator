// SPDX-License-Identifier: CC0-1.0

//! The ONE pass this store settles its clock-owed changes in runs under EVERY lock a
//! handler takes on it.
//!
//! The rule under test: **a store whose records change with the clock settles every
//! change the clock has already made due before any handler reads or writes it, so a
//! handler cannot observe an unsettled record — and the handlers that do so are not a
//! census each call site keeps, but every handler that takes the lock, because taking
//! the lock and settling the clock are ONE step (`state::settled_store`).**
//!
//! Two halves, because the rule has a structural side and an observable one:
//!
//! * the crate's own operation modules are read, and each one that reaches this
//!   service's store is required to take its lock through that one accessor and
//!   through nothing else — so an operation added later cannot quietly take the lock
//!   without settling the clock, and one that reaches no record of this store takes no
//!   lock at all;
//! * every operation of that census is then DRIVEN over the wire with a record whose
//!   retention the store already holds as elapsed, and the record has to be gone from
//!   the store when the call returns — including for the operations whose own answer
//!   reads no stored record, which is exactly where a skipped pass would hide.
//!
//! The rows differ along what the rule generalises over: the operation, which is what
//! decides whether the pass runs, and with it the kind of call (a create, a read, a
//! mutation, a listing, a tag write, a search) and whether the call's own answer reads
//! any record of this store at all.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use serde_json::{json, Value};

use service_com_amazonaws_interconnect_interconnect::state::service_state;

use crate::emulator::{create_request, placements, text, Emulator, DEFAULT_SIGNING_REGION};

/// Where this crate's operation modules live, relative to the crate root: ONE file per
/// operation, which is what makes the census below the whole of this service's surface.
const OPS_DIR: &str = "src/ops";

/// The accessor every handler that reaches this store takes its lock through, and the
/// two spellings that would mean a handler took it any other way.
const SETTLED_ACCESSOR: &str = "settled_store(";
const RAW_LOCK: &str = ".lock()";
const THE_PASS: &str = "materialise_due_transitions";

/// How a handler reaches this service's store at all.
const STORE_HANDLE: &str = "service_state(";

/// One operation module of this crate: the operation it serves, and its source with the
/// comment lines taken out — a sentence ABOUT the lock is not a lock.
struct OperationModule {
    /// The operation the module serves, as the wire names it.
    operation: String,
    /// The module's code, comments removed.
    code: String,
}

impl OperationModule {
    /// Whether this handler reaches this service's own store.
    fn reaches_the_store(&self) -> bool {
        self.code.contains(STORE_HANDLE)
    }
}

/// `list_partner_availability_searches` -> `ListPartnerAvailabilitySearches`: the
/// operation a module file name names, by the one convention this crate lays its
/// handlers out under (`src/ops/<snake_op>.rs`).
fn operation_of(module: &str) -> String {
    module
        .split('_')
        .map(|word| {
            let mut characters = word.chars();
            match characters.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + characters.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

/// `source` with every comment line dropped, so what is asserted below is what the
/// handler DOES rather than what its prose says it does.
fn code_of(source: &str) -> String {
    source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Every operation module this crate ships, read out of the crate's own source rather
/// than from a list kept in a test, so a handler added later is judged by the rule
/// below instead of being left out of it.
fn operation_modules() -> Vec<OperationModule> {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join(OPS_DIR);
    let entries = std::fs::read_dir(&directory).unwrap_or_else(|error| {
        panic!("case \"the ops directory\": expected {directory:?} to be readable, got {error}")
    });
    let mut modules = Vec::new();
    for entry in entries {
        let path = entry
            .unwrap_or_else(|error| {
                panic!("case \"the ops directory\": expected every entry to be readable, got {error}")
            })
            .path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("rs") {
            continue;
        }
        let stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or_default()
            .to_string();
        // The module root declares the handlers; it serves no operation of its own.
        if stem == "mod" {
            continue;
        }
        let source = std::fs::read_to_string(&path).unwrap_or_else(|error| {
            panic!("case {stem:?}: expected {path:?} to be readable, got {error}")
        });
        modules.push(OperationModule {
            operation: operation_of(&stem),
            code: code_of(&source),
        });
    }
    modules.sort_by(|left, right| left.operation.cmp(&right.operation));
    modules
}

/// The operations whose handler reaches this service's store — the set the rule is
/// about, and the set the wire table below has to drive in full.
fn store_reaching_operations() -> BTreeSet<String> {
    operation_modules()
        .into_iter()
        .filter(OperationModule::reaches_the_store)
        .map(|module| module.operation)
        .collect()
}

/// RULE: taking this store's lock and settling the clock are one step, so every handler
/// that reaches the store goes through the one accessor that does both, and no handler
/// takes the lock or runs the pass itself. A handler that reaches no record of this
/// store takes no lock at all, so the census is decided by the code rather than stated
/// in prose beside it.
#[test]
fn every_handler_that_reaches_the_store_takes_its_lock_through_the_settled_accessor() {
    let modules = operation_modules();
    assert!(
        modules.len() > 1,
        "case \"the ops directory\": expected this crate to ship an operation module per \
         operation, got {}",
        modules.len()
    );

    let mut reaching = 0_usize;
    for module in &modules {
        let case = &module.operation;
        assert!(
            !module.code.contains(RAW_LOCK),
            "case {case:?}: expected this handler to take no raw {RAW_LOCK} on the store, so the \
             clock cannot be settled by some call sites and skipped by others"
        );
        assert!(
            !module.code.contains(THE_PASS),
            "case {case:?}: expected this handler not to run {THE_PASS} itself — the accessor that \
             hands it the guard runs it"
        );
        if module.reaches_the_store() {
            reaching += 1;
            assert!(
                module.code.contains(SETTLED_ACCESSOR),
                "case {case:?}: expected a handler that reaches the store to take its lock through \
                 {SETTLED_ACCESSOR}, found no call to it"
            );
        } else {
            assert!(
                !module.code.contains(SETTLED_ACCESSOR),
                "case {case:?}: expected a handler that reaches no record of this store to take no \
                 lock on it, found a call to {SETTLED_ACCESSOR}"
            );
        }
    }

    assert!(
        reaching > 1,
        "case \"the census\": expected most of this service's operations to reach its store, got \
         {reaching} of {}",
        modules.len()
    );
}

/// What one row of the wire table has to hand: the placement a create is made on, the
/// attach point it is made onto, and the record staged for that row, whose retention the
/// store already holds as elapsed.
struct Row {
    /// The Environment a create of this row is placed on, and the bandwidth it asks for.
    placement: (String, String),
    /// A gateway of the account, which is what an attach point names.
    gateway: String,
    /// The staged record's `id`, `arn` and `activationKey` — the three handles this
    /// service's operations address a connection by.
    identifier: String,
    arn: String,
    activation_key: String,
    /// Which row this is, so no two rows send the same create.
    seed: usize,
}

/// The request `operation` is driven with: valid enough to reach the store, whatever it
/// then answers.
///
/// A row does not assert the answer — a refusal AFTER the pass is as good a witness as a
/// success — but it must reach the lock, so each body carries what the handler judges
/// before it gets there.
async fn request_for(emulator: &Emulator, operation: &str, row: &Row) -> Value {
    match operation {
        "CreateConnection" => {
            create_request(
                emulator,
                DEFAULT_SIGNING_REGION,
                &row.placement,
                row.seed,
                None,
                None,
            )
            .await
        }
        "GetConnection" => json!({ "identifier": row.identifier }),
        "UpdateConnection" => json!({ "identifier": row.identifier, "description": "settled" }),
        "DeleteConnection" => json!({ "identifier": row.identifier }),
        "ListConnections" => json!({}),
        "DescribeConnectionProposal" => json!({ "activationKey": row.activation_key }),
        "AcceptConnectionProposal" => json!({
            "activationKey": row.activation_key,
            "attachPoint": { "directConnectGateway": row.gateway },
        }),
        "TagResource" => json!({ "arn": row.arn, "tags": { "suite": "clock-pass" } }),
        "UntagResource" => json!({ "arn": row.arn, "tagKeys": ["suite"] }),
        "ListTagsForResource" => json!({ "arn": row.arn }),
        "ListAttachPoints" => json!({ "environmentId": row.placement.0 }),
        "ListEnvironments" => json!({}),
        "StartPartnerAvailabilitySearch" => json!({
            "address": {
                "street": "2121 Cooperative Way",
                "locality": "Ashburn",
                "region": "VA",
                "postalCode": "20147",
                "country": "US",
            },
        }),
        // A `SearchIdentifier` is a hyphenated v4 UUID, and one no search of this
        // endpoint holds is resolved only AFTER the pass has run.
        "GetPartnerAvailabilitySearch" => {
            json!({ "searchIdentifier": "8c4f1a2b-0000-4000-8000-0123456789ab" })
        }
        "ListPartnerAvailabilitySearches" => json!({}),
        other => panic!(
            "case {other:?}: this suite drives every operation that reaches the store and has no \
             request for this one — add one rather than leaving the rule unasserted for it"
        ),
    }
}

/// RULE, over the wire: whatever the call then goes on to answer, every operation that
/// reaches this store settles the changes the clock had already made due first — so a
/// record whose retention the store holds as elapsed has left the store by the time the
/// call returns, together with the index entries that name it, for every operation of
/// the census and not only for the ones that read a record of their own.
#[tokio::test]
async fn every_store_reaching_operation_settles_the_clock_before_it_answers() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let emulator = Emulator::on_engine(Arc::clone(&engine));
    let gateway = emulator.attach_point().await;
    let placements = placements(&emulator).await;
    let placement = placements
        .first()
        .unwrap_or_else(|| {
            panic!("case \"the catalog\": expected the called Region to offer a placement")
        })
        .clone();

    let census = store_reaching_operations();
    let mut driven: BTreeSet<String> = BTreeSet::new();

    for (seed, operation) in census.iter().enumerate() {
        // One record of this service's own, whose eviction the clock has ALREADY made
        // due: the store keeps the instant a record falls due, so bringing that instant
        // into the past is the same thing the wall clock does once the retention runs
        // out, and nothing here waits for it.
        let staged = emulator
            .create_connection(
                &placement.0,
                &placement.1,
                &gateway,
                &format!("clock pass row {seed}"),
            )
            .await;
        let row = Row {
            placement: placement.clone(),
            gateway: gateway.clone(),
            identifier: text(&staged, "id"),
            arn: text(&staged, "arn"),
            activation_key: text(&staged, "activationKey"),
            seed,
        };
        {
            let state =
                service_state(&*engine).expect("the Interconnect store is mounted on this engine");
            let mut store = state.lock();
            let stored = store
                .connections
                .get_mut(&row.identifier)
                .unwrap_or_else(|| panic!("case {operation:?}: expected the created record to be \
                                           in the store"));
            stored.evict_due = Some(Instant::now());
        }

        // Read back WITHOUT running the pass, so what the row measures afterwards is the
        // handler's doing and not this suite's: the record is still held going in.
        {
            let state =
                service_state(&*engine).expect("the Interconnect store is mounted on this engine");
            let store = state.lock();
            assert!(
                store.connections.contains_key(&row.identifier),
                "case {operation:?}: expected the staged record to be held before the call, so the \
                 drop below is the call's own"
            );
        }

        let request = request_for(&emulator, operation, &row).await;
        let (status, body) = emulator
            .ic_in(DEFAULT_SIGNING_REGION, operation, request)
            .await;

        let state =
            service_state(&*engine).expect("the Interconnect store is mounted on this engine");
        let store = state.lock();
        assert!(
            !store.connections.contains_key(&row.identifier),
            "case {operation:?}: expected the call to settle the retention the clock had already \
             made due and drop the record, the store still holds it (the call answered {status} \
             with {body:?})"
        );
        assert!(
            !store.activation_keys.contains_key(&row.activation_key),
            "case {operation:?}: expected the record's activation-key entry to leave the store with \
             it"
        );
        driven.insert(operation.clone());
    }

    assert_eq!(
        driven, census,
        "case \"the operation table\": expected every operation that reaches this store to be \
         driven, got {driven:?}"
    );
}
