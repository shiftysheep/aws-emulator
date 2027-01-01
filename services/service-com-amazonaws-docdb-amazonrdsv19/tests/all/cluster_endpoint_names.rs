// SPDX-License-Identifier: CC0-1.0

//! The NAMES a cluster publishes for its two endpoints: `DBCluster$Endpoint` and
//! `DBCluster$ReaderEndpoint`, on every operation that answers a cluster record.
//!
//! THE RULE: each of a cluster's two endpoint members carries exactly one port-free HOST naming
//! the path it fronts — the write path's and the read-only one's — minted from the cluster's own
//! `DBClusterIdentifier` with the label that names the path (`cluster-` / `cluster-ro-`) and one
//! suffix both names share, so the two are told apart by that label and by nothing else. The
//! engine port is published once, in `DBCluster$Port`, which a client completes BOTH names with;
//! neither member carries a port of its own, because the model gives neither one
//! (`smithy_query(query="shape",shape="DBCluster")`: `Endpoint`, `ReaderEndpoint` and the single
//! `Port`, beside the sibling `Endpoint` structure that spells the split out as `Address` and
//! `Port`).
//!
//! The names are written under the zone this emulator announces its own names in, never Amazon
//! DocumentDB's own, and each is recorded as an address this emulator answers that path at — so a
//! client that reads a name out of the control plane and dials it with the published `Port`
//! reaches the path it asked for. A RENAME moves both names, because the identifier is the first
//! label of each.
//!
//! The tables below span what the rule generalises over: the shape of the identifier the names
//! are minted from, whether the create asked for a port, whether the endpoints are encrypted, and
//! which operation the pair is read back through — the create that mints the cluster, the
//! describe, the modify that moves the port, and the DELETE, whose answer is the last record a
//! client sees for the cluster.

use ::bson::doc;
use ::service_common::data_plane_addressing::{
    addressed_port, host_port_authority, names_the_loopback_interface,
};
use ::service_common::dialable_data_planes::DialablePlanes;

use crate::cluster_endpoint_own_address::session_on;
use crate::cluster_lifecycle::{
    let_the_clock_catch_up, text, ClusterUnderTest, Docdb, SERVED_BY, SERVICE_DNS_SUFFIX,
};
use crate::instance_data_plane::ok;

/// The label a cluster's WRITE path carries in its published name, and the READ-ONLY path's, as
/// AWS publishes them (`<identifier>.cluster-<label>` / `<identifier>.cluster-ro-<label>`).
const WRITER_LABEL: &str = ".cluster-";
const READER_LABEL: &str = ".cluster-ro-";

/// The port the modify below moves every cluster under test to, so the published `Port` of each
/// is read back as the one the control plane was last told to publish.
const MOVED_PORT: &str = "28517";

/// One cluster the table drives.
struct Row {
    /// What a failing assertion names.
    case: &'static str,
    /// The `DBClusterIdentifier` the create carries; the names are minted from it, lowercased.
    identifier: &'static str,
    /// The identifier as the service stores it, which is what the names' first label is.
    stored: &'static str,
    /// `Port`, where the create names one; `None` takes the engine's default.
    port: Option<&'static str>,
    /// Whether the cluster's parameter group turns `tls` off.
    plaintext: bool,
}

