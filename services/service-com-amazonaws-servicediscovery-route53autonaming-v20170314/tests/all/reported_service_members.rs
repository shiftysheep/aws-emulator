// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH optional members a Cloud Map read reports, and for the
//! precision of the timestamps it reports.
//!
//! The rules under test:
//!
//! * a read reports only what the resource HAS: the record list of a service's
//!   `DnsConfig` — `DnsRecords`, "an array that contains one DnsRecord object for each
//!   Route 53 DNS record that you want Cloud Map to create when you register an
//!   instance", modelled `@required` and so never an empty array — is reported only where
//!   records are configured, and `InstanceCount` — "the number of instances that are
//!   currently associated with the service" — only where instances are associated. Where
//!   the service has neither, the member is ABSENT from the create's own answer, from
//!   `GetService` and from the `ListServices` summary, rather than carried as an empty
//!   list or a zero; the `DnsConfig` structure that holds the records is still reported,
//!   carrying no member at all;
//! * every timestamp member of this service is documented "in Unix date/time format and
//!   Coordinated Universal Time (UTC). The value of CreateDate is accurate to
//!   milliseconds. For example, the value 1516925490.087", so the epoch-seconds number
//!   on the wire carries AT MOST three fractional digits
//!   (`smithy_query(query="shape",shape="Operation,Service")`).
//!
//! Every request goes through `MultiServiceRouter::dispatch`, i.e. the same path the
//! emulator serves in production (`awsJson1_1`: `POST /` with `X-Amz-Target`), reusing
//! the one harness in `tests/all/cloud_map_core.rs`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloud_map_core::{dns_namespace, emulator, namespace, ok};

/// One service this suite creates, and what every read of it must report.
struct Row {
    /// What the row is, for the assertion messages.
    case: &'static str,
    /// Whether the service belongs to the DNS namespace (the only kind that may carry a
    /// `DnsConfig`) rather than to the HTTP one.
    in_dns_namespace: bool,
    /// The records the create configures, or `Value::Null` for a service that registers
    /// none.
    dns_records: Value,
    /// How many instances are registered with the service after the create.
    instances: usize,
}

/// Whether a response structure CARRIES a member at all — an absent member is not
/// serialised, which is a different answer from one carrying an empty or zero value.
fn carries(case: &str, structure: &Value, member: &str) -> bool {
    structure
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: expected a structure, got {structure}"))
        .contains_key(member)
}

