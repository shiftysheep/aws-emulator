// SPDX-License-Identifier: CC0-1.0

//! The SOURCE NETWORK EXPORT a network-migration definition points the mapping at: the
//! object a caller staged in Amazon S3 for one of the definition's source configurations
//! (`SourceConfiguration$sourceS3Configuration`, "The S3 configuration for the source
//! data"), and the ONE reading of the network constructs a mapping run translates out of it.
//!
//! The mapping stage maps the source network a definition points it at, so WHAT it
//! translates is read from that export rather than from the definition's own fields: the
//! export describes the source environment's network, and a segment is named and described
//! by the construct it was translated from (`super::network_migration_mapper_segments`).
//!
//! A vSphere source environment is exported as the inventory report RVTools produces: a ZIP
//! archive holding one comma-separated file per inventory tab, the network tab among them
//! (`RVTools_tabvNetwork.csv`), whose rows are the virtual network adapters of the inventory
//! — one row per adapter, carrying the port group it is attached to (`Network`), the virtual
//! switch that port group is on (`Switch`) and the address the adapter holds (`IPv4
//! Address`). Source of those column names: that report's own heading row, matched the way
//! [`super::import_sheet`] matches an import file's headings — without regard to surrounding
//! whitespace or ASCII case — so a heading this reading does not know is carried by no
//! column rather than guessed at.
//!
//! What a network CONSTRUCT is, in that export, is settled here and nowhere else, so the
//! mapping's own work never looks at text:
//!
//! * one construct per virtual SWITCH the export describes, in the order the export first
//!   names it — a switch is what carries the port groups, the adapters and the addresses
//!   that migrate together, which is the grouping the model's `segmentType` describes ("A
//!   segment groups the network constructs (such as VPCs, subnets, and security groups) that
//!   are migrated together");
//! * named by the inventory PATH the switch is addressed by, which is its name behind the
//!   separator an inventory path is written with ([`CONSTRUCT_PATH_SEPARATOR`]);
//! * covering the smallest block that covers every address the export attaches to it
//!   ([`AddressSpan::block`]), in the form the model's `Cidr` admits
//!   (`smithy_query(query="shape",shape="Cidr")`: four dotted octets and a prefix length of
//!   16 to 28).
//!
//! An export no object store served, one that is no such report, and one that describes no
//! switch at all leave the run with nothing read: the segment is then named after the source
//! export OBJECT the definition points at, which is what the definition itself says about
//! that source network (`super::network_migration_mapper_segments`).
//!
//! The archive is read by the `zip` crate and its tab by the `csv` crate — the crates that
//! own those formats — rather than by a second hand-written scanner, exactly as
//! [`super::import_sheet`] reads an import file.

use std::collections::HashMap;
use std::net::Ipv4Addr;

use super::MappedNetworkConstruct;

/// The most bytes of a source network export a mapping run reads.
///
/// The emulator's own bound on a read of caller-staged bytes, the sibling of
/// [`super::MAX_IMPORT_SHEET_BYTES`]: an object larger than this is not buffered at all
/// (`service_common::s3_object_read::read_object` ranges the read), so one run's read is
/// bounded however large an object a caller stages.
pub const MAX_SOURCE_EXPORT_BYTES: usize = 1 << 20;

/// The most network constructs a mapping run reads out of ONE source network export.
///
/// The emulator's own bound on the records a single call can mint, the sibling of
/// [`super::MAX_IMPORT_SHEET_ROWS`] and the reason that one exists: every construct read
/// here becomes a stored segment record and an artifact object, so the count a run mints is
/// bounded by a constant rather than by the content of a caller-staged file. The figure is
/// the one the model bounds a page of these segments at
/// (`NetworkMigrationMapperSegmentsList`, @length 0..100, which is also what
/// `StartNetworkMigrationMappingUpdateSegments` bounds a caller's own segment list at), so a
/// run translates no more groupings than one answer carries. A tab naming further switches is
/// read up to that bound rather than refused: what it describes past it is no part of the
/// run.
pub const MAX_SOURCE_EXPORT_CONSTRUCTS: usize = 100;

