// SPDX-License-Identifier: CC0-1.0

//! The OCSF EVENT one AWS-vended log record converts to, which is what a transformer's
//! `parseToOCSF` processor produces.
//!
//! `ParseToOCSF` "converts logs into Open Cybersecurity Schema Framework (OCSF) events": the
//! processor names the service that PRODUCED the records (`ParseToOCSF$eventSource`, the model's
//! `EventSource` enum — `CloudTrail | Route53Resolver | VPCFlow | EKSAudit | AWSWAF`) and the
//! schema version to write them under (`ParseToOCSF$ocsfVersion`, `V1.1 | V1.5`), and each
//! record of that source becomes the OCSF event class that source maps onto.
//!
//! The mapping held here is the VPC FLOW LOG record's, whose own layout is published and read
//! in [`super::log_transformer`]: a flow log record states one network connection's endpoints,
//! the traffic over it and whether it was allowed, which is the OCSF **Network Activity** class
//! ([`NETWORK_ACTIVITY_CLASS_UID`]). Every value of the event is taken from the record's own
//! fields — the addresses, ports, protocol, packet and byte counts, the capture window and the
//! action — so a record that states something different converts to an event that says so.
//!
//! The other event sources each map onto a class of their own, from a record layout that is not
//! published beside this model; until one is written down, a processor naming it leaves the
//! event as it found it ([`super::transformer`]) rather than inventing an event nothing derived.

use ::serde_json::{json, Map, Value};

use crate::ops::types::ParseToOCSF;

/// The `EventSource` value naming the VPC flow logs this module converts: "Amazon VPC vended
/// logs" (the model's `EventSource` enum).
const EVENT_SOURCE_VPC_FLOW: &str = "VPCFlow";

/// The OCSF class one VPC flow log record converts to: Network Activity, "activity on the
/// network" — `class_uid` 4001 of the Network Activity category (`category_uid` 4).
const NETWORK_ACTIVITY_CLASS_UID: i64 = 4001;
const NETWORK_ACTIVITY_CLASS_NAME: &str = "Network Activity";
const NETWORK_ACTIVITY_CATEGORY_UID: i64 = 4;

/// The activity one flow log record states: traffic over a connection — `activity_id` 6 of the
/// Network Activity class — and the `type_uid` that class and activity make
/// (`class_uid * 100 + activity_id`).
const TRAFFIC_ACTIVITY_ID: i64 = 6;
const TRAFFIC_ACTIVITY_NAME: &str = "Traffic";
const TRAFFIC_TYPE_UID: i64 = NETWORK_ACTIVITY_CLASS_UID * 100 + TRAFFIC_ACTIVITY_ID;

/// The severity every flow log record carries: a flow log states what a connection did rather
/// than a finding about it, so the event is informational — `severity_id` 1.
const INFORMATIONAL_SEVERITY_ID: i64 = 1;
const INFORMATIONAL_SEVERITY: &str = "Informational";

/// The product the events of this mapping came from: the feature of Amazon VPC that vends flow
/// log records, under the vendor that publishes it.
const PRODUCT_NAME: &str = "Amazon VPC";
const PRODUCT_FEATURE_NAME: &str = "Flowlogs";
const VENDOR_NAME: &str = "AWS";

/// The cloud provider every record of an AWS-vended log type was produced on.
const CLOUD_PROVIDER: &str = "AWS";

/// The OCSF profiles the events of this mapping are written under: they carry the cloud the
/// connection was observed in, the control that observed it, and the date-time rendering every
/// instant of the event is stated a second time in ([`insert_instant`]).
const PROFILES: [&str; 3] = ["cloud", "security_control", "datetime"];

/// What a flow log record's `action` says the connection was, as the OCSF `action` /
/// `action_id` pair: "ACCEPT" for traffic the security groups and network ACLs permitted,
/// "REJECT" for traffic they did not (the published flow log record format), and neither for a
/// record that states no action at all.
const ACTION_ACCEPT: &str = "ACCEPT";
const ACTION_REJECT: &str = "REJECT";
const ACTION_ALLOWED: (&str, i64) = ("Allowed", 1);
const ACTION_DENIED: (&str, i64) = ("Denied", 2);
const ACTION_UNKNOWN: (&str, i64) = ("Unknown", 0);

