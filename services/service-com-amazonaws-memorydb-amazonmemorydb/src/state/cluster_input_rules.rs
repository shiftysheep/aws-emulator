// SPDX-License-Identifier: CC0-1.0

//! The VALUE rules a cluster write judges its request by, before it resolves anything the
//! request points at.
//!
//! Every rule here is about the values ONE request carried — how a weekly or daily window is
//! written, whether two windows can both be honoured, whether a notification target is an ARN
//! at all, how long a snapshot may be kept, which addressing a cluster can be discovered
//! through, and which engine a parameter group's settings belong to. None of them reads the
//! store, so each is applied before the ACL, the parameter group and the subnet group a
//! request names are looked up: a value the service cannot serve is refused whether or not
//! those resources exist.
//!
//! `CreateCluster` and `UpdateCluster` both read these, so the one value cannot be accepted by
//! one write path and refused by the other; where an update supplies only one half of a pair,
//! the other half is the one the cluster already carries.

/// The days a weekly window names, in the order `MaintenanceWindow` documents them ("Valid
/// values for ddd are: sun mon tue wed thu fri sat").
const DAYS: &[&str] = &["sun", "mon", "tue", "wed", "thu", "fri", "sat"];

/// How many minutes a day holds, and how many a week holds: a weekly window is a point in the
/// week, a daily one a point in the day.
const MINUTES_PER_DAY: i64 = 24 * 60;
const MINUTES_PER_WEEK: i64 = 7 * MINUTES_PER_DAY;

/// The minute of the day `point` names, written `hh24:mi`, or `None` when it is not a time of
/// day at all.
///
/// Both parts are exactly two digits on a 24-hour clock, which is the form the service
/// documents for a window's endpoints (`hh24:mi`).
fn minute_of_day(point: &str) -> Option<i64> {
    let (hour, minute) = point.split_once(':')?;
    let two_digits = |field: &str| -> Option<i64> {
        let digits = field.as_bytes();
        (digits.len() == 2 && digits.iter().all(u8::is_ascii_digit))
            .then(|| field.parse::<i64>().ok())
            .flatten()
    };
    let (hour, minute) = (two_digits(hour)?, two_digits(minute)?);
    (hour < 24 && minute < 60).then_some(hour * 60 + minute)
}

/// The minute of the WEEK `point` names, written `ddd:hh24:mi`, or `None` when it is not a
/// point in the week at all. The day is matched whatever case it is written in, as the
/// service's own example writes it capitalised.
fn minute_of_week(point: &str) -> Option<i64> {
    let (day, time) = point.split_once(':')?;
    let day = day.to_ascii_lowercase();
    let day = DAYS.iter().position(|named| *named == day)?;
    Some(i64::try_from(day).ok()? * MINUTES_PER_DAY + minute_of_day(time)?)
}

/// A span a window covers: where it starts and how many minutes it lasts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowSpan {
    /// The minute the window opens at — of the week for a weekly window, of the day for a
    /// daily one.
    pub starts_at: i64,
    /// How many minutes it stays open. A window may WRAP its period
    /// (`sat:23:00-sun:01:00` is two hours), so the span is taken modulo that period.
    pub minutes: i64,
}

/// The span the weekly window `window` covers, or `None` when it is not a window of the form
/// `ddd:hh24:mi-ddd:hh24:mi`.
pub fn maintenance_window_span(window: &str) -> Option<WindowSpan> {
    let (start, end) = window.split_once('-')?;
    let (start, end) = (minute_of_week(start)?, minute_of_week(end)?);
    Some(WindowSpan {
        starts_at: start,
        minutes: (end - start).rem_euclid(MINUTES_PER_WEEK),
    })
}

/// The span the daily window `window` covers, or `None` when it is not a window of the form
/// `hh24:mi-hh24:mi`.
pub fn snapshot_window_span(window: &str) -> Option<WindowSpan> {
    let (start, end) = window.split_once('-')?;
    let (start, end) = (minute_of_day(start)?, minute_of_day(end)?);
    Some(WindowSpan {
        starts_at: start,
        minutes: (end - start).rem_euclid(MINUTES_PER_DAY),
    })
}

/// What the service answers a `MaintenanceWindow` that is not a weekly window with. Fixed
/// text: the FORM a window takes is stated, with the service's own example, and nothing of
/// the value the request sent.
pub const MAINTENANCE_WINDOW_FORMAT_MESSAGE: &str =
    "Invalid maintenance window format. Should be specified as a range \
     ddd:hh24:mi-ddd:hh24:mi (24H Clock UTC). Example: Sun:23:15-Mon:03:15";

