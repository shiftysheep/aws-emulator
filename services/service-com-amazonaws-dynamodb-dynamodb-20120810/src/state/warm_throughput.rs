// SPDX-License-Identifier: CC0-1.0

//! What a table or an index keeps WARM: the pair in force, how a request's own
//! `WarmThroughput` resolves against it, and the floor an on-demand table's pair is held to.

use super::*;

/// One table's or index's warm throughput: the read and write units per second it keeps
/// warm, and when the pair in force became (or becomes) `ACTIVE`.
///
/// "Warm throughput ... specifies the minimum provisioned capacity maintained for
/// immediate data access" (the `TableWarmThroughputDescription` doc), and every table
/// has one — the request's values when `CreateTable`/`UpdateTable` named them, otherwise
/// the capacity the resource is provisioned for, and the documented default pair
/// ([`DEFAULT_WARM_READ_UNITS_PER_SECOND`] / [`DEFAULT_WARM_WRITE_UNITS_PER_SECOND`])
/// for a resource created with no provisioned capacity at all.
///
/// The pair is STORED rather than derived on every read: it is set when a request names
/// one and RAISED when the resource is provisioned for more capacity than it keeps warm
/// ([`Self::tracking_capacity`]); a capacity LOWERED or WITHDRAWN leaves it alone — what
/// the resource was keeping warm stays warm. `Status` is the status of this SETTING, not
/// of the table: `UPDATING` while an `UpdateTable` that changed it is still in flight,
/// `ACTIVE` once the pair is in force.
#[derive(Debug, Clone)]
pub struct WarmThroughputSettings {
    pub read_units_per_second: i64,
    pub write_units_per_second: i64,
    /// Whether a REQUEST named this pair. A pair nobody named is raised by the capacity
    /// the resource is provisioned for, so provisioning it for more moves the pair up; a
    /// named one stands until another request names a new one.
    pub named: bool,
    /// When the clock makes this pair `ACTIVE`. Equal to the creation instant for the
    /// pair a table is created with, so a table never reports a warm throughput that is
    /// not yet in force.
    pub active_at: SystemTime,
}

impl WarmThroughputSettings {
    /// The settings of a resource no request has named a warm throughput for: from `now`
    /// it keeps warm the capacity it is provisioned for, or the documented default pair
    /// when it is provisioned for none.
    pub fn tracking(provisioned: Option<&ProvisionedThroughput>, now: SystemTime) -> Self {
        let (read_units_per_second, write_units_per_second) = derived_warm_throughput(provisioned);
        Self {
            read_units_per_second,
            write_units_per_second,
            named: false,
            active_at: now,
        }
    }

    /// The pair in force: the one these settings hold.
    pub fn in_force(&self) -> (i64, i64) {
        (self.read_units_per_second, self.write_units_per_second)
    }

    /// These settings after the resource's provisioned capacity was SET to `provisioned`.
    ///
    /// Warm throughput is "the minimum provisioned capacity maintained for immediate data
    /// access" (the `TableWarmThroughputDescription` doc), so it is a FLOOR, and a
    /// capacity change only ever raises it: a pair nobody named rises, per dimension, to
    /// the capacity the resource is provisioned for where that is higher — which is the
    /// pair the recorded description of a table and an index created provisioned report —
    /// and a capacity that is lower, or WITHDRAWN (`None`, which is what a switch to
    /// `PAY_PER_REQUEST` leaves table and index with), leaves the pair exactly as it is:
    /// what was being kept warm stays warm, so the resource goes on reporting the pair
    /// last in force. That is what the recorded description of a table switched from
    /// on-demand to a single-digit provisioned capacity reports — the thousands-scale pair
    /// it was keeping warm, not the capacity it has just been given. A named pair is
    /// untouched either way.
    pub fn tracking_capacity(&self, provisioned: Option<&ProvisionedThroughput>) -> Self {
        match (self.named, provisioned) {
            (false, Some(capacity)) => Self {
                read_units_per_second: self
                    .read_units_per_second
                    .max(capacity.read_capacity_units),
                write_units_per_second: self
                    .write_units_per_second
                    .max(capacity.write_capacity_units),
                ..self.clone()
            },
            _ => self.clone(),
        }
    }

    /// The status this setting reports at `now`.
    pub(crate) fn status(&self, now: SystemTime) -> TableStatus {
        if now >= self.active_at {
            TableStatus::Active
        } else {
            TableStatus::Updating
        }
    }
}

/// The warm throughput a `CreateTable`/`UpdateTable` request leaves in force: the
/// members it names, falling back to `current` for the ones it does not, becoming
/// `ACTIVE` at `active_at` when it changes anything.
///
/// `current` is the pair in force once the request's CAPACITY has been applied (see
/// [`WarmThroughputSettings::tracking_capacity`]), so the half of the pair a request
/// leaves out is the half the table keeps warm after that move.
///
/// The FLOOR applied here is the model's: the description reports both members as
/// `PositiveLongObject` (range min 1), so a value below 1 is one no description could
/// carry and is refused. The Developer Guide's "Warm throughput" 12,000 read / 4,000
/// write pair is the value a table created with no provisioned capacity STARTS with — a
/// default, which is why [`derived_warm_throughput`] uses it — and no sentence in the
/// model or the guide makes it a minimum a request may not go under, so this stores a
/// lower value the caller asks for and reports it back rather than refusing on an
/// unsourced rule.
pub fn resolved_warm_throughput(
    requested: Option<&WarmThroughput>,
    current: &WarmThroughputSettings,
    active_at: SystemTime,
) -> Result<WarmThroughputSettings, RequestError> {
    let Some(requested) = requested else {
        return Ok(current.clone());
    };
    // A request that names one member leaves the other at the pair in force.
    let (in_force_read, in_force_write) = current.in_force();
    let read = requested.read_units_per_second.unwrap_or(in_force_read);
    let write = requested.write_units_per_second.unwrap_or(in_force_write);
    for (member, value) in [
        ("ReadUnitsPerSecond", read),
        ("WriteUnitsPerSecond", write),
    ] {
        if value < 1 {
            return Err(RequestError::Validation(format!(
                "Invalid WarmThroughput: {member} must be at least 1, got {value}"
            )));
        }
    }
    // A request that asks for the values already in force asks for no CHANGE, so the
    // pair keeps the instant it became ACTIVE rather than going UPDATING again. The
    // values it reports are the requested ones either way: naming them fixes the pair,
    // so it no longer moves with the resource's capacity.
    let unchanged = read == in_force_read && write == in_force_write;
    Ok(WarmThroughputSettings {
        read_units_per_second: read,
        write_units_per_second: write,
        named: true,
        active_at: if unchanged {
            current.active_at
        } else {
            active_at
        },
    })
}

