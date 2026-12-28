// SPDX-License-Identifier: CC0-1.0

//! What a SWEEP of a source costs: the partitions a reader that walks a whole table or
//! index touches, and the read capacity each of those partitions is charged at.
//!
//! A read that NAMES a partition — a `GetItem`, a `Query`, the PartiQL statement planned
//! as one — reads that one partition, so what it costs is one rounding over the rows it
//! read there ([`read_capacity_units`]). A read that names none has to walk EVERY
//! partition of the source instead, and each of those reads is rounded to the read unit on
//! its own: "DynamoDB stores and retrieves each item based on the partition key value ...
//! the output value from the hash function determines the partition in which the item will
//! be stored" (the Developer Guide's "Partitions and data distribution"), so the rows of
//! one partition are read together and the rows of another are a read of their own. A
//! partition the walk found nothing in was still read, and a read is never charged less
//! than the unit it takes at least, so it carries that one unit.
//!
//! How many partitions a source is spread over follows the throughput it serves, by the
//! per-partition ceilings the same guide publishes: one partition serves
//! [`PARTITION_READ_UNITS_PER_SECOND`] read units and [`PARTITION_WRITE_UNITS_PER_SECOND`]
//! write units. The throughput a source serves is never less than what a table is PRE-WARMED
//! for — [`ON_DEMAND_READ_UNITS`] read and [`ON_DEMAND_WRITE_UNITS`] write request units
//! ("pre-warmed to serve up to 4,000 write request units and 12,000 read request units" — the
//! Developer Guide's "On-demand capacity mode") — so every source is spread over at least the
//! partitions that throughput needs from the moment it is created, and one provisioned for
//! more than it is spread over more still.
//!
//! A page that PICKS UP where a previous one stopped names the place in that space it reads
//! from ("the primary key of the first item that this operation will evaluate" —
//! `Scan$ExclusiveStartKey`), so it is one read of that place rather than a sweep: it is
//! charged one rounding over everything it evaluated, like every other read that names where
//! it reads ([`Sweep::resumed`]).
//!
//! WHICH function places a key in that space is internal to the service, exactly as it is
//! for the segments of a parallel scan ([`partition_hash`]): a caller can rely on a key
//! landing in ONE partition and staying there, never on which one.

use super::*;

/// The read request units one partition of a source serves: "a single partition can support
/// a maximum of 3,000 read capacity units or 1,000 write capacity units" (the DynamoDB
/// Developer Guide, "Designing partition keys to distribute your workload evenly") — the
/// read half of the same sentence [`PARTITION_WRITE_UNITS_PER_SECOND`] states the write half
/// of.
pub const PARTITION_READ_UNITS_PER_SECOND: i64 = 3_000;

/// The read request units a source is PRE-WARMED for: "tables with on-demand capacity are
/// pre-warmed to serve up to 4,000 write request units and 12,000 read request units" (the
/// Developer Guide's "On-demand capacity mode") — the throughput a table starts out able to
/// serve, which is what spreads even a source provisioned for less over the partitions that
/// throughput needs ([`Table::swept_partitions`]).
pub const ON_DEMAND_READ_UNITS: i64 = 12_000;

/// The write request units of that same pre-warmed throughput.
pub const ON_DEMAND_WRITE_UNITS: i64 = 4_000;

/// The most partitions one sweep is charged over.
///
/// CHOSEN by this emulator, not documented: the figure a sweep reports is summed over a
/// partition at a time, and how many partitions a source has follows the throughput a
/// request asked for ([`partitions_for`]) — so the walk is held to a ceiling here, well
/// above what the documented per-table capacity quota can ask for, rather than letting one
/// request size the work.
const MAX_SWEPT_PARTITIONS: usize = 1_024;

/// How many partitions `read`/`write` request units of throughput are served from, never
/// fewer than one: a partition serves [`PARTITION_READ_UNITS_PER_SECOND`] reads and
/// [`PARTITION_WRITE_UNITS_PER_SECOND`] writes, so the throughput asks for as many
/// partitions as either ceiling needs — up to [`MAX_SWEPT_PARTITIONS`].
fn partitions_for(read: i64, write: i64) -> usize {
    let spread = |units: i64, per_partition: i64| {
        let units = units.max(0);
        units / per_partition + i64::from(units % per_partition != 0)
    };
    let partitions = spread(read, PARTITION_READ_UNITS_PER_SECOND)
        .max(spread(write, PARTITION_WRITE_UNITS_PER_SECOND))
        .max(1);
    usize::try_from(partitions)
        .unwrap_or(MAX_SWEPT_PARTITIONS)
        .min(MAX_SWEPT_PARTITIONS)
}

