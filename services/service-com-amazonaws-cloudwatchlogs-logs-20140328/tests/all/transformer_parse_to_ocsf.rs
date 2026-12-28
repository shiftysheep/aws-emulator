// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `parseToOCSF` processor of a log transformer.
//!
//! RULE: `parseToOCSF` "converts logs into Open Cybersecurity Schema Framework (OCSF) events" —
//! so a record of the service its `eventSource` names is CONVERTED into the OCSF event class
//! that source maps onto, written to the schema release its `ocsfVersion` names, with every
//! value of the event taken from the record's own fields and every member of the class the
//! record states no field for carried as an explicit null (and as OCSF's OTHER, `99`, where that
//! member is enumerated). A VPC flow log record states one network connection, so it converts to
//! the OCSF **Network Activity** event (`class_uid` 4001, `category_uid` 4, `type_uid` 400106)
//! rather than being carried through as the input line.
//!
//! The address a flow log record states for each end is the address the traffic was seen at on
//! the interface, which is an INTERMEDIATE address of the connection: the end's own `ip` is the
//! packet-level address of the original source or final destination, a field the default record
//! format does not carry, so the conversion states the record's address under
//! `intermediate_ips` and leaves `ip` null. The INTERFACE the record names is the one the flow
//! was captured on, which belongs to the end it was observed at, so the source endpoint carries
//! it and the far end's `interface_uid` is null.
//!
//! The table spans what the rule generalises over: the action the record states (accepted,
//! rejected, and a record that computed none), both IP versions, records whose ports, counts
//! and capture windows differ, and both values of the model's `OCSFVersion` enum.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a response
//! that is not computed by the handler cannot pass.

use serde_json::{json, Value};

use crate::harness::Logs;

/// The operation the pipeline is run through: it answers the version the pipeline produced of
/// every event handed to it, which is the transformation an ingest of the same event stores.
const TEST_TRANSFORMER: &str = "TestTransformer";

/// The `EventSource` value naming VPC flow logs, and the schema versions `OCSFVersion` names.
const VPC_FLOW: &str = "VPCFlow";
const OCSF_V1_1: &str = "V1.1";
const OCSF_V1_5: &str = "V1.5";

/// One row: the case, the flow log record handed in, and what the conversion must state for it.
struct Row {
    case: &'static str,
    record: &'static str,
    /// The `action` / `action_id` pair the record's own action converts to, and the
    /// `disposition` the control's outcome is stated as beside it.
    action: (&'static str, i64),
    disposition: &'static str,
    /// The network interface the record names, which is the one the flow was captured on.
    interface: &'static str,
    /// The addresses and ports of the two endpoints, and the traffic counts, as the record
    /// states them — `None` for a field the record reports no value for.
    source: (Option<&'static str>, Option<i64>),
    destination: (Option<&'static str>, Option<i64>),
    traffic: (Option<i64>, Option<i64>),
    /// The capture window, in the epoch SECONDS the record states it in.
    window: (i64, i64),
}

/// The records every case converts: the default flow log format, "version account-id
/// interface-id srcaddr dstaddr srcport dstport protocol packets bytes start end action
/// log-status".
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "accepted IPv4 traffic",
            record: "2 000000000000 eni-0a1b2c3d4e5f60718 192.0.2.10 198.51.100.20 49152 443 6 \
                     10 840 1795470000 1795470060 ACCEPT OK",
            action: ("Allowed", 1),
            disposition: "Allowed",
            interface: "eni-0a1b2c3d4e5f60718",
            source: (Some("192.0.2.10"), Some(49_152)),
            destination: (Some("198.51.100.20"), Some(443)),
            traffic: (Some(10), Some(840)),
            window: (1_795_470_000, 1_795_470_060),
        },
        Row {
            case: "rejected IPv4 traffic over another port and count",
            record: "2 000000000000 eni-1 203.0.113.5 192.0.2.77 1024 22 6 1 40 1700000000 \
                     1700000600 REJECT OK",
            action: ("Denied", 2),
            disposition: "Blocked",
            interface: "eni-1",
            source: (Some("203.0.113.5"), Some(1_024)),
            destination: (Some("192.0.2.77"), Some(22)),
            traffic: (Some(1), Some(40)),
            window: (1_700_000_000, 1_700_000_600),
        },
        Row {
            case: "accepted IPv6 UDP traffic",
            record: "2 000000000000 eni-2 2001:db8::1 2001:db8::2 51000 80 17 7 512 1700000100 \
                     1700000160 ACCEPT OK",
            action: ("Allowed", 1),
            disposition: "Allowed",
            interface: "eni-2",
            source: (Some("2001:db8::1"), Some(51_000)),
            destination: (Some("2001:db8::2"), Some(80)),
            traffic: (Some(7), Some(512)),
            window: (1_700_000_100, 1_700_000_160),
        },
        Row {
            case: "a record that computed no connection at all",
            record: "2 000000000000 eni-3 - - - - - - - 1700000200 1700000260 - NODATA",
            action: ("Unknown", 0),
            disposition: "Unknown",
            interface: "eni-3",
            source: (None, None),
            destination: (None, None),
            traffic: (None, None),
            window: (1_700_000_200, 1_700_000_260),
        },
    ]
}