/// What the service answers a `SnapshotWindow` that is not a daily window with. The
/// counterpart of [`MAINTENANCE_WINDOW_FORMAT_MESSAGE`], for the window that has no day in it
/// — the service words this one after the BACKUP the window is for.
pub const SNAPSHOT_WINDOW_FORMAT_MESSAGE: &str =
    "Invalid backup window format. Should be specified as a range hh24:mi-hh24:mi \
     (24H Clock UTC). Example: 03:15-08:15";

/// What the service answers two windows that cannot both be honoured with.
pub const WINDOWS_OVERLAP_MESSAGE: &str =
    "The snapshot window and maintenance window must not overlap.";

/// Why `window` cannot be read as a weekly maintenance window, or `None` when it can (and
/// when the request carried none at all).
///
/// The FORM alone: a value that is not a range of two `ddd:hh24:mi` points names no span the
/// service could maintain the cluster in, so it is refused before the span it covers is
/// judged. The caller maps the sentence onto its modelled `InvalidParameterValueException`
/// (HTTP 400).
pub fn maintenance_window_format_rejection(window: Option<&str>) -> Option<String> {
    maintenance_window_span(window?)
        .is_none()
        .then(|| MAINTENANCE_WINDOW_FORMAT_MESSAGE.to_string())
}

/// Why `window` cannot be read as a daily snapshot window, or `None` when it can (and when
/// the request carried none at all). The daily counterpart of
/// [`maintenance_window_format_rejection`].
pub fn snapshot_window_format_rejection(window: Option<&str>) -> Option<String> {
    snapshot_window_span(window?)
        .is_none()
        .then(|| SNAPSHOT_WINDOW_FORMAT_MESSAGE.to_string())
}

/// The half-open intervals of the DAY a window covers, split where it wraps midnight, so two
/// windows of different periods can be compared minute for minute.
///
/// A weekly window is projected onto the day it recurs in because the daily window it is
/// compared with recurs EVERY day: a maintenance span of a week or more covers every minute
/// of the day, and a shorter one covers the minutes between its start and its end.
fn daily_intervals(span: WindowSpan) -> Vec<(i64, i64)> {
    if span.minutes >= MINUTES_PER_DAY {
        return vec![(0, MINUTES_PER_DAY)];
    }
    let start = span.starts_at.rem_euclid(MINUTES_PER_DAY);
    let end = start + span.minutes;
    match end > MINUTES_PER_DAY {
        true => vec![(start, MINUTES_PER_DAY), (0, end - MINUTES_PER_DAY)],
        false => vec![(start, end)],
    }
}

/// Whether the two windows share any minute of the day.
fn windows_overlap(maintenance: WindowSpan, snapshot: WindowSpan) -> bool {
    daily_intervals(maintenance).into_iter().any(|(from, to)| {
        daily_intervals(snapshot)
            .into_iter()
            .any(|(other_from, other_to)| from.max(other_from) < to.min(other_to))
    })
}

/// Why a cluster cannot carry both of these windows, or `None` when it can.
///
/// A cluster is backed up in its snapshot window and maintained in its maintenance window, so
/// the two must leave each other room: a pair that shares any minute is refused. Both halves
/// are the windows the cluster would END UP with — an update supplies one and the cluster
/// keeps the other — and a pair the service cannot read at all is left to the FORM rules
/// above. The caller maps the sentence onto its modelled `InvalidParameterValueException`
/// (HTTP 400).
pub fn window_overlap_rejection(
    maintenance_window: Option<&str>,
    snapshot_window: Option<&str>,
) -> Option<String> {
    let maintenance = maintenance_window_span(maintenance_window?)?;
    let snapshot = snapshot_window_span(snapshot_window?)?;
    windows_overlap(maintenance, snapshot).then(|| WINDOWS_OVERLAP_MESSAGE.to_string())
}

/// What the service answers a `SnsTopicArn` that is not an Amazon SNS topic ARN with. Fixed
/// text: the member is named and the value the request carried is not quoted back.
pub const SNS_TOPIC_ARN_INVALID_MESSAGE: &str =
    "The provided customer sns topic arn is invalid";

/// The service an SNS topic ARN names, and how many colon-separated fields an ARN has
/// (`arn:<partition>:sns:<region>:<account>:<topic>`).
const SNS_SERVICE: &str = "sns";
const ARN_FIELDS: usize = 6;