impl Table {
    /// How many partitions a walk of `index` — or of this table itself — reads, from the
    /// throughput that source serves ([`partitions_for`]).
    ///
    /// Every source serves at least the throughput a table is pre-warmed for
    /// ([`ON_DEMAND_READ_UNITS`] / [`ON_DEMAND_WRITE_UNITS`]), so that is the fewest
    /// partitions any of them is spread over — an on-demand source serves exactly it, and a
    /// PROVISIONED one is spread over the partitions ITS capacity needs where that is more,
    /// which for a GLOBAL secondary index is the index's own capacity ("Each global secondary
    /// index has its own provisioned throughput settings" —
    /// `GlobalSecondaryIndex$ProvisionedThroughput`) and for a local one the table's, since a
    /// local index is served from the table's own partitions.
    pub fn swept_partitions(&self, index: Option<&SecondaryIndex<'_>>) -> usize {
        let prewarmed = partitions_for(ON_DEMAND_READ_UNITS, ON_DEMAND_WRITE_UNITS);
        if self.on_demand() {
            return prewarmed;
        }
        let throughput = index
            .filter(|index| index.global)
            .and_then(|index| {
                self.global_secondary_indexes
                    .iter()
                    .find(|global| global.name == index.name)
            })
            .map_or(self.provisioned_throughput.as_ref(), |global| {
                global.provisioned_throughput.as_ref()
            });
        throughput.map_or(prewarmed, |throughput| {
            partitions_for(
                throughput.read_capacity_units,
                throughput.write_capacity_units,
            )
            .max(prewarmed)
        })
    }
}

/// Where in the hash space one partition of a walked key space sits: the leading 64 bits of
/// a digest of its key values, as a fraction of that space.
///
/// "DynamoDB uses the partition key's value as input to an internal hash function. The
/// output value from the hash function determines the partition" (the Developer Guide's
/// "Partitions and data distribution"), so the place a partition occupies is a function of
/// its KEY and of nothing else — which is what makes a segment's share of a parallel scan,
/// the partition a sweep charges a row to, and the order a scan walks the partitions in,
/// stable while the table is written to. THAT is the rule. WHICH function places a key is
/// internal to the service and published nowhere, so the one here is internal to this
/// emulator too — the digest this crate already digests with, over each key component's own
/// text ([`AttributeValueKey::key_text`]), length-prefixed so two components cannot run
/// together into one value a different key would also produce; an index key may carry
/// several components, and they are all part of the one partition they address. No caller
/// can rely on WHERE a given key lands, only on its landing in one place, in one segment,
/// and staying there however the table is written to.
///
/// The digest PLACES a key in that space and does nothing else: it signs nothing, verifies
/// nothing, protects nothing, and the value it answers is derived from a key the response
/// already carries, so nothing about it is secret.
pub fn partition_hash(partition: &[AttributeValueKey]) -> u64 {
    use ::sha2::Digest;

    let mut digest = ::sha2::Sha256::new();
    for component in partition {
        let text = component.key_text();
        digest.update(u64::try_from(text.len()).unwrap_or(u64::MAX).to_be_bytes());
        digest.update(text.as_bytes());
    }
    let hashed = digest.finalize();
    let leading: [u8; 8] = hashed
        .get(..8)
        .and_then(|bytes| bytes.try_into().ok())
        .unwrap_or_default();
    u64::from_be_bytes(leading)
}

/// Which BLOCK of a hash space divided into `blocks` equal parts `hash` falls in.
///
/// The one division the key space is cut by, so a parallel scan's segments
/// ([`Sweep::of_segment`]) and the partitions a sweep is charged over are blocks of the
/// same space and a segment's share is a run of whole partitions.
pub fn hash_block(hash: u64, blocks: usize) -> usize {
    let blocks = blocks.max(1);
    let scaled = (u128::from(hash) * u128::try_from(blocks).unwrap_or(1)) >> u64::BITS;
    usize::try_from(scaled).unwrap_or(0).min(blocks - 1)
}

/// The partitions ONE sweeping read walks, and the bytes it evaluated in each of them.
///
/// Built for the share of the key space the request asked for — the whole of it, or the
/// block one segment of a parallel scan owns ([`Self::of_segment`]) — so a segment is
/// charged for the partitions it read and not for the ones its siblings did.
#[derive(Debug, Clone)]
pub struct Sweep {
    /// The bytes evaluated in each partition of the whole space, indexed by its block.
    bytes: Vec<i64>,
    /// The first partition of the space this request reads.
    first: usize,
    /// One past the last of them.
    past: usize,
    /// Whether the request NAMED the place in the key space this page picks up from
    /// ([`Self::resumed`]), which is what makes it one read of that place rather than a
    /// sweep of every partition of the source.
    resumed: bool,
}