/// What the control that observed the connection DID with it, as the OCSF `disposition`
/// vocabulary of the security control profile names it — the same outcome the record's own
/// action states, under that vocabulary's own words: traffic the control permitted is
/// "Allowed", traffic it did not is "Blocked", and a record that states no action states no
/// disposition either ([`UNKNOWN_VALUE`]).
const DISPOSITION_ALLOWED: &str = "Allowed";
const DISPOSITION_BLOCKED: &str = "Blocked";

/// The value OCSF carries for a coordinate of the connection a flow log record does not state:
/// the direction it was observed in and the boundary it crossed are not fields of the record.
///
/// An enumerated member of OCSF carries `99` — the schema's OTHER — where the source states a
/// value the enumeration does not hold, and that is what a mapping with no field to read writes
/// for one; the NAME beside such an id is the unknown one, since the record names nothing. A
/// member that is not enumerated is written as an explicit null instead ([`UNMAPPED_VALUE`]):
/// the document states every member of the class, so a reader can tell a member the source does
/// not state from one the mapping forgot.
const UNKNOWN_VALUE: &str = "Unknown";
const OTHER_ID: i64 = 99;

/// What a member of the event carries when the source has no field for it at all: an explicit
/// null, written rather than left out.
const UNMAPPED_VALUE: Value = Value::Null;

/// How many milliseconds one second of a flow log record's capture window is: the record states
/// `start` and `end` in epoch SECONDS, while OCSF states every instant in epoch milliseconds.
const MILLIS_PER_SECOND: i64 = 1_000;

/// The OCSF event one record of `processor`'s event source converts to, as the members of the
/// JSON object the transformed event becomes — or `None` for a record this mapping cannot read
/// as one of that source, and for an event source whose record layout is not published beside
/// this model (see the module docs), which leaves the event as the pipeline found it.
#[must_use]
pub fn event(processor: &ParseToOCSF, record: &str) -> Option<Map<String, Value>> {
    if processor.event_source != EVENT_SOURCE_VPC_FLOW {
        return None;
    }
    vpc_flow_network_activity(record, &schema_version(&processor.ocsf_version))
}

/// The OCSF SCHEMA version an event is written under, as the schema itself names a release:
/// `ParseToOCSF$ocsfVersion` is "which version of the OCSF schema to use for the transformed
/// log events", one of the model's `OCSFVersion` values (`V1.1`, `V1.5`), which name the
/// schema's own `major.minor.patch` releases.
fn schema_version(ocsf_version: &str) -> String {
    let named = ocsf_version
        .trim()
        .trim_start_matches(['V', 'v'])
        .to_string();
    if named.is_empty() {
        return String::new();
    }
    // A version naming a `major.minor` release names its first patch release of the schema.
    if named.split('.').count() == 2 {
        return format!("{named}.0");
    }
    named
}