/// The most source networks one mapping run reads an export of.
///
/// The model bounds a definition's `sourceConfigurations` at this many
/// (`smithy_query(query="operation",operation="CreateNetworkMigrationDefinition")` →
/// `sourceConfigurations`, @length 0..3), which the request boundary refuses past; stated here
/// so the reads one run makes, and with them the constructs it holds at once, are bounded by a
/// constant at the place that makes them.
pub const MAX_SOURCE_CONFIGURATIONS: usize = 3;

/// The inventory tab of a source export that describes the network: the file whose name
/// carries this label, in the report's own spelling (`RVTools_tabvNetwork.csv`), matched
/// without regard to ASCII case.
const NETWORK_TAB_LABEL: &str = "tabvnetwork";

/// The heading of the column that names the virtual SWITCH an adapter's port group is on.
const SWITCH_COLUMN: &str = "switch";

/// The heading of the column that carries the address an adapter holds.
const ADDRESS_COLUMN: &str = "ipv4 address";

/// The separator an inventory path is written with, which a construct's name is addressed
/// behind.
const CONSTRUCT_PATH_SEPARATOR: char = '/';

/// The shortest and the longest prefix length the model's `Cidr` admits
/// (`smithy_query(query="shape",shape="Cidr")`), which the block a construct covers is
/// bounded by: a block that would be wider than the shortest is reported at that length, and
/// one construct's single address is reported at the longest.
const SHORTEST_PREFIX: u32 = 16;
const LONGEST_PREFIX: u32 = 28;

/// Every network construct the source export `document` describes, in the order it describes
/// them — nothing for a document that is no such export, or that describes no construct.
#[must_use]
pub fn source_export_constructs(document: &[u8]) -> Vec<MappedNetworkConstruct> {
    let Some(tab) = network_tab(document) else {
        return Vec::new();
    };
    constructs_of_network_tab(&tab)
}

/// The network tab of `document`: the entry of the archive whose name carries
/// [`NETWORK_TAB_LABEL`], or the document itself for bytes that are no archive — a caller
/// that staged the tab alone staged the same rows.
fn network_tab(document: &[u8]) -> Option<Vec<u8>> {
    use ::std::io::Read as _;

    let Ok(mut archive) = ::zip::ZipArchive::new(::std::io::Cursor::new(document)) else {
        return (!document.is_empty()).then(|| document.to_vec());
    };
    let named = (0..archive.len()).find(|index| {
        archive.by_index_raw(*index).is_ok_and(|entry| {
            entry
                .name()
                .is_ok_and(|name| name.to_ascii_lowercase().contains(NETWORK_TAB_LABEL))
        })
    })?;
    let entry = archive.by_index(named).ok()?;
    let mut tab = Vec::new();
    // The entry's UNCOMPRESSED bytes are what this read grows by, which is not the size the
    // object store served: a small archive can hold a large entry, so the read is bounded by
    // the same [`MAX_SOURCE_EXPORT_BYTES`] the object read is ranged to, and an entry larger
    // than that is read up to it rather than buffered whole.
    let bound = u64::try_from(MAX_SOURCE_EXPORT_BYTES).unwrap_or(u64::MAX);
    entry.take(bound).read_to_end(&mut tab).ok()?;
    Some(tab)
}