impl Sweep {
    /// The sweep ONE segment of a parallel scan makes over a source of `partitions`
    /// partitions: the partitions whose block of the key space the segment's own block
    /// overlaps, which is a run of them because both are blocks of one space
    /// ([`hash_block`]). A sequential scan is the one segment that owns every partition.
    ///
    /// The runs TILE the source: one partition belongs to one segment's run, so the segments
    /// of a fan-out together are charged for exactly the partitions the sequential scan of the
    /// same source reads, however the two divisions of the space line up. A row whose
    /// partition straddles the boundary between two segments' blocks is read by the segment
    /// that owns the ROW, and counted in that segment's own run ([`Self::evaluated`]).
    pub fn of_segment(partitions: usize, segment: usize, total: usize) -> Self {
        let partitions = partitions.max(1);
        let total = total.max(1);
        let first = segment
            .saturating_mul(partitions)
            .div_ceil(total)
            .min(partitions - 1);
        let past = segment
            .saturating_add(1)
            .saturating_mul(partitions)
            .div_ceil(total)
            .clamp(first + 1, partitions);
        Self {
            bytes: vec![0; partitions],
            first,
            past,
            resumed: false,
        }
    }

    /// The sweep of a source of `partitions` partitions that reads all of them.
    pub fn whole(partitions: usize) -> Self {
        Self::of_segment(partitions, 0, 1)
    }

    /// This page PICKS UP from a place the request named — an `ExclusiveStartKey`, or the
    /// token a statement resumes from — so it is one read of that place rather than a sweep
    /// of the source.
    ///
    /// "The primary key of the first item that this operation will evaluate"
    /// (`Scan$ExclusiveStartKey`) names WHERE in the key space the page starts, the way a
    /// keyed read names the partition it reads: the page reads from there, so it is charged
    /// one rounding over everything it evaluated ([`read_capacity_units`]) instead of one per
    /// partition of the whole source — the partitions behind that place were read by the page
    /// that stopped there, and a read that names where it reads is never charged for the
    /// partitions it did not have to look in.
    pub fn resumed(&mut self) {
        self.resumed = true;
    }

    /// Count `bytes` of a row the walk evaluated, in the partition its key places it in —
    /// inside the run this read is charged for, since a row this read evaluated was read by
    /// it wherever the two divisions of the key space put its partition
    /// ([`Self::of_segment`]).
    pub fn evaluated(&mut self, hash: u64, bytes: i64) {
        let block = hash_block(hash, self.bytes.len())
            .clamp(self.first, self.past.saturating_sub(1));
        if let Some(counted) = self.bytes.get_mut(block) {
            *counted = counted.saturating_add(bytes);
        }
    }