/// Why `sns_topic_arn` is not an Amazon SNS topic ARN, or `None` when it is one (and when the
/// request carried none at all).
///
/// `SnsTopicArn` is "the Amazon Resource Name (ARN) of the Amazon Simple Notification Service
/// (SNS) topic to which notifications are sent", so the value is held to the FORM an ARN of
/// that service takes — `arn`, a partition, the `sns` service, a region, an account and the
/// topic's own name, each field present — and to nothing else: whether the account still has
/// that topic is Amazon SNS's to answer, so a well-formed ARN passes here even for a topic
/// that was deleted. The caller maps the sentence onto its modelled
/// `InvalidParameterValueException` (HTTP 400).
pub fn sns_topic_arn_rejection(sns_topic_arn: Option<&str>) -> Option<String> {
    let arn = sns_topic_arn?;
    let fields: Vec<&str> = arn.split(':').collect();
    let well_formed = fields.len() == ARN_FIELDS
        && fields[0] == "arn"
        && fields[2] == SNS_SERVICE
        // The partition, the region, the account and the topic name are all there, and the
        // topic's name is a name rather than a path into another resource.
        && !fields[1].is_empty()
        && !fields[3].is_empty()
        && !fields[4].is_empty()
        && !fields[5].is_empty()
        && !fields[5].contains('/');
    (!well_formed).then(|| SNS_TOPIC_ARN_INVALID_MESSAGE.to_string())
}

/// How many days of automatic snapshots a cluster may be asked to keep, at each end.
///
/// `SnapshotRetentionLimit` is "the number of days for which MemoryDB retains automatic
/// snapshots before deleting them", and the service publishes 35 days as the longest
/// retention it honours (zero turns automatic snapshots off), so a value outside that is one
/// it cannot serve.
pub const MIN_SNAPSHOT_RETENTION_LIMIT: i32 = 0;
pub const MAX_SNAPSHOT_RETENTION_LIMIT: i32 = 35;

/// Why `limit` is not a retention this service can honour, or `None` when it is (and when the
/// request carried none at all).
///
/// The sentence names the member's bounds and the value the request sent for it. The caller
/// maps it onto its modelled `InvalidParameterValueException` (HTTP 400).
pub fn snapshot_retention_limit_rejection(limit: Option<i32>) -> Option<String> {
    let limit = limit?;
    (!(MIN_SNAPSHOT_RETENTION_LIMIT..=MAX_SNAPSHOT_RETENTION_LIMIT).contains(&limit)).then(|| {
        format!(
            "Invalid snapshot retention limit: {limit}. Retention limit must be between \
             {MIN_SNAPSHOT_RETENTION_LIMIT} and {MAX_SNAPSHOT_RETENTION_LIMIT}."
        )
    })
}

/// The address families a cluster of network type `network_type` is addressed in, or `None`
/// when the value names no modelled type at all.
///
/// From the modelled enum's own documentation: "'ipv4', the cluster will only be accessible
/// via IPv4 addresses ... 'ipv6', the cluster will only be accessible via IPv6 addresses ...
/// 'dual_stack', the cluster will be accessible via both IPv4 and IPv6 addresses".
pub fn network_type_families(network_type: &str) -> Option<&'static [&'static str]> {
    match network_type {
        super::network_types::NETWORK_TYPE_IPV4 => Some(&[super::network_types::NETWORK_TYPE_IPV4]),
        super::network_types::NETWORK_TYPE_IPV6 => Some(&[super::network_types::NETWORK_TYPE_IPV6]),
        super::network_types::NETWORK_TYPE_DUAL_STACK => Some(&[
            super::network_types::NETWORK_TYPE_IPV4,
            super::network_types::NETWORK_TYPE_IPV6,
        ]),
        _ => None,
    }
}

/// Why a cluster addressed as `network_type` cannot be discovered through `ip_discovery`, or
/// `None` when it can (and when the request asked for no discovery at all).
///
/// `IpDiscovery` decides which addresses the cluster's own discovery commands answer with, and
/// the model says the value "must be compatible with the NetworkType parameter": a cluster
/// reachable in one family only answers addresses of that family, so asking it to publish the
/// other one names an address nothing could be reached at. A `dual_stack` cluster is addressed
/// in both and so supports either.
///
/// The rule is read over what the request ASKED FOR. An absent `NetworkType` is the documented
/// `ipv4` default, which is the one reading of that default every answer about the cluster
/// follows; an absent `IpDiscovery` asks for no discovery in particular, so there is nothing
/// for the addressing to contradict and the cluster is discovered the way its addressing
/// allows.
///
/// The sentence states the rule with the two values the request carried in it. The caller maps
/// it onto its modelled `InvalidParameterValueException` (HTTP 400).
pub fn ip_discovery_rejection(
    network_type: Option<&str>,
    ip_discovery: Option<&str>,
) -> Option<String> {
    let ip_discovery = ip_discovery?;
    let network_type = network_type.unwrap_or(super::network_types::NETWORK_TYPE_IPV4);
    let families = network_type_families(network_type)?;
    (!families.contains(&ip_discovery)).then(|| {
        format!("{network_type} network type does not support {ip_discovery} ip discovery")
    })
}