/// The `ListServices` summary of one service, out of a page holding every stored service.
async fn summary(router: &MultiServiceRouter, case: &str, service_id: &str) -> Value {
    let listed = ok(router, "ListServices", json!({})).await;
    listed["Services"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: ListServices answers a list, got {listed}"))
        .iter()
        .find(|summary| summary["Id"] == json!(service_id))
        .unwrap_or_else(|| panic!("case {case:?}: {service_id} must be listed, got {listed}"))
        .clone()
}

/// Assert that one rendering of a service reports the record configuration and the
/// instance count the row expects, and carries NEITHER the record list NOR the count
/// where the service has nothing to report for it.
fn assert_reports(case: &str, where_read: &str, service: &Value, row: &Row, instances: usize) {
    let registers_records = !row.dns_records.is_null();
    assert!(
        service["DnsConfig"].is_object(),
        "case {case:?} on {where_read}: every service reports a DnsConfig structure, got \
         {service}"
    );
    assert_eq!(
        carries(case, &service["DnsConfig"], "DnsRecords"),
        registers_records,
        "case {case:?} on {where_read}: DnsRecords is reported only by a service that \
         registers records (expected present: {registers_records}), got {service}"
    );
    if registers_records {
        assert_eq!(
            service["DnsConfig"]["DnsRecords"], row.dns_records,
            "case {case:?} on {where_read}: expected the stored records {}, got {service}",
            row.dns_records
        );
    }

    let expects_count = instances > 0;
    assert_eq!(
        carries(case, service, "InstanceCount"),
        expects_count,
        "case {case:?} on {where_read}: InstanceCount is carried only by a service that \
         holds instances (expected present: {expects_count}), got {service}"
    );
    if expects_count {
        assert_eq!(
            service["InstanceCount"],
            json!(instances),
            "case {case:?} on {where_read}: expected {instances} associated instance(s), \
             got {service}"
        );
    }
}

#[tokio::test]
async fn a_service_reports_its_records_and_its_instance_count_only_where_it_has_them() {
    let router = emulator();
    let (_, http_namespace) = namespace(&router, "reported-members-http").await;
    let dns_namespace_id = dns_namespace(&router, "reported-members-dns").await;

    // The rows span the two things the members follow — whether records are configured
    // and how many instances are registered — in both kinds of namespace.
    let rows = [
        Row {
            case: "an HTTP-namespace service with no records and no instance",
            in_dns_namespace: false,
            dns_records: Value::Null,
            instances: 0,
        },
        Row {
            case: "an HTTP-namespace service with no records and one instance",
            in_dns_namespace: false,
            dns_records: Value::Null,
            instances: 1,
        },
        Row {
            case: "an HTTP-namespace service with no records and three instances",
            in_dns_namespace: false,
            dns_records: Value::Null,
            instances: 3,
        },
        Row {
            case: "a DNS-namespace service created without a DnsConfig",
            in_dns_namespace: true,
            dns_records: Value::Null,
            instances: 0,
        },
        Row {
            case: "a DNS-namespace service registering one A record, with no instance",
            in_dns_namespace: true,
            dns_records: json!([{ "Type": "A", "TTL": 60 }]),
            instances: 0,
        },
        Row {
            case: "a DNS-namespace service registering two records, with two instances",
            in_dns_namespace: true,
            dns_records: json!([{ "Type": "A", "TTL": 60 }, { "Type": "AAAA", "TTL": 300 }]),
            instances: 2,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let namespace_id = if row.in_dns_namespace {
            dns_namespace_id.clone()
        } else {
            http_namespace.clone()
        };
        let mut body = json!({
            "Name": format!("reported-members-svc-{index}"),
            "NamespaceId": namespace_id,
        });
        if !row.dns_records.is_null() {
            body["DnsConfig"] = json!({ "DnsRecords": row.dns_records.clone() });
        }
        let created = ok(&router, "CreateService", body).await;
        let service_id = created["Service"]["Id"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: CreateService returns the service it stored, got {created}",
                    row.case
                )
            })
            .to_string();
        // A service nothing has registered with yet holds no instance, whatever the row
        // registers afterwards.
        assert_reports(row.case, "the CreateService answer", &created["Service"], row, 0);

        for instance in 0..row.instances {
            // Each record type a service registers requires the instance attribute that
            // fills it (`AWS_INSTANCE_IPV4` for an A record, `AWS_INSTANCE_IPV6` for an
            // AAAA record), so a registration states both addresses.
            ok(
                &router,
                "RegisterInstance",
                json!({
                    "ServiceId": service_id,
                    "InstanceId": format!("i-reported-members-{index}-{instance}"),
                    "Attributes": {
                        "AWS_INSTANCE_IPV4": format!("10.0.{index}.{instance}"),
                        "AWS_INSTANCE_IPV6": format!("2001:db8::{index}:{instance}"),
                    },
                }),
            )
            .await;
        }

        let read = ok(&router, "GetService", json!({ "Id": service_id })).await;
        assert_reports(row.case, "GetService", &read["Service"], row, row.instances);
        let listed = summary(&router, row.case, &service_id).await;
        assert_reports(row.case, "the ListServices summary", &listed, row, row.instances);
    }
}

/// The fractional digits one epoch-seconds timestamp carries on the wire, read off the
/// JSON number itself. Trailing zeros are not digits of the value: `1516925490.0` and
/// `1516925490` are the same instant.
fn fractional_digits(case: &str, timestamp: &Value) -> usize {
    assert!(
        timestamp.is_number(),
        "case {case:?}: a Timestamp is serialised as an epoch-seconds number, got {timestamp}"
    );
    let rendered = timestamp.to_string();
    rendered
        .split_once('.')
        .map_or(0, |(_, fraction)| fraction.trim_end_matches('0').len())
}