/// The pair a request may not name a WARM throughput below, and where AWS documents it.
///
/// "Newly created on-demand tables can serve up to 4,000 write request units and 12,000 read
/// request units" (the Developer Guide page the sentence below points at): that initial
/// throughput is what an on-demand table starts with, so a `WarmThroughput` member asking for
/// LESS than it asks the table to keep less warm than it serves from the moment it exists, and
/// the request is refused as the parameter value it is. The whole sentence is fixed, the
/// documentation link included, and names the member that was too low.
const ON_DEMAND_INITIAL_THROUGHPUT_DOC: &str = "https://docs.aws.amazon.com/amazondynamodb/\
                                                latest/developerguide/on-demand-capacity-mode\
                                                .html#on-demand-capacity-mode-initial";

/// Hold a `WarmThroughput` a request names for a resource of an ON-DEMAND table to the
/// throughput such a table starts with ([`ON_DEMAND_INITIAL_THROUGHPUT_DOC`]).
///
/// `provisioned` is the capacity the resource is being created with, which is `None` exactly
/// for the on-demand capacity mode: a PROVISIONED table and its indexes keep their own
/// capacity warm ([`derived_warm_throughput`]) and have no on-demand initial throughput to be
/// held to, so the rule applies to the on-demand resource alone. A member the request leaves
/// out names no value to be below the floor.
///
/// `resource` is the resource the pair was asked for, as the refusal names it
/// ([`WARM_THROUGHPUT_TABLE`] for the table itself, [`warm_throughput_index`] for one of its
/// secondary indexes): a table and every index it carries declare the same member and an
/// index's capacity mode is its table's, so one rule covers both and the sentence says which
/// resource was too low.
///
/// The two members are read in the order the model declares them — the read units and then the
/// write units (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#WarmThroughput")`)
/// — so a request whose pair is below that initial throughput in both dimensions is told about
/// the read member, as the recorded refusal of such a request is.
pub fn check_warm_throughput_over_on_demand_initial(
    requested: Option<&WarmThroughput>,
    provisioned: Option<&ProvisionedThroughput>,
    resource: &str,
) -> Result<(), RequestError> {
    let (Some(requested), None) = (requested, provisioned) else {
        return Ok(());
    };
    for (member, named, initial) in [
        (
            "ReadUnitsPerSecond",
            requested.read_units_per_second,
            DEFAULT_WARM_READ_UNITS_PER_SECOND,
        ),
        (
            "WriteUnitsPerSecond",
            requested.write_units_per_second,
            DEFAULT_WARM_WRITE_UNITS_PER_SECOND,
        ),
    ] {
        if named.is_some_and(|named| named < initial) {
            return Err(RequestError::Validation(format!(
                "{INVALID_PARAMETER_CLAUSE}: Requested {member} for WarmThroughput for \
                 {resource} is lower than initial throughput for OnDemand. See: \
                 {ON_DEMAND_INITIAL_THROUGHPUT_DOC}"
            )));
        }
    }
    Ok(())
}

/// How the refusal above names the TABLE itself.
pub const WARM_THROUGHPUT_TABLE: &str = "table";

/// How it names one of the table's SECONDARY INDEXES: the index, by the name the request
/// declared it under.
pub fn warm_throughput_index(index_name: &str) -> String {
    format!("index {index_name}")
}

/// The warm throughput a resource that no request has named one for keeps warm.
///
/// Warm throughput is "the minimum provisioned capacity maintained for immediate data
/// access" (the `TableWarmThroughputDescription` doc), so a resource that IS provisioned
/// keeps exactly that capacity warm — the recorded descriptions of a provisioned table
/// and of its global secondary index report their own provisioned units, not the default
/// pair — while one with no provisioned capacity at all (on-demand mode) keeps warm the
/// documented default ([`DEFAULT_WARM_READ_UNITS_PER_SECOND`] /
/// [`DEFAULT_WARM_WRITE_UNITS_PER_SECOND`]).
///
/// One rule for both resource kinds: a table's unnamed pair and every global secondary
/// index's pair are computed here from the capacity each of them carries.
pub fn derived_warm_throughput(provisioned: Option<&ProvisionedThroughput>) -> (i64, i64) {
    provisioned.map_or(
        (
            DEFAULT_WARM_READ_UNITS_PER_SECOND,
            DEFAULT_WARM_WRITE_UNITS_PER_SECOND,
        ),
        |capacity| {
            (
                capacity.read_capacity_units,
                capacity.write_capacity_units,
            )
        },
    )
}