/// One VPC flow log record as an OCSF Network Activity event.
///
/// The record's fields are read through the published layout ([`super::log_transformer`]), and
/// every member below is derived from them: the endpoints and their ports, the protocol the
/// connection ran, the packets and bytes it carried, the window it was captured over, the
/// action taken on it, the account it was observed in and the network interface it crossed. A
/// record stating none of those fields is no flow log record, and converts to nothing.
fn vpc_flow_network_activity(record: &str, schema_version: &str) -> Option<Map<String, Value>> {
    let fields: Map<String, Value> = super::log_transformer::vpc_flow_log_fields(record)
        .into_iter()
        .map(|(name, value)| (name.to_string(), value))
        .collect();
    if fields.is_empty() {
        return None;
    }
    // A field the record did not state carries no text: the record "displays a '-' symbol"
    // for one it could not compute, and the reading above leaves such a field OUT, so a member
    // of the event that would state it is written as the explicit null the document states for
    // a member nothing was read for ([`UNMAPPED_VALUE`]).
    let text = |name: &str| -> Option<String> {
        fields.get(name).and_then(|value| match value {
            Value::String(held) => Some(held.clone()),
            Value::Null => None,
            other => Some(other.to_string()),
        })
    };
    let number = |name: &str| -> Option<i64> { fields.get(name).and_then(Value::as_i64) };

    let interface = text("interfaceId");
    let source_address = text("srcAddr");
    let destination_address = text("dstAddr");
    let (action, action_id) = match text("action").as_deref() {
        Some(ACTION_ACCEPT) => ACTION_ALLOWED,
        Some(ACTION_REJECT) => ACTION_DENIED,
        _ => ACTION_UNKNOWN,
    };
    let disposition = match text("action").as_deref() {
        Some(ACTION_ACCEPT) => DISPOSITION_ALLOWED,
        Some(ACTION_REJECT) => DISPOSITION_BLOCKED,
        _ => UNKNOWN_VALUE,
    };
    // The record's window is in epoch seconds; an OCSF instant is in epoch milliseconds, and
    // the event's own `time` is when the capture window CLOSED.
    let start_time = number("start").map(|seconds| seconds.saturating_mul(MILLIS_PER_SECOND));
    let end_time = number("end").map(|seconds| seconds.saturating_mul(MILLIS_PER_SECOND));
    let time = end_time.or(start_time);

    // Written in the order the mapping states the event's members in: what class of event it is,
    // where it came from, the connection and what it carried, when it happened and what was done
    // with it (`serde_json` keeps the order the members are written in here).
    let mut event = Map::new();
    event.insert(
        "metadata".to_string(),
        metadata(text("version"), schema_version),
    );
    event.insert("class_name".to_string(), json!(NETWORK_ACTIVITY_CLASS_NAME));
    event.insert("class_uid".to_string(), json!(NETWORK_ACTIVITY_CLASS_UID));
    event.insert(
        "category_name".to_string(),
        json!(NETWORK_ACTIVITY_CLASS_NAME),
    );
    event.insert(
        "category_uid".to_string(),
        json!(NETWORK_ACTIVITY_CATEGORY_UID),
    );
    event.insert(
        "severity_id".to_string(),
        json!(INFORMATIONAL_SEVERITY_ID),
    );
    event.insert("severity".to_string(), json!(INFORMATIONAL_SEVERITY));
    event.insert("cloud".to_string(), cloud(text("accountId")));
    event.insert(
        "observables".to_string(),
        Value::Array(observables(
            source_address.as_deref(),
            destination_address.as_deref(),
        )),
    );
    // The network interface the record names is the interface the traffic was CAPTURED on, which
    // belongs to the end the flow was observed at — the source — so only that endpoint carries
    // it and the remote end's is the explicit null: the record names no interface of the far
    // side, and attributing this one to it would claim the remote end is on an interface of this
    // account.
    event.insert(
        "src_endpoint".to_string(),
        endpoint(source_address.clone(), number("srcPort"), interface),
    );
    event.insert(
        "dst_endpoint".to_string(),
        endpoint(destination_address.clone(), number("dstPort"), None),
    );
    event.insert(
        "connection_info".to_string(),
        connection_info(number("protocol")),
    );
    event.insert(
        "status_code".to_string(),
        text("logStatus").map_or(UNMAPPED_VALUE, |status| json!(status)),
    );
    event.insert(
        "traffic".to_string(),
        traffic(number("packets"), number("bytes")),
    );
    insert_instant(&mut event, "time", time);
    insert_instant(&mut event, "start_time", start_time);
    // The window's close is stated date-time first, which is the order the mapping writes that
    // one instant's pair in.
    insert_instant_rendered_first(&mut event, "end_time", end_time);
    event.insert("activity_name".to_string(), json!(TRAFFIC_ACTIVITY_NAME));
    event.insert("activity_id".to_string(), json!(TRAFFIC_ACTIVITY_ID));
    event.insert("action".to_string(), json!(action));
    event.insert("action_id".to_string(), json!(action_id));
    event.insert("disposition".to_string(), json!(disposition));
    event.insert(
        "type_name".to_string(),
        json!(format!("{NETWORK_ACTIVITY_CLASS_NAME}: {TRAFFIC_ACTIVITY_NAME}")),
    );
    event.insert("type_uid".to_string(), json!(TRAFFIC_TYPE_UID));
    // "unmapped": what the source stated and the class has no member for. The default record
    // format states nothing outside the mapping, so the member is the explicit null rather
    // than an object of leftovers.
    event.insert("unmapped".to_string(), UNMAPPED_VALUE);
    Some(event)
}