/// The constructs the rows of the network tab `tab` describe: one per switch the rows name,
/// in the order the rows first name it, covering the addresses those rows hold.
fn constructs_of_network_tab(tab: &[u8]) -> Vec<MappedNetworkConstruct> {
    let mut reader = ::csv::ReaderBuilder::new()
        .flexible(true)
        .from_reader(tab);
    let Ok(headers) = reader.headers() else {
        return Vec::new();
    };
    let switch_at = column_at(headers, SWITCH_COLUMN);
    let address_at = column_at(headers, ADDRESS_COLUMN);
    let Some(switch_at) = switch_at else {
        return Vec::new();
    };
    // One entry per switch, in the order the rows first name it, with the span of the
    // addresses the rows attach to it folded in as they are read: no row's addresses are
    // kept, so the memory one tab grows is the bounded number of constructs and nothing per
    // row. The index is by name, so a row costs one hash lookup however many switches the
    // tab has named.
    let mut switches: Vec<(String, Option<AddressSpan>)> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for record in reader.records().flatten() {
        let Some(switch) = record.get(switch_at).map(str::trim).filter(|switch| {
            !switch.is_empty() && !switch.chars().any(char::is_control)
        }) else {
            continue;
        };
        let held = match at.get(switch) {
            Some(held) => *held,
            // The bound on the constructs one export describes: a switch past it is no part
            // of this run, and the rows of the ones within it are still read.
            None if switches.len() >= MAX_SOURCE_EXPORT_CONSTRUCTS => continue,
            None => {
                switches.push((switch.to_string(), None));
                at.insert(switch.to_string(), switches.len() - 1);
                switches.len() - 1
            }
        };
        let Some((_, span)) = switches.get_mut(held) else {
            continue;
        };
        if let Some(cell) = address_at.and_then(|at| record.get(at)) {
            for address in addresses_of(cell) {
                cover(span, address);
            }
        }
    }
    switches
        .into_iter()
        .map(|(switch, span)| MappedNetworkConstruct {
            name: format!("{CONSTRUCT_PATH_SEPARATOR}{switch}"),
            cidr: span.map(|span| span.block()),
        })
        .collect()
}

/// The span of the addresses one construct carries: the first address read for it, and how
/// many leading bits every address read for it AGREES on.
///
/// Folded in as the rows are read ([`cover`]) rather than kept as a list, so one construct
/// costs one span however many adapters the export attaches to it.
#[derive(Debug, Clone, Copy)]
struct AddressSpan {
    first: u32,
    agreed: u32,
}

impl AddressSpan {
    /// The smallest block that covers every address folded into this span, within the prefix
    /// lengths the model's `Cidr` admits ([`SHORTEST_PREFIX`], [`LONGEST_PREFIX`]).
    ///
    /// The prefix is as long as the addresses AGREE: every address of the construct is inside
    /// the block, and no shorter block than the one they share is claimed to be its.
    fn block(&self) -> String {
        let prefix = self.agreed.clamp(SHORTEST_PREFIX, LONGEST_PREFIX);
        let mask = u32::MAX
            .checked_shl(u32::BITS - prefix)
            .unwrap_or_default();
        format!("{}/{prefix}", Ipv4Addr::from(self.first & mask))
    }
}

/// Fold `address` into the span `span` covers.
fn cover(span: &mut Option<AddressSpan>, address: Ipv4Addr) {
    let address = u32::from(address);
    match span {
        None => {
            *span = Some(AddressSpan {
                first: address,
                agreed: u32::BITS,
            });
        }
        Some(span) => {
            let differing = span.first ^ address;
            if differing != 0 {
                span.agreed = span.agreed.min(differing.leading_zeros());
            }
        }
    }
}

/// Which column of `headers` carries `wanted`, matched without regard to surrounding
/// whitespace or ASCII case, or `None` for a tab that carries no such column.
fn column_at(headers: &::csv::StringRecord, wanted: &str) -> Option<usize> {
    headers
        .iter()
        .position(|heading| heading.trim().eq_ignore_ascii_case(wanted))
}

