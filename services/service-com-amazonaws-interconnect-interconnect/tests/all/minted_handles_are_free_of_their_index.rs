// SPDX-License-Identifier: CC0-1.0

//! Every handle this service MINTS is free of the index it keys, so one handle never
//! stops naming the resource it was issued for.
//!
//! The RULE under test: a server-owned value this service draws from randomness and
//! then uses as the KEY of a store map is drawn against that map — a candidate the map
//! already holds is re-rolled, bounded, and a store that yields none is answered with a
//! server fault rather than an insert that replaces an entry. The three values that are
//! such keys here are a connection's `ConnectionId`, the partner-portal `ActivationKey`
//! the proposal index is keyed by, and a search's `SearchIdentifier`.
//!
//! What an overwrite would cost is what the observable half of this suite checks: the
//! activation-key index is the ONLY handle a proposal is reached through, so an entry
//! replaced by a later create would leave the earlier connection's proposal reachable by
//! nothing, and that key describing — and accepting for — the wrong connection. So after
//! every create, every key minted before it is re-read and must still name ITS own
//! connection, and the index must hold exactly one entry per stored connection.
//!
//! Checked over a TABLE whose rows differ in the Region the request is signed for, the
//! environment and the bandwidth the connection is placed on, and the provider kind
//! those imply — and the search half over rows differing in the Region and the address
//! searched. The collision itself, which randomness of these widths does not present in
//! a test, is covered where the rule lives: `state::id_allocation`'s own unit tests
//! script a mint that draws a value the index already holds.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};

use service_com_amazonaws_interconnect_interconnect::state::service_state;

use crate::emulator::{create_request, text, Emulator};

/// The Regions the rows sign for, so the rule is checked across the Region a record
/// belongs to as well as across the environments of one catalog.
const REGIONS: [&str; 2] = ["us-east-1", "eu-west-1"];

/// How many placements of each Region's catalog the table uses: enough rows that each
/// create runs against a store already holding several records, while the suite stays
/// quick.
const PLACEMENTS_PER_REGION: usize = 4;

/// One row of the connection table: where the connection is placed, and the Region the
/// create is signed for.
#[derive(Debug, Clone)]
struct Row {
    region: &'static str,
    placement: (String, String),
}

/// What a create minted: the handles both of this suite's halves follow.
#[derive(Debug, Clone)]
struct Minted {
    row: Row,
    connection_id: String,
    activation_key: String,
}

/// The table: every Region's own catalog, capped at [`PLACEMENTS_PER_REGION`] rows per
/// Region, since an Environment belongs to the Region whose endpoint offers it.
async fn table(emulator: &Emulator) -> Vec<Row> {
    let mut rows = Vec::new();
    for region in REGIONS {
        for placement in crate::emulator::placements_in(emulator, region)
            .await
            .into_iter()
            .take(PLACEMENTS_PER_REGION)
        {
            rows.push(Row { region, placement });
        }
    }
    rows
}

/// `DescribeConnectionProposal` for one key in the Region its connection belongs to.
async fn describe(emulator: &Emulator, region: &str, activation_key: &str) -> (u16, Value) {
    emulator
        .ic_in(
            region,
            "DescribeConnectionProposal",
            json!({ "activationKey": activation_key }),
        )
        .await
}

/// Every key minted so far still names ITS own connection: the index entry resolves to
/// that connection id, and the proposal the key describes is the one that connection was
/// created from.
async fn assert_each_key_names_its_own_connection(
    emulator: &Emulator,
    engine: &engine::InMemoryEngine,
    minted: &[Minted],
    case: &str,
) {
    for entry in minted {
        {
            let state =
                service_state(engine).expect("the Interconnect store is mounted on this engine");
            let store = state.lock();
            let named = store.activation_keys.get(&entry.activation_key);
            assert_eq!(
                named.map(String::as_str),
                Some(entry.connection_id.as_str()),
                "case {case:?}: expected the index entry of {}'s key to name it, it names {named:?}",
                entry.connection_id
            );
        }

        let (status, body) = describe(emulator, entry.row.region, &entry.activation_key).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {}'s key to still describe a proposal, got {status} with {body:?}",
            entry.connection_id
        );
        assert_eq!(
            text(&body, "environmentId"),
            entry.row.placement.0,
            "case {case:?}: expected {}'s own environmentId, got {:?}",
            entry.connection_id,
            text(&body, "environmentId")
        );
        assert_eq!(
            text(&body, "bandwidth"),
            entry.row.placement.1,
            "case {case:?}: expected {}'s own bandwidth, got {:?}",
            entry.connection_id,
            text(&body, "bandwidth")
        );
    }
}