    /// What this sweep consumed: every partition it read rounded up to the read unit on
    /// its own and never under the one unit a read takes at least, summed, and halved
    /// where the read is eventually consistent ([`read_capacity_units`]).
    ///
    /// A page that picks up from a place the request named is ONE read of that place
    /// ([`Self::resumed`]), so what it costs is one rounding over everything it evaluated —
    /// the charge every read that names where it reads takes.
    pub fn capacity_units(&self, consistent_read: bool) -> f64 {
        if self.resumed {
            let evaluated = self
                .bytes
                .iter()
                .fold(0_i64, |total, bytes| total.saturating_add(*bytes));
            return read_capacity_units(evaluated, consistent_read);
        }
        let read = self
            .bytes
            .get(self.first..self.past)
            .unwrap_or(&self.bytes[..]);
        let units: f64 = read
            .iter()
            .map(|bytes| read_capacity_units(*bytes, consistent_read))
            .sum();
        units.max(read_capacity_units(0, consistent_read))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sweep_rounds_each_partition_it_read_on_its_own() {
        // Four partitions, one of them holding a row over the read unit and one holding a
        // row inside it: each is rounded on its own, and the two the walk found nothing in
        // are still reads of a partition.
        let mut sweep = Sweep::whole(4);
        sweep.bytes = vec![5_000, 10, 0, 0];
        assert_eq!(
            sweep.capacity_units(true),
            5.0,
            "case four partitions: 2 + 1 + 1 + 1 units, got {}",
            sweep.capacity_units(true)
        );
        assert_eq!(
            sweep.capacity_units(false),
            2.5,
            "case the same sweep, eventually consistent: half of it, got {}",
            sweep.capacity_units(false)
        );
    }

    #[test]
    fn a_page_that_picks_up_where_one_stopped_is_charged_one_rounding() {
        // The same four partitions, read by a page that NAMES where it picks up: one rounding
        // over everything it evaluated, wherever in the space those rows sat, rather than one
        // per partition of the source.
        for (case, held, consistent, expected) in [
            ("rows summing past one read unit", vec![3_000, 2_000, 0, 0], true, 2.0),
            (
                "the same rows, eventually consistent",
                vec![3_000, 2_000, 0, 0],
                false,
                1.0,
            ),
            ("rows inside one read unit", vec![10, 10, 10, 10], true, 1.0),
            (
                "a page that evaluated nothing",
                vec![0, 0, 0, 0],
                false,
                0.5,
            ),
        ] {
            let mut sweep = Sweep::whole(4);
            sweep.bytes = held;
            sweep.resumed();
            assert_eq!(
                sweep.capacity_units(consistent),
                expected,
                "case {case:?} at consistent {consistent}: expected {expected} unit(s), got {}",
                sweep.capacity_units(consistent)
            );
        }
    }

    #[test]
    fn a_segment_is_charged_for_the_partitions_it_read() {
        // Two segments over four partitions: each owns two of them, and the two together
        // own every partition exactly once.
        let left = Sweep::of_segment(4, 0, 2);
        let right = Sweep::of_segment(4, 1, 2);
        assert_eq!(
            (left.first, left.past, right.first, right.past),
            (0, 2, 2, 4),
            "case two segments over four partitions: each owns a run of two"
        );
        // More segments than partitions: every segment still reads a partition, so none is
        // charged nothing.
        let narrow = Sweep::of_segment(4, 7, 8);
        assert_eq!(
            (narrow.first, narrow.past),
            (3, 4),
            "case eight segments over four partitions: the last reads the last partition"
        );
        // The runs TILE the source however the two divisions of the space line up: over a
        // partition count the segment count does not divide, the segments still cover every
        // partition exactly once, so the fan-out is charged what the sequential scan is.
        for (case, partitions, total) in [
            ("five partitions over two segments", 5usize, 2usize),
            ("five partitions over four segments", 5, 4),
            ("seven partitions over three segments", 7, 3),
            ("four partitions over one segment", 4, 1),
        ] {
            let runs: Vec<(usize, usize)> = (0..total)
                .map(|segment| {
                    let sweep = Sweep::of_segment(partitions, segment, total);
                    (sweep.first, sweep.past)
                })
                .collect();
            let covered: usize = runs.iter().map(|(first, past)| past - first).sum();
            assert_eq!(
                (covered, runs.first().map(|run| run.0), runs.last().map(|run| run.1)),
                (partitions, Some(0), Some(partitions)),
                "case {case:?}: the segments' runs must cover every partition once, got {runs:?}"
            );
            for pair in runs.windows(2) {
                assert_eq!(
                    pair[0].1,
                    pair[1].0,
                    "case {case:?}: one segment's run ends where the next begins, got {runs:?}"
                );
            }
        }
    }

    #[test]
    fn partitions_follow_the_throughput_the_source_serves() {
        // The pre-warmed on-demand throughput, and the provisioned capacities around one
        // partition's own ceilings.
        for (case, read, write, expected) in [
            (
                "the pre-warmed on-demand throughput",
                ON_DEMAND_READ_UNITS,
                ON_DEMAND_WRITE_UNITS,
                4,
            ),
            (
                "one partition's own ceilings",
                PARTITION_READ_UNITS_PER_SECOND,
                PARTITION_WRITE_UNITS_PER_SECOND,
                1,
            ),
            (
                "a read unit past the read ceiling",
                PARTITION_READ_UNITS_PER_SECOND + 1,
                1,
                2,
            ),
            (
                "a write unit past the write ceiling",
                1,
                PARTITION_WRITE_UNITS_PER_SECOND + 1,
                2,
            ),
            ("no throughput at all", 0, 0, 1),
            (
                "more throughput than the walk is held to",
                i64::MAX,
                i64::MAX,
                MAX_SWEPT_PARTITIONS,
            ),
        ] {
            assert_eq!(
                partitions_for(read, write),
                expected,
                "case {case:?}: expected {expected} partition(s) for {read} read and \
                 {write} write units"
            );
        }
    }
}