/// The documented accuracy of every timestamp this service reports: at most three
/// fractional digits, a millisecond quantity ("accurate to milliseconds … the value
/// 1516925490.087").
const MAX_FRACTIONAL_DIGITS: usize = 3;

/// The earliest epoch-seconds value a timestamp of a resource this emulator just created
/// can carry, which pins the UNITS: a value in milliseconds, or one in seconds reported
/// as milliseconds, falls outside this window rather than inside it. The bounds are
/// 2020-01-01 and the year 5138, so nothing about how fast the host runs can move a
/// timestamp out of them.
const EARLIEST_PLAUSIBLE_SECONDS: f64 = 1_577_836_800.0;
const LATEST_PLAUSIBLE_SECONDS: f64 = 100_000_000_000.0;

#[tokio::test]
async fn every_reported_timestamp_is_an_epoch_seconds_value_accurate_to_milliseconds() {
    let router = emulator();
    let (create_namespace, namespace_id) = namespace(&router, "reported-timestamps").await;

    // Every read path of this service that reports a timestamp, so the rule is checked
    // wherever the view layer renders one rather than only where the finder saw it.
    let mut reported: Vec<(String, Value)> = Vec::new();

    let operation = ok(
        &router,
        "GetOperation",
        json!({ "OperationId": create_namespace }),
    )
    .await;
    for member in ["CreateDate", "UpdateDate"] {
        reported.push((
            format!("GetOperation.Operation.{member}"),
            operation["Operation"][member].clone(),
        ));
    }

    let read = ok(&router, "GetNamespace", json!({ "Id": namespace_id })).await;
    reported.push((
        "GetNamespace.Namespace.CreateDate".to_string(),
        read["Namespace"]["CreateDate"].clone(),
    ));
    let listed = ok(&router, "ListNamespaces", json!({})).await;
    reported.push((
        "ListNamespaces.Namespaces[].CreateDate".to_string(),
        listed["Namespaces"][0]["CreateDate"].clone(),
    ));

    let created = ok(
        &router,
        "CreateService",
        json!({ "Name": "reported-timestamps-svc", "NamespaceId": namespace_id }),
    )
    .await;
    reported.push((
        "CreateService.Service.CreateDate".to_string(),
        created["Service"]["CreateDate"].clone(),
    ));
    let service_id = created["Service"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateService returns the service it stored, got {created}"))
        .to_string();
    let read = ok(&router, "GetService", json!({ "Id": service_id })).await;
    reported.push((
        "GetService.Service.CreateDate".to_string(),
        read["Service"]["CreateDate"].clone(),
    ));
    let summary = summary(&router, "the service just created", &service_id).await;
    reported.push((
        "ListServices.Services[].CreateDate".to_string(),
        summary["CreateDate"].clone(),
    ));

    // A second operation, filed by a write of another kind, so the rule is checked on an
    // operation record this emulator stamped later than the namespace create.
    let registered = ok(
        &router,
        "RegisterInstance",
        json!({
            "ServiceId": service_id,
            "InstanceId": "i-reported-timestamps",
            "Attributes": { "AWS_INSTANCE_IPV4": "10.0.0.1" },
        }),
    )
    .await;
    let register_operation = ok(
        &router,
        "GetOperation",
        json!({ "OperationId": registered["OperationId"] }),
    )
    .await;
    for member in ["CreateDate", "UpdateDate"] {
        reported.push((
            format!("GetOperation.Operation.{member} of the registration"),
            register_operation["Operation"][member].clone(),
        ));
    }

    for (case, timestamp) in &reported {
        let digits = fractional_digits(case, timestamp);
        assert!(
            digits <= MAX_FRACTIONAL_DIGITS,
            "case {case:?}: a Cloud Map timestamp is accurate to milliseconds, so it carries \
             at most {MAX_FRACTIONAL_DIGITS} fractional digits, got {digits} in {timestamp}"
        );
        let seconds = timestamp.as_f64().unwrap_or_default();
        assert!(
            (EARLIEST_PLAUSIBLE_SECONDS..LATEST_PLAUSIBLE_SECONDS).contains(&seconds),
            "case {case:?}: a Timestamp is epoch SECONDS, got {timestamp}"
        );
    }
}