/// The cloud the connection was observed in: the provider, the account the flow log record
/// names as the owner of the interface it crossed, and the Region and availability zone it was
/// observed in — which the default record format states no field for, so each is the explicit
/// null the document states for an unmapped member ([`UNMAPPED_VALUE`]).
fn cloud(account_id: Option<String>) -> Value {
    let mut cloud = Map::new();
    cloud.insert(
        "account".to_string(),
        account_id.map_or(UNMAPPED_VALUE, |account_id| json!({"uid": account_id})),
    );
    cloud.insert("region".to_string(), UNMAPPED_VALUE);
    cloud.insert("zone".to_string(), UNMAPPED_VALUE);
    cloud.insert("provider".to_string(), json!(CLOUD_PROVIDER));
    Value::Object(cloud)
}

/// What the record states about the CONNECTION itself: the protocol number it ran over.
///
/// Everything else the class carries about a connection is a field the default flow log record
/// format does not have — the TCP flags set on it, the IP version its endpoints are addressed
/// by, the boundary it crossed and the direction it was observed in — so each is written as the
/// value a member nothing was read for carries: an explicit null, and OCSF's OTHER
/// ([`OTHER_ID`]) for the two that are enumerated. The IP version in particular is NOT derived
/// from the addresses: the record states no `protocol_ver` field, and a mapping states what the
/// source says rather than what can be inferred from it.
fn connection_info(protocol: Option<i64>) -> Value {
    let mut info = Map::new();
    info.insert(
        "protocol_num".to_string(),
        protocol.map_or(UNMAPPED_VALUE, |protocol| json!(protocol)),
    );
    info.insert("tcp_flags".to_string(), UNMAPPED_VALUE);
    info.insert("protocol_ver".to_string(), UNMAPPED_VALUE);
    info.insert("boundary".to_string(), UNMAPPED_VALUE);
    info.insert("boundary_id".to_string(), json!(OTHER_ID));
    info.insert("direction".to_string(), json!(UNKNOWN_VALUE));
    info.insert("direction_id".to_string(), json!(OTHER_ID));
    Value::Object(info)
}

/// One end of the connection: the port it ran over, the service behind it, its own address, the
/// address the record states for that end and the network interface the traffic crossed there.
///
/// The address the record states is the one the traffic was seen at on the interface, which is
/// an INTERMEDIATE address of the connection: the end's own `ip` is the packet-level address of
/// the original source or final destination, a field the default record format does not carry,
/// so `ip` is the explicit null and the address the record does state travels as the one
/// intermediate address observed. The service behind the end is no field of the record either.
///
/// `interface` is the interface THIS end was observed on, and `None` for an end the record names
/// no interface of — which is every far end, since a flow log record names one interface and it
/// is the one the flow was captured on.
fn endpoint(address: Option<String>, port: Option<i64>, interface: Option<String>) -> Value {
    let mut endpoint = Map::new();
    endpoint.insert(
        "port".to_string(),
        port.map_or(UNMAPPED_VALUE, |port| json!(port)),
    );
    endpoint.insert("svc_name".to_string(), UNMAPPED_VALUE);
    endpoint.insert("ip".to_string(), UNMAPPED_VALUE);
    endpoint.insert(
        "intermediate_ips".to_string(),
        address.map_or(UNMAPPED_VALUE, |address| json!([address])),
    );
    endpoint.insert(
        "interface_uid".to_string(),
        interface.map_or(UNMAPPED_VALUE, |interface| json!(interface)),
    );
    Value::Object(endpoint)
}

