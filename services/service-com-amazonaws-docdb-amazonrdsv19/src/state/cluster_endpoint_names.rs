// SPDX-License-Identifier: CC0-1.0

//! The HOST NAMES a cluster publishes for its two ENDPOINTS, and nothing else.
//!
//! `DBCluster$Endpoint` is "the connection endpoint for the primary instance of the cluster" and
//! `DBCluster$ReaderEndpoint` the load-balanced reader endpoint, which "load balances connections
//! across the Amazon DocumentDB replicas"
//! (`smithy_query(query="shape",shape="DBCluster",model_path="services/service-com-amazonaws-docdb-amazonrdsv19/smithy-model/com-amazonaws-docdb-amazonrdsv19.json")`).
//! Two members, two PATHS of the one cluster — the one that takes writes and the read-only one —
//! so each carries a HOST that names its own path and a client handed both can tell them apart and
//! reach each. Neither carries a port: the cluster has ONE `Port` member, "the port that the
//! database engine is listening on", which a client completes BOTH published hosts with, and the
//! sibling `Endpoint` structure spells that split out explicitly (`Endpoint$Address` "the DNS
//! address of the instance" beside `Endpoint$Port`).
//!
//! So each name composed here is minted by the CLUSTER, from its own identifier and the labels its
//! endpoints share:
//!
//! * `<identifier>.cluster-<suffix>` for the write path, and
//! * `<identifier>.cluster-ro-<suffix>` for the read-only path,
//!
//! differing in that one label and in nothing else, as the pair AWS publishes does. Neither is read
//! off a member instance, so a cluster with no member at all publishes its own pair, and neither
//! carries a port.
//!
//! WHICH suffix the pair shares is the one thing that depends on where the cluster is answered. A
//! cluster this emulator serves no data plane for keeps the suffix of Amazon DocumentDB's own zone,
//! the name AWS publishes for it, there being no plane of this emulator's for such a name to lead a
//! client to. A cluster this emulator DOES answer is published under the zone this emulator
//! announces its own names in ([`served_endpoint_suffix`]) — the zone RFC 6761 reserves for the
//! loopback interface the core binds its listeners on, which a resolver answers with that
//! interface — so the two names still name the two paths while both lead a client to the machine
//! this emulator runs on, where the address each name composes with the published `Port` is
//! recorded as one that path's server answers at
//! (`super::cluster_data_plane::open_endpoint_data_plane`).

/// The label a cluster's WRITE path carries in front of the labels both of its endpoint names
/// share: `<identifier>.cluster-<suffix>`, the published form of "the connection endpoint for the
/// primary instance of the cluster".
pub const CLUSTER_WRITER_LABEL: &str = "cluster-";

/// The label the READ-ONLY path carries in the same position: `<identifier>.cluster-ro-<suffix>`,
/// the one discriminator between the two names a read/write-splitting client is handed.
pub const CLUSTER_READER_LABEL: &str = "cluster-ro-";

/// One cluster endpoint host name: the cluster's `identifier`, the `role` label of the path this
/// endpoint fronts ([`CLUSTER_WRITER_LABEL`] or [`CLUSTER_READER_LABEL`]) and the `suffix` both of
/// its endpoint names share.
///
/// A HOST and nothing else: no port, no scheme.
#[must_use]
pub fn cluster_endpoint_host(identifier: &str, role: &str, suffix: &str) -> String {
    format!("{identifier}.{role}{suffix}")
}

/// The suffix the endpoint names of a cluster this emulator SERVES share — the cluster's own
/// server-assigned label and its Region, written under the zone this emulator announces a name of
/// its own in — read off `aws_suffix`, the suffix those names carry in Amazon DocumentDB's own zone
/// (`<label>.<region>.docdb.amazonaws.com`), and `socket_host`, the interface the core reports the
/// cluster's listener bound on.
///
/// `None` for a listener bound on an interface this emulator announces no name of its own for: the
/// zone RFC 6761 reserves is the loopback interface's
/// ([`::service_common::data_plane_addressing::names_the_loopback_interface`]), so a name written
/// under it leads a client to the interface the core really bound, and an operator-chosen interface
/// outside it has no such name — such an endpoint publishes the address the core reports instead.
#[must_use]
pub fn served_endpoint_suffix(aws_suffix: &str, socket_host: &str) -> Option<String> {
    if !::service_common::data_plane_addressing::names_the_loopback_interface(socket_host) {
        return None;
    }
    let mut labels = aws_suffix.split('.');
    let label = labels.next().filter(|label| !label.is_empty())?;
    let region = labels.next().filter(|region| !region.is_empty())?;
    let zone = ::service_common::data_plane_addressing::announced_zone_of_authority(socket_host);
    Some(format!("{label}.{region}.{zone}"))
}