/// The transformed version of `record`, as the document the conversion produced.
async fn converted(logs: &Logs, case: &str, record: &str, ocsf_version: &str) -> Value {
    let answered = logs
        .ok(
            TEST_TRANSFORMER,
            &json!({
                "transformerConfig": [
                    {"parseToOCSF": {"eventSource": VPC_FLOW, "ocsfVersion": ocsf_version}},
                ],
                "logEventMessages": [record],
            }),
        )
        .await;
    let member = answered["transformedLogs"][0].clone();
    assert_eq!(
        member["eventMessage"].as_str(),
        Some(record),
        "case {case}: the original version is the record handed in, got {answered}"
    );
    let text = member["transformedEventMessage"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: a transformed message is text, got {answered}"));
    serde_json::from_str(text)
        .unwrap_or_else(|_| panic!("case {case}: the transformed event is a document, got {text}"))
}

/// A VPC flow log record converts to the OCSF Network Activity event it states, rather than
/// being answered as the input line.
#[tokio::test]
async fn a_vpc_flow_record_converts_to_an_ocsf_network_activity_event() {
    let logs = Logs::new();
    for row in rows() {
        let case = row.case;
        let event = converted(&logs, case, row.record, OCSF_V1_1).await;

        // It is a conversion and not an echo: the input line is nowhere in what came back.
        assert!(
            !event.to_string().contains(row.record.trim()),
            "case {case}: expected the OCSF event, got the input line back: {event}"
        );

        // The class, category, activity and type the conversion lands in, and the severity of
        // an event that states what a connection did.
        for (member, expected) in [
            ("class_uid", json!(4001)),
            ("class_name", json!("Network Activity")),
            ("category_uid", json!(4)),
            ("activity_id", json!(6)),
            ("activity_name", json!("Traffic")),
            ("type_uid", json!(400_106)),
            ("severity_id", json!(1)),
            ("action", json!(row.action.0)),
            ("action_id", json!(row.action.1)),
        ] {
            assert_eq!(
                event.get(member),
                Some(&expected),
                "case {case}: {member} is {expected}, got {event}"
            );
        }

        // The product the record was vended by, and the cloud it was observed in — whose
        // Region and zone the default record format states no field for.
        for (path, expected) in [
            ("/metadata/product/name", json!("Amazon VPC")),
            ("/metadata/product/feature/name", json!("Flowlogs")),
            ("/metadata/product/vendor_name", json!("AWS")),
            ("/metadata/product/version", json!("2")),
            ("/metadata/version", json!("1.1.0")),
            ("/cloud/provider", json!("AWS")),
            ("/cloud/account/uid", json!("000000000000")),
            ("/cloud/region", Value::Null),
            ("/cloud/zone", Value::Null),
            ("/unmapped", Value::Null),
        ] {
            assert_eq!(
                event.pointer(path),
                Some(&expected),
                "case {case}: {path} is {expected}, got {event}"
            );
        }

        // The members of the connection the record states no field for: an explicit null, and
        // OCSF's OTHER where the member is enumerated — the IP VERSION among them, which the
        // conversion does not infer from the addresses.
        for (path, expected) in [
            ("/connection_info/protocol_ver", Value::Null),
            ("/connection_info/tcp_flags", Value::Null),
            ("/connection_info/boundary", Value::Null),
            ("/connection_info/boundary_id", json!(99)),
            ("/connection_info/direction", json!("Unknown")),
            ("/connection_info/direction_id", json!(99)),
            ("/src_endpoint/ip", Value::Null),
            ("/dst_endpoint/ip", Value::Null),
            ("/src_endpoint/svc_name", Value::Null),
            ("/dst_endpoint/svc_name", Value::Null),
        ] {
            assert_eq!(
                event.pointer(path),
                Some(&expected),
                "case {case}: {path} is {expected}, got {event}"
            );
        }
        assert_eq!(
            event.pointer("/connection_info/protocol_ver_id"),
            None,
            "case {case}: the class carries no protocol_ver_id, got {event}"
        );

        // The endpoints, their ports and the traffic counts, each the record's own — the
        // address under the member that carries it, and a field the record reports no value
        // for as the explicit null.
        let expected_members: [(&str, Value); 6] = [
            (
                "/src_endpoint/intermediate_ips",
                row.source.0.map_or(Value::Null, |ip| json!([ip])),
            ),
            (
                "/src_endpoint/port",
                row.source.1.map_or(Value::Null, |port| json!(port)),
            ),
            (
                "/dst_endpoint/intermediate_ips",
                row.destination.0.map_or(Value::Null, |ip| json!([ip])),
            ),
            (
                "/dst_endpoint/port",
                row.destination.1.map_or(Value::Null, |port| json!(port)),
            ),
            (
                "/traffic/packets",
                row.traffic.0.map_or(Value::Null, |count| json!(count)),
            ),
            (
                "/traffic/bytes",
                row.traffic.1.map_or(Value::Null, |count| json!(count)),
            ),
        ];
        for (path, expected) in expected_members {
            assert_eq!(
                event.pointer(path),
                Some(&expected),
                "case {case}: {path} is the record's own value ({expected:?}), got {event}"
            );
        }

        // The capture window, stated in the epoch MILLISECONDS OCSF carries an instant in,
        // each instant beside the same instant as a date-time.
        for (member, seconds) in [
            ("start_time", row.window.0),
            ("end_time", row.window.1),
            ("time", row.window.1),
        ] {
            assert_eq!(
                event.get(member),
                Some(&json!(seconds * 1_000)),
                "case {case}: {member} is the record's instant in epoch milliseconds, got {event}"
            );
            let rendered = event
                .get(format!("{member}_dt"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            assert!(
                rendered.ends_with('Z') && rendered.contains('T'),
                "case {case}: {member}_dt is that instant as a date-time, got {rendered:?}"
            );
        }

        // The addresses the connection ran between are the event's observables, named by the
        // member that carries them — the intermediate address LIST of each end, so the name ends
        // in the `[]` OCSF writes after a list member.
        let observed: Vec<Value> = event
            .get("observables")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for (name, address) in [
            ("src_endpoint.intermediate_ips[]", row.source.0),
            ("dst_endpoint.intermediate_ips[]", row.destination.0),
        ] {
            let found = observed
                .iter()
                .find(|observable| observable.get("name") == Some(&json!(name)))
                .and_then(|observable| observable.get("value"))
                .and_then(Value::as_str);
            assert_eq!(
                found, address,
                "case {case}: {name} is observed as the record's own address, got {event}"
            );
        }

        // The interface the record names is the one the flow was CAPTURED on, which belongs to
        // the end it was observed at: the source end carries it and the far end carries none, so
        // the remote address is never attributed to an interface of this account.
        assert_eq!(
            event.pointer("/src_endpoint/interface_uid"),
            Some(&json!(row.interface)),
            "case {case}: the source end is on the record's own interface, got {event}"
        );
        assert_eq!(
            event.pointer("/dst_endpoint/interface_uid"),
            Some(&Value::Null),
            "case {case}: the far end is on no interface the record names, got {event}"
        );

        // What the control did with the connection, under the schema's own disposition
        // vocabulary.
        assert_eq!(
            event.get("disposition"),
            Some(&json!(row.disposition)),
            "case {case}: the disposition is the outcome the record states, got {event}"
        );
    }
}

/// The members of the event, and of each endpoint, stand in the order the mapping writes them,
/// and the event carries exactly that set — the document a consumer reads is the text the
/// transformed message is, so what it states and where are both part of it.
#[tokio::test]
async fn the_event_states_the_mappings_member_set_in_the_order_it_writes_them() {
    let logs = Logs::new();
    for row in rows() {
        let case = row.case;
        let event = converted(&logs, case, row.record, OCSF_V1_1).await;
        let members: Vec<&str> = event
            .as_object()
            .unwrap_or_else(|| panic!("case {case}: the event is an object, got {event}"))
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            members,
            vec![
                "metadata",
                "class_name",
                "class_uid",
                "category_name",
                "category_uid",
                "severity_id",
                "severity",
                "cloud",
                "observables",
                "src_endpoint",
                "dst_endpoint",
                "connection_info",
                "status_code",
                "traffic",
                "time",
                "time_dt",
                "start_time",
                "start_time_dt",
                "end_time_dt",
                "end_time",
                "activity_name",
                "activity_id",
                "action",
                "action_id",
                "disposition",
                "type_name",
                "type_uid",
                "unmapped",
            ],
            "case {case}: expected the mapping's own member set and order, got {event}"
        );
        for end in ["src_endpoint", "dst_endpoint"] {
            let members: Vec<&str> = event
                .get(end)
                .and_then(Value::as_object)
                .unwrap_or_else(|| panic!("case {case}: {end} is an object, got {event}"))
                .keys()
                .map(String::as_str)
                .collect();
            assert_eq!(
                members,
                vec![
                    "port",
                    "svc_name",
                    "ip",
                    "intermediate_ips",
                    "interface_uid",
                ],
                "case {case}: expected {end} written in the mapping's order, got {event}"
            );
        }
        // Each observable states what it observed before how it is typed, and the far end's
        // address is observed before the near one's.
        let observed = event
            .get("observables")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let names: Vec<&str> = observed
            .iter()
            .filter_map(|observable| observable.get("name").and_then(Value::as_str))
            .collect();
        let expected: Vec<&str> = [
            ("dst_endpoint.intermediate_ips[]", row.destination.0),
            ("src_endpoint.intermediate_ips[]", row.source.0),
        ]
        .into_iter()
        .filter_map(|(name, address)| address.map(|_| name))
        .collect();
        assert_eq!(
            names, expected,
            "case {case}: expected the observables in the mapping's order, got {event}"
        );
        for observable in &observed {
            let members: Vec<&str> = observable
                .as_object()
                .unwrap_or_else(|| panic!("case {case}: an observable is an object, got {event}"))
                .keys()
                .map(String::as_str)
                .collect();
            assert_eq!(
                members,
                vec!["name", "value", "type", "type_id"],
                "case {case}: expected an observable written in the mapping's order, got {event}"
            );
        }
    }
}

/// The event is written to the OCSF schema release the processor asks for, whichever of the
/// model's two `OCSFVersion` values it names.
#[tokio::test]
async fn the_schema_release_is_the_one_the_processor_asks_for() {
    let logs = Logs::new();
    let record = rows()
        .first()
        .map(|row| row.record)
        .unwrap_or_else(|| panic!("the table holds a record"));
    for (asked, expected) in [(OCSF_V1_1, "1.1.0"), (OCSF_V1_5, "1.5.0")] {
        let event = converted(&logs, asked, record, asked).await;
        assert_eq!(
            event.pointer("/metadata/version"),
            Some(&json!(expected)),
            "case {asked}: the event is written to {expected}, got {event}"
        );
    }
}