/// The index holds exactly one entry per stored connection, each naming the connection
/// whose record carries that very key — the invariant an overwriting insert breaks in
/// the one direction the store's repair pass cannot mend.
fn assert_index_is_one_to_one(engine: &engine::InMemoryEngine, case: &str) {
    let state = service_state(engine).expect("the Interconnect store is mounted on this engine");
    let store = state.lock();
    assert_eq!(
        store.activation_keys.len(),
        store.connections.len(),
        "case {case:?}: expected one index entry per stored connection, got {} for {}",
        store.activation_keys.len(),
        store.connections.len()
    );
    for (key, connection_id) in &store.activation_keys {
        let stored = store
            .connections
            .get(connection_id)
            .unwrap_or_else(|| panic!("case {case:?}: the entry names a stored connection"));
        assert_eq!(
            &stored.connection.activation_key, key,
            "case {case:?}: expected the entry to name the connection carrying that key, {} carries {:?}",
            connection_id, stored.connection.activation_key
        );
    }
}

/// Every `CreateConnection` mints handles no store map already holds: a distinct
/// `ConnectionId` and a distinct `ActivationKey`, and every key minted earlier still
/// names its own connection after each later create.
#[tokio::test]
async fn every_created_connection_mints_handles_free_of_the_indexes_they_key() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let emulator = Emulator::on_engine(Arc::clone(&engine));
    let rows = table(&emulator).await;
    assert!(
        rows.len() >= REGIONS.len() * 2,
        "the table must span both Regions and several placements, got {} rows",
        rows.len()
    );

    let mut minted: Vec<Minted> = Vec::new();
    let mut ids: BTreeMap<String, String> = BTreeMap::new();
    let mut keys: BTreeMap<String, String> = BTreeMap::new();

    for (seed, row) in rows.iter().enumerate() {
        let request = create_request(&emulator, row.region, &row.placement, seed, None, None).await;
        let created = emulator
            .ic_ok_in(row.region, "CreateConnection", request)
            .await;
        let connection = created["connection"].clone();
        let connection_id = text(&connection, "id");
        let activation_key = text(&connection, "activationKey");
        let case = format!(
            "{} / {} in {}",
            row.placement.0, row.placement.1, row.region
        );

        let clash = ids.insert(connection_id.clone(), case.clone());
        assert!(
            clash.is_none(),
            "case {case:?}: expected a ConnectionId no stored connection holds, {connection_id} was already minted for {clash:?}"
        );
        let clash = keys.insert(activation_key.clone(), case.clone());
        assert!(
            clash.is_none(),
            "case {case:?}: expected an ActivationKey the proposal index does not hold, it repeats the one minted for {clash:?}"
        );

        minted.push(Minted {
            row: row.clone(),
            connection_id,
            activation_key,
        });

        // The whole point: this create must not have taken any earlier connection's
        // handle away from it.
        assert_each_key_names_its_own_connection(&emulator, &engine, &minted, &case).await;
        assert_index_is_one_to_one(&engine, &case);
    }
}

/// The third minted store key, drawn by the same rule through the same allocator: a
/// search's `SearchIdentifier`, which keys the search records a later read resolves
/// through, so no start ever takes an earlier search's identifier away from it.
#[tokio::test]
async fn every_started_search_mints_an_identifier_free_of_the_search_store() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let emulator = Emulator::on_engine(Arc::clone(&engine));

    // Rows differ in the Region the search belongs to and in the address searched.
    let addresses: [(&str, &str, &str); 3] = [
        ("2121 Cooperative Way", "Ashburn", "US"),
        ("60 Hudson Street", "New York", "US"),
        ("1 Great Cumberland Place", "London", "GB"),
    ];

    let mut started: Vec<(String, &str)> = Vec::new();
    for region in REGIONS {
        for (street, locality, country) in addresses {
            let answer = emulator
                .ic_ok_in(
                    region,
                    "StartPartnerAvailabilitySearch",
                    json!({
                        "address": {
                            "street": street,
                            "locality": locality,
                            "region": "VA",
                            "postalCode": "20147",
                            "country": country,
                        }
                    }),
                )
                .await;
            let id = text(&answer, "id");
            let case = format!("{street} in {region}");
            assert!(
                started.iter().all(|(seen, _)| seen != &id),
                "case {case:?}: expected a SearchIdentifier the store does not hold, got the repeat {id:?}"
            );
            started.push((id, region));

            // Every identifier minted so far still names its own search.
            for (id, region) in &started {
                let (status, body) = emulator
                    .ic_in(
                        region,
                        "GetPartnerAvailabilitySearch",
                        json!({ "searchIdentifier": id }),
                    )
                    .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected {id} to still name its own search, got {status} with {body:?}"
                );
            }
        }
    }

    let state = service_state(&*engine).expect("the Interconnect store is mounted on this engine");
    let store = state.lock();
    assert_eq!(
        store.searches.len(),
        started.len(),
        "case \"the whole table\": expected one stored search per start, got {} for {}",
        store.searches.len(),
        started.len()
    );
}