/// The HOST the control plane publishes for ONE endpoint of a cluster whose data plane this
/// emulator answers: the name minted for that endpoint's own path ([`cluster_endpoint_host`]) under
/// the zone this emulator announces ([`served_endpoint_suffix`]), and the address the core reports
/// the listener at where there is no such zone.
///
/// `aws_suffix` is the suffix the cluster's endpoint names carry in Amazon DocumentDB's own zone
/// and `socket_host` the interface the core bound the endpoint's listener on.
#[must_use]
pub fn published_cluster_host(
    identifier: &str,
    role: &str,
    aws_suffix: &str,
    socket_host: &str,
) -> String {
    match served_endpoint_suffix(aws_suffix, socket_host) {
        Some(suffix) => cluster_endpoint_host(identifier, role, &suffix),
        None => socket_host.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The suffix a cluster's endpoint names carry in Amazon DocumentDB's own zone, as
    /// `CreateDBCluster` mints it.
    const AWS_SUFFIX: &str = "abcdefghijkl.us-west-2.docdb.amazonaws.com";

    /// RULE: the two names composed for one cluster are derived from the cluster's own identifier,
    /// differ only in the label naming the path they front, share one suffix, and carry no port.
    ///
    /// The rows span what the composition generalises over: the identifier (short, long,
    /// hyphenated), the Region and the zone the names are written under.
    #[test]
    fn the_two_endpoint_names_differ_only_in_the_label_of_the_path_they_front() {
        let rows: &[(&str, &str, &str)] = &[
            (
                "a cluster named like the recorded one",
                "sim2real-probe-docdb-9c38e6b1",
                AWS_SUFFIX,
            ),
            ("a one-label identifier", "db", "mnopqrstuvwx.us-east-1.docdb.amazonaws.com"),
            (
                "a cluster served under the loopback zone",
                "emu-docdb",
                "yz0123456789.eu-central-1.localhost",
            ),
        ];
        for (case, identifier, suffix) in rows {
            let writer = cluster_endpoint_host(identifier, CLUSTER_WRITER_LABEL, suffix);
            let reader = cluster_endpoint_host(identifier, CLUSTER_READER_LABEL, suffix);
            assert_ne!(
                writer, reader,
                "case {case:?}: the two paths of one cluster are two names, got {writer:?} for both"
            );
            for (which, name, role) in [
                ("writer", &writer, CLUSTER_WRITER_LABEL),
                ("reader", &reader, CLUSTER_READER_LABEL),
            ] {
                let begins = format!("{identifier}.{role}");
                assert!(
                    name.starts_with(&begins),
                    "case {case:?}: the {which} endpoint must begin {begins:?}, got {name:?}"
                );
                assert!(
                    name.ends_with(&format!("{role}{suffix}")),
                    "case {case:?}: the {which} endpoint must end {role}{suffix}, got {name:?}"
                );
                assert_eq!(
                    ::service_common::data_plane_addressing::addressed_port(Some(name)),
                    None,
                    "case {case:?}: the {which} endpoint carries no port of its own, got {name:?}"
                );
            }
            // The one discriminator: the reader's name is the writer's with the read-only label in
            // place of the write path's.
            assert_eq!(
                writer.replacen(
                    &format!(".{CLUSTER_WRITER_LABEL}"),
                    &format!(".{CLUSTER_READER_LABEL}"),
                    1
                ),
                reader,
                "case {case:?}: the two names differ in the path label and in nothing else"
            );
        }
    }

    /// RULE: the suffix a SERVED cluster's endpoint names share keeps the cluster's own label and
    /// Region and is written under the zone this emulator announces for the interface the core
    /// bound the listener on; an interface it announces no name for publishes that interface's own
    /// address instead.
    ///
    /// The rows span the spellings the core reports a listener at: the loopback address literals of
    /// both families, the reserved loopback name, a name under it, and an interface outside it.
    #[test]
    fn a_served_cluster_publishes_its_name_under_the_zone_this_emulator_announces() {
        // (case, the host the core reports the socket at, the host published for the write path)
        let rows: &[(&str, &str, &str)] = &[
            (
                "the loopback address the core binds by default",
                "127.0.0.1",
                "emu-docdb.cluster-abcdefghijkl.us-west-2.localhost",
            ),
            (
                "another address of the loopback interface",
                "127.0.0.4",
                "emu-docdb.cluster-abcdefghijkl.us-west-2.localhost",
            ),
            (
                "the IPv6 loopback literal",
                "[::1]",
                "emu-docdb.cluster-abcdefghijkl.us-west-2.localhost",
            ),
            (
                "the name RFC 6761 reserves for that interface",
                "localhost",
                "emu-docdb.cluster-abcdefghijkl.us-west-2.localhost",
            ),
            (
                "a name under the reserved zone",
                "dev.localhost",
                "emu-docdb.cluster-abcdefghijkl.us-west-2.dev.localhost",
            ),
            (
                "an interface this emulator announces no name for",
                "10.0.1.7",
                "10.0.1.7",
            ),
        ];
        for (case, socket_host, expected) in rows {
            let published =
                published_cluster_host("emu-docdb", CLUSTER_WRITER_LABEL, AWS_SUFFIX, socket_host);
            assert_eq!(
                &published, expected,
                "case {case:?}: expected {expected:?} for a socket at {socket_host:?}, got \
                 {published:?}"
            );
            // Whatever it is published as, it is a HOST: the cluster's one `Port` member is the
            // only port in the record.
            assert_eq!(
                ::service_common::data_plane_addressing::addressed_port(Some(&published)),
                None,
                "case {case:?}: the published host carries no port, got {published:?}"
            );
            // And it leads a client to the interface the core really bound.
            assert_eq!(
                ::service_common::data_plane_addressing::names_the_loopback_interface(&published),
                ::service_common::data_plane_addressing::names_the_loopback_interface(socket_host),
                "case {case:?}: the published host must name the interface the socket is bound on, \
                 got {published:?} for {socket_host:?}"
            );
        }
    }

    /// A suffix with no Region label behind the cluster's own is no suffix to write a zone over,
    /// which is the position a name is in before a cluster minted one.
    #[test]
    fn a_suffix_without_the_clusters_labels_mints_no_served_name() {
        for (case, suffix) in [
            ("no suffix at all", ""),
            ("one label only", "abcdefghijkl"),
            ("an empty region label", "abcdefghijkl."),
        ] {
            let minted = served_endpoint_suffix(suffix, "127.0.0.1");
            assert_eq!(
                minted, None,
                "case {case:?}: expected no minted suffix for {suffix:?}, got {minted:?}"
            );
        }
    }
}