/// Where the event came from: the product that vended the record, the version of the record
/// format it was vended in, the profiles the event is written under and the OCSF schema release
/// it is written to.
fn metadata(record_version: Option<String>, schema_version: &str) -> Value {
    let mut product = Map::new();
    product.insert("name".to_string(), json!(PRODUCT_NAME));
    product.insert("feature".to_string(), json!({"name": PRODUCT_FEATURE_NAME}));
    product.insert("vendor_name".to_string(), json!(VENDOR_NAME));
    product.insert(
        "version".to_string(),
        record_version.map_or(UNMAPPED_VALUE, |record_version| json!(record_version)),
    );
    json!({
        "product": Value::Object(product),
        "profiles": PROFILES.iter().map(|profile| json!(profile)).collect::<Vec<Value>>(),
        "version": schema_version,
    })
}

/// The OCSF type of an observable that is an IP address, as the schema's observable type
/// vocabulary names it.
const OBSERVABLE_IP_ADDRESS: (&str, i64) = ("IP Address", 2);

/// The values of the event worth observing on their own: the two addresses the connection ran
/// between, each named by the member of the event that carries it — the intermediate address
/// LIST of each end ([`endpoint`]), since that is where the address the record states travels,
/// so the name ends in the `[]` OCSF writes after a member that is a list. They are observed in
/// the order of those member paths, the far end's before the near one's.
fn observables(source_address: Option<&str>, destination_address: Option<&str>) -> Vec<Value> {
    let (type_name, type_id) = OBSERVABLE_IP_ADDRESS;
    [
        ("dst_endpoint.intermediate_ips[]", destination_address),
        ("src_endpoint.intermediate_ips[]", source_address),
    ]
    .into_iter()
    .filter_map(|(name, value)| {
        value.map(|value| {
            json!({
                "name": name,
                "value": value,
                "type": type_name,
                "type_id": type_id,
            })
        })
    })
    .collect()
}

/// What the connection carried over the capture window: the packets and the bytes the record
/// counted, each the explicit null where the record counted neither.
fn traffic(packets: Option<i64>, bytes: Option<i64>) -> Value {
    let mut traffic = Map::new();
    traffic.insert(
        "packets".to_string(),
        packets.map_or(UNMAPPED_VALUE, |packets| json!(packets)),
    );
    traffic.insert(
        "bytes".to_string(),
        bytes.map_or(UNMAPPED_VALUE, |bytes| json!(bytes)),
    );
    Value::Object(traffic)
}

/// Write one instant of the event: the epoch milliseconds under `member`, and the same instant
/// as a date-time under `<member>_dt`, which is the pair the date-time profile states every
/// instant as. An instant the record does not state is written as the explicit null under both.
fn insert_instant(event: &mut Map<String, Value>, member: &str, millis: Option<i64>) {
    let Some(millis) = millis else {
        event.insert(member.to_string(), UNMAPPED_VALUE);
        event.insert(format!("{member}_dt"), UNMAPPED_VALUE);
        return;
    };
    event.insert(member.to_string(), json!(millis));
    event.insert(
        format!("{member}_dt"),
        date_time(millis).map_or(UNMAPPED_VALUE, |rendered| json!(rendered)),
    );
}

/// The same pair, written date-time FIRST — the order the mapping states the close of the
/// capture window in, which is recorded behaviour: the transformed message AWS answers for a
/// flow log record states `end_time_dt` ahead of `end_time`, where it states `time` and
/// `start_time` ahead of their own renderings. One instant either way ([`insert_instant`] writes
/// the same two members from the same value), so only where they stand differs.
fn insert_instant_rendered_first(event: &mut Map<String, Value>, member: &str, millis: Option<i64>) {
    let mut pair = Map::new();
    insert_instant(&mut pair, member, millis);
    for name in [format!("{member}_dt"), member.to_string()] {
        let value = pair.get(&name).cloned().unwrap_or(UNMAPPED_VALUE);
        event.insert(name, value);
    }
}