/// Assert that `response` publishes the two names the cluster `identifier` mints — one per path,
/// port-free, differing in the path label alone — and answer `(writer, reader, port)`.
fn assert_minted_pair(
    case: &str,
    operation: &str,
    response: &str,
    identifier: &str,
) -> (String, String, String) {
    let writer = text(response, "Endpoint");
    let reader = text(response, "ReaderEndpoint");
    let port = text(response, "Port");
    for (member, value) in [("Endpoint", &writer), ("ReaderEndpoint", &reader)] {
        assert!(
            value.starts_with(&format!("{identifier}.")),
            "case {case:?} ({operation}): {member} is minted from the cluster's own identifier, \
             so {identifier:?} is its first label, got {value:?}"
        );
        assert!(
            !value.ends_with(SERVICE_DNS_SUFFIX),
            "case {case:?} ({operation}): {member} must name a host this emulator answers on, not \
             one in Amazon DocumentDB's own DNS zone, got {value:?}"
        );
        assert_eq!(
            addressed_port(Some(value)),
            None,
            "case {case:?} ({operation}): {member} is completed with the cluster's Port, so it \
             carries no port of its own, got {value:?}"
        );
        assert!(
            names_the_loopback_interface(value),
            "case {case:?} ({operation}): {member} must name the interface the core binds its \
             listeners on, got {value:?}"
        );
    }
    // The two names front the two paths, and the label that names the path is the only thing
    // between them: the writer's name with the read-only label in place of the write path's IS
    // the reader's.
    assert!(
        writer.contains(WRITER_LABEL) && !writer.contains(READER_LABEL),
        "case {case:?} ({operation}): Endpoint fronts the cluster's write path, so it carries \
         that path's label, got {writer:?}"
    );
    assert_eq!(
        reader,
        writer.replacen(WRITER_LABEL, READER_LABEL, 1),
        "case {case:?} ({operation}): the two names differ in the label naming the path and in \
         nothing else, got {writer:?} and {reader:?}"
    );
    // One suffix behind both labels, which is what makes them two names of ONE cluster.
    let suffix = |name: &str, label: &str| {
        name.split_once(label)
            .unwrap_or_else(|| panic!("case {case:?} ({operation}): {name:?} carries {label:?}"))
            .1
            .to_string()
    };
    assert_eq!(
        suffix(&writer, WRITER_LABEL),
        suffix(&reader, READER_LABEL),
        "case {case:?} ({operation}): both endpoint names of one cluster share one suffix, got \
         {writer:?} and {reader:?}"
    );
    (writer, reader, port)
}

/// What this emulator serves at the pair a client composes from a published name and the
/// cluster's `Port`, as the register of the planes it serves in process holds it.
fn served_at(docdb: &Docdb, host: &str, port: &str) -> Option<String> {
    let port: u16 = port
        .parse()
        .unwrap_or_else(|_| panic!("the published port must be a port, got {port:?}"));
    let planes = DialablePlanes::of(&**docdb.engine())
        .expect("the engine vends the register of served data planes");
    planes.served_by(&host_port_authority(host, port))
}

/// Assert the pair `response` publishes is minted from `identifier` AND that this emulator
/// answers the cluster at the address a client composes from each name and the published `Port`.
fn assert_published_and_served(
    docdb: &Docdb,
    case: &str,
    operation: &str,
    response: &str,
    identifier: &str,
) -> (String, String, String) {
    let (writer, reader, port) = assert_minted_pair(case, operation, response, identifier);
    for (member, value) in [("Endpoint", &writer), ("ReaderEndpoint", &reader)] {
        let served = served_at(docdb, value, &port);
        assert_eq!(
            served.as_deref(),
            Some(SERVED_BY),
            "case {case:?} ({operation}): the pair {value}:{port} published for {member} must be \
             an address this emulator answers the cluster at, got {served:?}"
        );
    }
    (writer, reader, port)
}