/// Why the subnets a cluster would be placed in cannot carry the addressing `network_type`
/// asks for, or `None` when they can.
///
/// A cluster is given its addresses in whichever subnet of its subnet group a node lands in,
/// so every address family the requested network type is reachable in has to be one those
/// subnets carry a block of: asking for an IPv6-reachable cluster over subnets with no IPv6
/// block names an address no node could be given. `supported` is what the service that OWNS
/// the subnets reports for them ([`super::group_network_types`], read as address families by
/// [`super::network_types::carries_family`]); an EMPTY list is "nothing was learned about
/// them" rather than "they support nothing", so it refuses nothing — a refusal is grounded in
/// what that service answered.
///
/// The sentence names the type that was asked for and the family its subnets lack. The caller
/// maps it onto its modelled `InvalidVPCNetworkStateFault` (HTTP 400).
pub fn subnet_network_type_rejection(
    network_type: Option<&str>,
    supported: Option<&[String]>,
) -> Option<String> {
    let requested = network_type?;
    let supported = supported.filter(|supported| !supported.is_empty())?;
    let missing = network_type_families(requested)?
        .iter()
        .find(|family| !super::network_types::carries_family(supported, family))?;
    Some(format!(
        "Cannot create Cluster with requested network type:{requested} without subnets with \
         {missing} cidr."
    ))
}

/// How MemoryDB spells the engine a parameter group family belongs to when it states this
/// rule: the service runs a DURABLE build of each engine it offers, and words the pairing
/// refusal with that spelling.
fn durable_engine(engine: &str) -> String {
    format!("durable_{engine}")
}

/// The engine whose settings the parameter group family `family` carries, or `None` when no
/// published engine version belongs to that family's line.
///
/// Resolved against the engine catalog exactly as [`super::family_generation`] resolves a
/// family's generation ([`super::base_parameter_group_family`] maps a variant family onto its
/// line), so the engine a family belongs to and the versions `DescribeEngineVersions` reports
/// for it cannot disagree.
pub fn parameter_group_family_engine(family: &str) -> Option<&'static str> {
    let base = super::base_parameter_group_family(family);
    super::ENGINE_VERSIONS
        .iter()
        .find(|version| version.parameter_group_family() == base)
        .map(|version| version.engine)
}

/// Why the parameter group whose family is `family` is not applicable to a cluster running
/// `engine`, or `None` when it is (and when the request named no engine, which names no engine
/// to compare).
///
/// A parameter group "is compatible with" one family (`ParameterGroup$Family`), and a family
/// covers ONE engine at one major version, so a group of the other engine's family carries
/// settings the cluster's engine does not have: the pairing is refused rather than stored. The
/// caller maps the sentence onto its modelled `InvalidParameterCombinationException` (HTTP
/// 400), which is what the model exposes for a combination of two members it cannot serve.
pub fn parameter_group_engine_rejection(family: &str, engine: Option<&str>) -> Option<String> {
    let engine = engine?;
    let family_engine = parameter_group_family_engine(family)?;
    (family_engine != engine).then(|| {
        format!(
            "{} parameter group is not applicable to engine {}",
            durable_engine(family_engine),
            durable_engine(engine)
        )
    })
}

/// The network types the subnets `stored` names are addressed to carry RIGHT NOW, as the
/// service that owns them reports it.
///
/// A subnet's address families are Amazon EC2's record to change — a block can be associated
/// with a subnet, and disassociated again, long after the subnet group naming it was written
/// — so a cluster write that has to know them asks that service for them instead of trusting
/// the placement the group was stored with ([`super::subnet_placement`]). What was stored is
/// the fallback for the subnets nothing could be learned about, so this reports the same
/// empty list that placement does when no EC2 answered at all, which refuses nothing.
pub async fn current_network_types(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    stored: &[super::StoredSubnet],
) -> Vec<String> {
    let subnet_ids: Vec<String> = stored
        .iter()
        .map(|subnet| subnet.identifier.clone())
        .collect();
    let current =
        super::subnet_placement::current_subnet_network_types(ctx, region, &subnet_ids).await;
    super::group_network_types(&super::network_types::addressed_now(stored, &current))
}