/// The addresses the cell `value` holds: a cell carries the addresses of one adapter, which
/// is more than one where the adapter holds more than one, written one after another.
fn addresses_of(value: &str) -> impl Iterator<Item = Ipv4Addr> + '_ {
    value
        .split(|character: char| character.is_whitespace() || character == ',' || character == ';')
        .filter_map(|token| token.trim().parse::<Ipv4Addr>().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One network tab, as the report writes it: the heading row of the columns this reading
    /// knows, in an order and beside columns of the report's own.
    fn network_tab_of(rows: &[(&str, &str, &str)]) -> String {
        let mut tab = String::from(
            "\"VM\",\"Powerstate\",\"NIC label\",\"Network\",\"Switch\",\"Mac Address\",\
             \"IPv4 Address\",\"Datacenter\"\n",
        );
        for (machine, switch, address) in rows {
            tab.push_str(&format!(
                "\"{machine}\",\"poweredOn\",\"Network adapter 1\",\"pg\",\"{switch}\",\
                 \"00:50:56:00:00:01\",\"{address}\",\"dc\"\n"
            ));
        }
        tab
    }

    /// RULE: a source export describes at most [`MAX_SOURCE_EXPORT_CONSTRUCTS`] constructs,
    /// however many switches its network tab names, and the ones within that bound are read
    /// in full.
    #[test]
    fn an_export_describes_no_more_constructs_than_the_bound() {
        // A tab naming twice as many switches as the bound admits, each with one adapter, so
        // what the bound cuts is visible beside what it keeps.
        let named = MAX_SOURCE_EXPORT_CONSTRUCTS * 2;
        let switches: Vec<String> = (0..named).map(|place| format!("dvs-{place}")).collect();
        let addresses: Vec<String> = (0..named)
            .map(|place| format!("10.{}.{}.1", place / 256, place % 256))
            .collect();
        let rows: Vec<(&str, &str, &str)> = (0..named)
            .map(|place| ("api", switches[place].as_str(), addresses[place].as_str()))
            .collect();
        let tab = network_tab_of(&rows);

        let constructs = source_export_constructs(tab.as_bytes());
        assert_eq!(
            constructs.len(),
            MAX_SOURCE_EXPORT_CONSTRUCTS,
            "a tab naming {named} switches must describe the {MAX_SOURCE_EXPORT_CONSTRUCTS} \
             constructs the bound admits, got {}",
            constructs.len()
        );
        let first = constructs.first().map(|construct| construct.name.clone());
        assert_eq!(
            first.as_deref(),
            Some("/dvs-0"),
            "the constructs within the bound are the ones the tab names first, got {first:?}"
        );
        let last = constructs.last().map(|construct| construct.name.clone());
        assert_eq!(
            last.as_deref(),
            Some(
                format!(
                    "{CONSTRUCT_PATH_SEPARATOR}dvs-{}",
                    MAX_SOURCE_EXPORT_CONSTRUCTS - 1
                )
                .as_str()
            ),
            "the last construct within the bound is the tab's own, got {last:?}"
        );
    }

    /// RULE: a source export describes one construct per switch its network tab names, named
    /// by the inventory path that switch is addressed by and covering the smallest block that
    /// covers the addresses attached to it.
    #[test]
    fn a_construct_is_a_switch_of_the_network_tab() {
        // The rows span what the reading generalises over: how many switches the export
        // names, how many adapters each carries, whether they share an address block, a row
        // with no address at all, and an export that names no switch.
        for (case, rows, expected) in [
            (
                "one switch, two adapters in one block",
                vec![
                    ("api-1", "dvs-edge", "10.52.30.11"),
                    ("api-2", "dvs-edge", "10.52.40.12"),
                ],
                vec![("/dvs-edge", Some("10.52.0.0/18"))],
            ),
            (
                "one switch, one adapter",
                vec![("api-1", "dvs-edge", "10.52.30.11")],
                vec![("/dvs-edge", Some("10.52.30.0/28"))],
            ),
            (
                "two switches, in the order the rows name them",
                vec![
                    ("api-1", "dvs-edge", "10.52.30.11"),
                    ("db-1", "vSwitch0", "192.168.5.7"),
                    ("api-2", "dvs-edge", "10.52.40.12"),
                ],
                vec![
                    ("/dvs-edge", Some("10.52.0.0/18")),
                    ("/vSwitch0", Some("192.168.5.0/28")),
                ],
            ),
            (
                "a switch no address is attached to",
                vec![("api-1", "dvs-edge", "")],
                vec![("/dvs-edge", None)],
            ),
            (
                "a row naming no switch",
                vec![("api-1", "", "10.52.30.11")],
                vec![],
            ),
        ] {
            let tab = network_tab_of(&rows);
            let constructs = source_export_constructs(tab.as_bytes());
            let actual: Vec<(&str, Option<&str>)> = constructs
                .iter()
                .map(|construct| (construct.name.as_str(), construct.cidr.as_deref()))
                .collect();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the constructs {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the tab is read out of the ARCHIVE a source export is, whichever entry of it
    /// carries the network tab.
    #[test]
    fn the_network_tab_is_read_out_of_the_archive() {
        use ::std::io::Write as _;

        // The rows span what the reading generalises over: where the network tab sits among
        // the archive's entries, and an archive carrying no network tab at all.
        for (case, entries, expected) in [
            (
                "the only entry",
                vec!["RVTools_tabvNetwork.csv"],
                vec!["/dvs-edge"],
            ),
            (
                "an entry after another tab",
                vec!["RVTools_tabvInfo.csv", "RVTools_tabvNetwork.csv"],
                vec!["/dvs-edge"],
            ),
            ("no network tab at all", vec!["RVTools_tabvInfo.csv"], vec![]),
        ] {
            let mut archive = ::zip::ZipWriter::new(::std::io::Cursor::new(Vec::new()));
            for entry in &entries {
                archive
                    .start_file(*entry, ::zip::write::SimpleFileOptions::default())
                    .expect("the archive takes an entry");
                let body = if entry.to_ascii_lowercase().contains(NETWORK_TAB_LABEL) {
                    network_tab_of(&[("api-1", "dvs-edge", "10.52.30.11")])
                } else {
                    "\"VM\",\"OS\"\n\"api-1\",\"linux\"\n".to_string()
                };
                archive
                    .write_all(body.as_bytes())
                    .expect("the entry takes its bytes");
            }
            let written = archive.finish().expect("the archive is written").into_inner();

            let constructs = source_export_constructs(&written);
            let actual: Vec<&str> = constructs
                .iter()
                .map(|construct| construct.name.as_str())
                .collect();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the constructs {expected:?} of {entries:?}, got \
                 {actual:?}"
            );
        }
    }

    /// RULE: the block a construct covers is the smallest one covering its addresses, bounded
    /// by the prefix lengths the model admits.
    #[test]
    fn the_block_is_the_smallest_the_model_admits_over_the_addresses() {
        // The rows span what the block generalises over: one address, addresses agreeing to
        // each published bound and past each of them, and no address at all.
        for (case, addresses, expected) in [
            ("no address at all", vec![], None),
            (
                "one address, at the longest prefix the model admits",
                vec!["10.0.0.5"],
                Some("10.0.0.0/28"),
            ),
            (
                "addresses agreeing past the longest prefix",
                vec!["10.0.0.5", "10.0.0.6"],
                Some("10.0.0.0/28"),
            ),
            (
                "addresses agreeing to the shortest prefix",
                vec!["10.0.0.5", "10.0.255.6"],
                Some("10.0.0.0/16"),
            ),
            (
                "addresses agreeing less than the shortest prefix",
                vec!["10.0.0.5", "11.0.0.6"],
                Some("10.0.0.0/16"),
            ),
            (
                "addresses agreeing to a prefix within the bounds",
                vec!["10.52.30.11", "10.52.40.12"],
                Some("10.52.0.0/18"),
            ),
        ] {
            let mut span: Option<AddressSpan> = None;
            for address in &addresses {
                cover(
                    &mut span,
                    address.parse().expect("the row's address parses"),
                );
            }
            let block = span.map(|span| span.block());
            assert_eq!(
                block.as_deref(),
                expected,
                "case {case:?}: expected the block {expected:?} of {addresses:?}, got \
                 {block:?}"
            );
        }
    }
}