#[tokio::test]
async fn every_cluster_publishes_two_names_minted_from_its_identifier() {
    // RULE: both endpoint members are names minted from the cluster's identifier, differing in
    // the label of the path they front, over every operation that answers the cluster's record —
    // the create, the describe, the modify that moves the published port, and the delete, which
    // is the last record a client sees for the cluster.
    let docdb = Docdb::new();
    let rows = [
        Row {
            case: "a cluster created with nothing but its engine",
            identifier: "plain-names",
            stored: "plain-names",
            port: None,
            plaintext: false,
        },
        Row {
            case: "an identifier of one label, created mixed case",
            identifier: "Shortname",
            stored: "shortname",
            port: Some("28017"),
            plaintext: true,
        },
        Row {
            case: "a long, hyphenated identifier",
            identifier: "sim2real-probe-docdb-names-9c38e6b1",
            stored: "sim2real-probe-docdb-names-9c38e6b1",
            port: Some("27117"),
            plaintext: false,
        },
    ];
    for row in &rows {
        let cluster = ClusterUnderTest {
            case: row.case,
            identifier: row.identifier,
            port: row.port,
            master_user: None,
            plaintext: row.plaintext,
        };
        let created = cluster.create(&docdb).await;
        // The create MINTS the cluster, so the rule holds of its own answer.
        assert_published_and_served(&docdb, row.case, "CreateDBCluster", &created, row.stored);
        let_the_clock_catch_up();

        let described = docdb
            .ok(
                row.case,
                "DescribeDBClusters",
                &[("DBClusterIdentifier", row.identifier)],
            )
            .await;
        let (writer, reader, _) = assert_published_and_served(
            &docdb,
            row.case,
            "DescribeDBClusters",
            &described,
            row.stored,
        );
        assert_eq!(
            (text(&created, "Endpoint"), text(&created, "ReaderEndpoint")),
            (writer.clone(), reader.clone()),
            "case {:?}: the names are the cluster's, so every read reports the pair the create \
             published, got {described}",
            row.case
        );

        // Moving the one port both names are completed with leaves the NAMES alone: they are the
        // cluster's, not the port's.
        let modified = docdb
            .ok(
                row.case,
                "ModifyDBCluster",
                &[
                    ("DBClusterIdentifier", row.identifier),
                    ("Port", MOVED_PORT),
                    ("ApplyImmediately", "true"),
                ],
            )
            .await;
        let moved = assert_published_and_served(
            &docdb,
            row.case,
            "ModifyDBCluster",
            &modified,
            row.stored,
        );
        assert_eq!(
            moved,
            (writer.clone(), reader.clone(), MOVED_PORT.to_string()),
            "case {:?}: the published names do not move with the port, got {modified}",
            row.case
        );

        // The DELETE answers the record of the cluster it removed: the same two names, in the
        // same form, with the engine port still in `Port` alone.
        let deleted = docdb
            .ok(
                row.case,
                "DeleteDBCluster",
                &[
                    ("DBClusterIdentifier", row.identifier),
                    ("SkipFinalSnapshot", "true"),
                ],
            )
            .await;
        assert_eq!(
            assert_minted_pair(row.case, "DeleteDBCluster", &deleted, row.stored),
            (writer, reader, MOVED_PORT.to_string()),
            "case {:?}: the delete answers the record the cluster had, so it publishes that \
             cluster's two names and the port it published them with, got {deleted}",
            row.case
        );
    }
}