/// One instant as an OCSF date-time: the UTC calendar instant in RFC 3339, to the millisecond.
fn date_time(millis: i64) -> Option<String> {
    ::chrono::DateTime::<::chrono::Utc>::from_timestamp_millis(millis)
        .map(|instant| instant.to_rfc3339_opts(::chrono::SecondsFormat::Millis, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `parseToOCSF` processor over one event source, at one schema version.
    fn processor(event_source: &str, ocsf_version: &str) -> ParseToOCSF {
        ParseToOCSF {
            source: None,
            event_source: event_source.to_string(),
            ocsf_version: ocsf_version.to_string(),
            mapping_version: None,
        }
    }

    /// The OCSF event one record converts to, as a document.
    fn converted(record: &str) -> Value {
        let members = event(&processor(EVENT_SOURCE_VPC_FLOW, "V1.1"), record)
            .unwrap_or_else(|| panic!("case {record:?}: a flow log record converts to an event"));
        Value::Object(members)
    }

    /// One row of the table below: the case, the record it converts, and the
    /// `action`/`action_id` pair the record's own action states.
    type Row = (&'static str, &'static str, (&'static str, i64));

    /// RULE: a VPC flow log record converts to the OCSF Network Activity event the record
    /// states — its endpoints, protocol, traffic counts, capture window and action — with every
    /// member of the class the record states no field for carried as an explicit null (and as
    /// OCSF's OTHER where that member is enumerated), rather than being carried through
    /// unchanged or left out.
    ///
    /// The table spans what the rule generalises over: the action taken on the connection
    /// (accepted, rejected, and a record that states none), both IP versions, a record that
    /// states no address at all, and records whose counts and ports differ from one another's.
    #[test]
    fn a_flow_log_record_converts_to_the_network_activity_event_it_states() {
        let rows: [Row; 4] = [
            (
                "accepted IPv4 traffic",
                "2 000000000000 eni-0a1b2c3d4e5f60718 192.0.2.10 198.51.100.20 49152 443 6 10 \
                 840 1795470000 1795470060 ACCEPT OK",
                ACTION_ALLOWED,
            ),
            (
                "rejected IPv4 traffic",
                "2 000000000000 eni-1 203.0.113.5 192.0.2.77 1024 22 6 1 40 1700000000 \
                 1700000060 REJECT OK",
                ACTION_DENIED,
            ),
            (
                "accepted IPv6 traffic",
                "2 000000000000 eni-2 2001:db8::1 2001:db8::2 51000 80 17 7 512 1700000100 \
                 1700000160 ACCEPT OK",
                ACTION_ALLOWED,
            ),
            (
                "a record that computed no action",
                "2 000000000000 eni-3 - - - - - - - 1700000200 1700000260 - NODATA",
                ACTION_UNKNOWN,
            ),
        ];
        for (case, record, (action, action_id)) in rows {
            let event = converted(record);
            let carried = super::super::log_transformer::vpc_flow_log_fields(record);
            let field = |name: &str| -> Option<Value> {
                carried
                    .iter()
                    .find(|(held, _)| *held == name)
                    .map(|(_, value)| value.clone())
            };
            // The class, the activity and the category the conversion lands in.
            for (member, expected) in [
                ("class_uid", json!(NETWORK_ACTIVITY_CLASS_UID)),
                ("class_name", json!(NETWORK_ACTIVITY_CLASS_NAME)),
                ("category_uid", json!(NETWORK_ACTIVITY_CATEGORY_UID)),
                ("activity_id", json!(TRAFFIC_ACTIVITY_ID)),
                ("activity_name", json!(TRAFFIC_ACTIVITY_NAME)),
                ("type_uid", json!(TRAFFIC_TYPE_UID)),
                ("severity_id", json!(INFORMATIONAL_SEVERITY_ID)),
                ("action", json!(action)),
                ("action_id", json!(action_id)),
                ("unmapped", Value::Null),
            ] {
                assert_eq!(
                    event.get(member),
                    Some(&expected),
                    "case {case}: {member} is {expected}, got {event}"
                );
            }
            // The product the record was vended by, and the schema release it is written to.
            assert_eq!(
                event.pointer("/metadata/product/name"),
                Some(&json!(PRODUCT_NAME)),
                "case {case}: the product is {PRODUCT_NAME}, got {event}"
            );
            assert_eq!(
                event.pointer("/metadata/product/feature/name"),
                Some(&json!(PRODUCT_FEATURE_NAME)),
                "case {case}: the feature is {PRODUCT_FEATURE_NAME}, got {event}"
            );
            assert_eq!(
                event.pointer("/metadata/product/vendor_name"),
                Some(&json!(VENDOR_NAME)),
                "case {case}: the vendor is {VENDOR_NAME}, got {event}"
            );
            assert_eq!(
                event.pointer("/metadata/version"),
                Some(&json!("1.1.0")),
                "case {case}: the schema release is the one asked for, got {event}"
            );
            assert_eq!(
                event.pointer("/cloud/provider"),
                Some(&json!(CLOUD_PROVIDER)),
                "case {case}: the provider is {CLOUD_PROVIDER}, got {event}"
            );
            assert_eq!(
                event.pointer("/cloud/account/uid").cloned(),
                field("accountId"),
                "case {case}: the account is the record's own, got {event}"
            );
            assert_eq!(
                event.pointer("/connection_info/protocol_num").cloned(),
                Some(field("protocol").unwrap_or(Value::Null)),
                "case {case}: the protocol number is the record's own, got {event}"
            );
            // The members of the connection the record states no field for: an explicit null,
            // and OCSF's OTHER where the member is enumerated — the IP VERSION among them,
            // which is not inferred from the addresses.
            for (member, expected) in [
                ("/connection_info/protocol_ver", Value::Null),
                ("/connection_info/tcp_flags", Value::Null),
                ("/connection_info/boundary", Value::Null),
                ("/connection_info/boundary_id", json!(OTHER_ID)),
                ("/connection_info/direction", json!(UNKNOWN_VALUE)),
                ("/connection_info/direction_id", json!(OTHER_ID)),
                ("/cloud/region", Value::Null),
                ("/cloud/zone", Value::Null),
                ("/src_endpoint/ip", Value::Null),
                ("/dst_endpoint/ip", Value::Null),
                ("/src_endpoint/svc_name", Value::Null),
                ("/dst_endpoint/svc_name", Value::Null),
            ] {
                assert_eq!(
                    event.pointer(member),
                    Some(&expected),
                    "case {case}: {member} is {expected}, got {event}"
                );
            }
            assert_eq!(
                event.pointer("/connection_info/protocol_ver_id"),
                None,
                "case {case}: the class carries no protocol_ver_id, got {event}"
            );
            // The addresses the record states travel as the INTERMEDIATE addresses of each
            // end, and the ports and counts are the record's own.
            for (member, held) in [
                ("/src_endpoint/intermediate_ips/0", "srcAddr"),
                ("/dst_endpoint/intermediate_ips/0", "dstAddr"),
            ] {
                assert_eq!(
                    event.pointer(member).cloned(),
                    field(held),
                    "case {case}: {member} is the record's {held}, got {event}"
                );
            }
            for (member, held) in [
                ("/src_endpoint/port", "srcPort"),
                ("/dst_endpoint/port", "dstPort"),
                ("/traffic/packets", "packets"),
                ("/traffic/bytes", "bytes"),
            ] {
                assert_eq!(
                    event.pointer(member).cloned(),
                    Some(field(held).unwrap_or(Value::Null)),
                    "case {case}: {member} is the record's {held}, got {event}"
                );
            }
            let seconds = |name: &str| -> Option<Value> {
                field(name)
                    .and_then(|value| value.as_i64())
                    .map(|value| json!(value * MILLIS_PER_SECOND))
            };
            for (member, held) in [("start_time", "start"), ("end_time", "end"), ("time", "end")] {
                assert_eq!(
                    event.get(member).cloned(),
                    seconds(held),
                    "case {case}: {member} is the record's {held} in epoch milliseconds, got \
                     {event}"
                );
                // Every instant is stated twice: in milliseconds and as a date-time.
                assert!(
                    event
                        .get(format!("{member}_dt"))
                        .and_then(Value::as_str)
                        .is_some_and(|rendered| rendered.ends_with('Z')),
                    "case {case}: {member}_dt is the same instant as a date-time, got {event}"
                );
            }
            assert_eq!(
                event.get("status_code").cloned(),
                Some(field("logStatus").unwrap_or(Value::Null)),
                "case {case}: the status code is the record's log status, got {event}"
            );
            // The addresses the connection ran between are observables of the event, named by
            // the member that carries them — the intermediate address list of each end.
            let observed: Vec<Value> = event
                .get("observables")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            for (name, held) in [
                ("src_endpoint.intermediate_ips[]", "srcAddr"),
                ("dst_endpoint.intermediate_ips[]", "dstAddr"),
            ] {
                let expected = field(held);
                let found = observed
                    .iter()
                    .find(|observable| observable.get("name") == Some(&json!(name)))
                    .and_then(|observable| observable.get("value"))
                    .cloned();
                assert_eq!(
                    found, expected,
                    "case {case}: {name} is observed as the record's {held}, got {event}"
                );
            }
            // The interface the record names is the one the flow was captured on, so the SOURCE
            // end carries it and the far end carries none.
            assert_eq!(
                event.pointer("/src_endpoint/interface_uid").cloned(),
                Some(field("interfaceId").unwrap_or(Value::Null)),
                "case {case}: the source end is on the record's own interface, got {event}"
            );
            assert_eq!(
                event.pointer("/dst_endpoint/interface_uid"),
                Some(&Value::Null),
                "case {case}: the far end is on no interface the record names, got {event}"
            );
            // What the control did with the connection, under the schema's own vocabulary.
            assert_eq!(
                event.get("disposition"),
                Some(&json!(match action {
                    "Allowed" => DISPOSITION_ALLOWED,
                    "Denied" => DISPOSITION_BLOCKED,
                    _ => UNKNOWN_VALUE,
                })),
                "case {case}: the disposition is the outcome the record states, got {event}"
            );
            // And the class carries no member this mapping invented beside the recorded set.
            assert_eq!(
                event.get("duration"),
                None,
                "case {case}: the event states no duration, got {event}"
            );
            // And the event is no echo of the record it converted.
            assert!(
                !event.to_string().contains(record.trim()),
                "case {case}: the event is the conversion and not the input line, got {event}"
            );
        }
    }

    /// RULE: the event is written to the OCSF schema release the processor asks for, and an
    /// event source whose record layout is not published converts to nothing at all.
    #[test]
    fn the_processor_decides_the_schema_release_and_the_source_it_reads() {
        const RECORD: &str = "2 000000000000 eni-4 192.0.2.1 192.0.2.2 1 2 6 3 4 1700000000 \
                              1700000060 ACCEPT OK";
        // Both values of the model's `OCSFVersion` enum, and the schema release each names.
        for (asked, expected) in [("V1.1", "1.1.0"), ("V1.5", "1.5.0")] {
            let members = event(&processor(EVENT_SOURCE_VPC_FLOW, asked), RECORD)
                .unwrap_or_else(|| panic!("case {asked}: the record converts to an event"));
            let event = Value::Object(members);
            assert_eq!(
                event.pointer("/metadata/version"),
                Some(&json!(expected)),
                "case {asked}: the event is written to {expected}, got {event}"
            );
        }
        // Every other value of the model's `EventSource` enum reads a record layout that is
        // not published beside this model, so nothing is converted for one.
        for source in ["CloudTrail", "Route53Resolver", "EKSAudit", "AWSWAF"] {
            let converted = event(&processor(source, "V1.1"), RECORD);
            assert!(
                converted.is_none(),
                "case {source}: no event is derived for an unpublished layout, got {converted:?}"
            );
        }
        // A message that is no record of the source converts to nothing either.
        for record in ["", "   "] {
            let converted = event(&processor(EVENT_SOURCE_VPC_FLOW, "V1.1"), record);
            assert!(
                converted.is_none(),
                "case {record:?}: no event is derived from a message that states no field, got \
                 {converted:?}"
            );
        }
    }
}