#[tokio::test]
async fn two_clusters_on_one_engine_port_are_each_reached_at_their_own_names() {
    // RULE: the published names are the CLUSTER's, minted from its identifier, so two clusters
    // configured with the SAME engine port publish four distinct hosts — and the pair a client was
    // handed for one cluster reaches THAT cluster's documents, not the other's.
    let case = "two clusters on one engine port";
    let docdb = Docdb::new();
    // The one port both clusters' endpoint members are completed with.
    let shared_port = "28717";
    let master = ("clusteradmin", "a-Secret-27");
    let mut published = Vec::new();
    for identifier in ["shared-port-one", "shared-port-two"] {
        let cluster = ClusterUnderTest {
            case,
            identifier,
            port: Some(shared_port),
            master_user: Some(master),
            plaintext: true,
        };
        let created = cluster.create(&docdb).await;
        cluster
            .create_member(&docdb, &cluster.member(1), &[])
            .await;
        let (writer, reader, port) =
            assert_published_and_served(&docdb, case, "CreateDBCluster", &created, identifier);
        published.push((identifier, writer, reader, port));
    }
    let_the_clock_catch_up();

    // Four distinct hosts for the two clusters' four paths, each still answered at the one port
    // both clusters publish.
    let hosts: ::std::collections::BTreeSet<&str> = published
        .iter()
        .flat_map(|(_, writer, reader, _)| [writer.as_str(), reader.as_str()])
        .collect();
    assert_eq!(
        hosts.len(),
        4,
        "case {case:?}: each path of each cluster is published under its own name, got {hosts:?}"
    );
    for (identifier, writer, reader, port) in &published {
        for (member, host) in [("Endpoint", writer), ("ReaderEndpoint", reader)] {
            let served = served_at(&docdb, host, port);
            assert_eq!(
                served.as_deref(),
                Some(SERVED_BY),
                "case {case:?}: {identifier}'s {member} must still be answered at {host}:{port} \
                 while another cluster publishes the same port, got {served:?}"
            );
        }
    }

    // And the pair handed out for one cluster leads to THAT cluster's documents: a write sent to
    // the first cluster's write path is found there and nowhere else.
    let (_, first_writer, _, first_port) = &published[0];
    let mut first = session_on(&docdb, case, first_writer, first_port).await;
    first.authenticate(case, master.0, master.1).await;
    let inserted = first
        .command(
            case,
            "shop",
            doc! { "insert": "orders", "documents": [{ "_id": 1_i32 }] },
        )
        .await;
    assert_eq!(
        (ok(&inserted), inserted.get_i32("n").ok()),
        (1.0, Some(1)),
        "case {case:?}: the first cluster's published pair must take the write, got {inserted:?}"
    );
    let (_, second_writer, _, second_port) = &published[1];
    let mut second = session_on(&docdb, case, second_writer, second_port).await;
    second.authenticate(case, master.0, master.1).await;
    let found = second
        .command(case, "shop", doc! { "find": "orders", "filter": {} })
        .await;
    let batch = found
        .get_document("cursor")
        .and_then(|cursor| cursor.get_array("firstBatch"))
        .unwrap_or_else(|_| panic!("case {case:?}: the read answers a cursor, got {found:?}"));
    assert!(
        batch.is_empty(),
        "case {case:?}: the second cluster's published pair leads to its OWN documents, so the \
         first cluster's write is not there, got {batch:?}"
    );
}

#[tokio::test]
async fn renaming_a_cluster_moves_both_of_its_published_names() {
    // RULE: the identifier is the first label of both names, so a rename moves the pair — and the
    // moved pair is what this emulator answers the cluster at, while the pair the cluster
    // published under its old name leads nowhere.
    let case = "a renamed cluster";
    let docdb = Docdb::new();
    let cluster = ClusterUnderTest {
        case,
        identifier: "names-before",
        port: Some("28617"),
        master_user: None,
        plaintext: true,
    };
    let created = cluster.create(&docdb).await;
    let (writer_before, reader_before, port) =
        assert_published_and_served(&docdb, case, "CreateDBCluster", &created, "names-before");
    let_the_clock_catch_up();

    let renamed = docdb
        .ok(
            case,
            "ModifyDBCluster",
            &[
                ("DBClusterIdentifier", "names-before"),
                ("NewDBClusterIdentifier", "Names-After"),
            ],
        )
        .await;
    let (writer_after, reader_after, port_after) =
        assert_published_and_served(&docdb, case, "ModifyDBCluster", &renamed, "names-after");
    assert_eq!(
        (writer_after.clone(), reader_after.clone(), port_after),
        (
            writer_before.replacen("names-before.", "names-after.", 1),
            reader_before.replacen("names-before.", "names-after.", 1),
            port.clone(),
        ),
        "case {case:?}: a rename moves the first label of both names and nothing else, got \
         {renamed}"
    );
    // The names the cluster published before the rename are no longer the cluster's, so nothing
    // answers at the pairs they composed.
    assert_eq!(
        (
            served_at(&docdb, &writer_before, &port),
            served_at(&docdb, &reader_before, &port),
        ),
        (None, None),
        "case {case:?}: the pairs published under the old name must be withdrawn with it"
    );

    // And the renamed cluster is still the one record every read reports.
    let described = docdb
        .ok(
            case,
            "DescribeDBClusters",
            &[("DBClusterIdentifier", "names-after")],
        )
        .await;
    assert_eq!(
        (
            text(&described, "Endpoint"),
            text(&described, "ReaderEndpoint")
        ),
        (writer_after, reader_after),
        "case {case:?}: the read path reports the names the rename moved, got {described}"
    );
}
