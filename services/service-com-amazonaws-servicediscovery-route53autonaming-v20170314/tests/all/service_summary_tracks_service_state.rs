// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests that a `ListServices` summary reports what the service HAS at the
//! moment of the read, on every page, and never disagrees with `GetService`.
//!
//! The rule under test: a service listing is a projection of the stored service, so each
//! optional member of a `ServiceSummary` carries exactly what the service has when the
//! listing runs — the record list of its `DnsConfig` (`DnsRecords`, modelled `@required`
//! inside that structure and therefore never an empty array) only while record
//! configurations are stored for it, and `InstanceCount` ("the number of instances that
//! are currently associated with the service") only while instances are associated — and
//! every member `ServiceSummary` shares with `Service` holds the same value `GetService`
//! reports, while the members `ServiceSummary` does not model are absent from it.
//!
//! `tests/all/reported_service_members.rs` pins the same rule over services as they are
//! CREATED; this suite pins it over the writes that change what a service has afterwards
//! (a change that drops a record configuration, a registration, a deregistration) and
//! over a listing served one entry per page, because the projection is what the recorded
//! divergence was reported against.
//!
//! Every request goes through `MultiServiceRouter::dispatch`, i.e. the same path the
//! emulator serves in production (`awsJson1_1`: `POST /` with `X-Amz-Target`), reusing
//! the one harness in `tests/all/cloud_map_core.rs`.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::cloud_map_core::{all_page_entries, dns_namespace, emulator, namespace, ok};

/// Every member `ServiceSummary` models, which is every member it shares with `Service`
/// (`smithy_query(query="shape",shape="ServiceSummary,Service")`): the listing reports
/// the same value for each as the per-service read.
const SUMMARY_MEMBERS: &[&str] = &[
    "Id",
    "Arn",
    "ResourceOwner",
    "Name",
    "Type",
    "Description",
    "InstanceCount",
    "DnsConfig",
    "HealthCheckConfig",
    "HealthCheckCustomConfig",
    "CreateDate",
    "CreatedByAccount",
];

/// The members `Service` carries that `ServiceSummary` does NOT model
/// (`smithy_query(query="shape",shape="ServiceSummary,Service")`), so a summary never
/// carries them however the projection is built.
const SERVICE_ONLY_MEMBERS: &[&str] = &["NamespaceId", "CreatorRequestId"];

/// The value a structure carries for `name`, or `None` when it carries the member not at
/// all — an absent member is a different answer from one holding an empty or zero value.
fn member<'a>(case: &str, structure: &'a Value, name: &str) -> Option<&'a Value> {
    structure
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: expected a structure, got {structure}"))
        .get(name)
}

/// What every read of one service must report at one point in the sequence below.
#[derive(Clone, Debug)]
struct Expected {
    /// The service this row is about.
    service_id: String,
    /// What the service is, for the assertion messages.
    what: &'static str,
    /// The record configurations stored for the service, or `Value::Null` for a service
    /// that stores none.
    dns_records: Value,
    /// How many instances are currently associated with the service.
    instances: usize,
}

/// The `GetService` answer for one service.
async fn read(router: &MultiServiceRouter, service_id: &str) -> Value {
    ok(router, "GetService", json!({ "Id": service_id }))
        .await["Service"]
        .clone()
}

/// Every `ListServices` summary this emulator serves, keyed by service id, paging the
/// listing to exhaustion with `max_results` entries per page (`None` for the documented
/// default page size).
async fn summaries(
    router: &MultiServiceRouter,
    case: &str,
    max_results: Option<i32>,
) -> BTreeMap<String, Value> {
    let mut body = json!({});
    if let Some(max_results) = max_results {
        body["MaxResults"] = json!(max_results);
    }
    all_page_entries(router, case, "ListServices", "Services", body)
        .await
        .into_iter()
        .map(|summary| {
            let id = summary["Id"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: every summary names its service"))
                .to_string();
            (id, summary)
        })
        .collect()
}

/// Assert that `summary` reports exactly what `expected` says the service has, and the
/// same values `service` — the `GetService` answer for the same service — reports.
fn assert_summary(case: &str, expected: &Expected, service: &Value, summary: &Value) {
    let what = expected.what;

    let registers_records = !expected.dns_records.is_null();
    let records = member(case, summary, "DnsConfig")
        .and_then(|config| member(case, config, "DnsRecords"));
    assert_eq!(
        records.is_some(),
        registers_records,
        "case {case:?}: the summary of {what} reports DnsRecords only while record \
         configurations are stored for it (expected present: {registers_records}), got \
         {summary}"
    );
    if registers_records {
        assert_eq!(
            records,
            Some(&expected.dns_records),
            "case {case:?}: the summary of {what} must report the stored records {}, got \
             {summary}",
            expected.dns_records
        );
    }

    let associates_instances = expected.instances > 0;
    let count = member(case, summary, "InstanceCount");
    assert_eq!(
        count.is_some(),
        associates_instances,
        "case {case:?}: the summary of {what} reports InstanceCount only while instances \
         are associated with it (expected present: {associates_instances}), got {summary}"
    );
    if associates_instances {
        assert_eq!(
            count,
            Some(&json!(expected.instances)),
            "case {case:?}: the summary of {what} must report {} associated instance(s), \
             got {summary}",
            expected.instances
        );
    }

    for name in SUMMARY_MEMBERS {
        assert_eq!(
            member(case, summary, name),
            member(case, service, name),
            "case {case:?}: the summary of {what} must report the same {name} GetService \
             does, got {summary} against {service}"
        );
    }
    for name in SERVICE_ONLY_MEMBERS {
        assert!(
            member(case, summary, name).is_none(),
            "case {case:?}: ServiceSummary does not model {name}, so the summary of {what} \
             must not carry it, got {summary}"
        );
    }
}

/// Read every listed service back, at one entry per page and at the default page size,
/// and assert each summary against its row and against `GetService`.
///
/// One entry per page is where a projection applied per page rather than per record would
/// differ from the default page size, so both are checked for every state below.
async fn assert_listing(router: &MultiServiceRouter, step: &str, rows: &[Expected]) {
    for max_results in [Some(1), None] {
        let case = format!("{step}, listed {max_results:?} entries at a time");
        let listed = summaries(router, &case, max_results).await;
        for row in rows {
            let service = read(router, &row.service_id).await;
            let summary = listed.get(&row.service_id).unwrap_or_else(|| {
                panic!("case {case:?}: {} must be listed, got {listed:?}", row.what)
            });
            assert_summary(&case, row, &service, summary);
        }
    }
}

/// Create a service and return the id it was stored under.
async fn create(router: &MultiServiceRouter, body: Value) -> String {
    ok(router, "CreateService", body).await["Service"]["Id"]
        .as_str()
        .expect("CreateService returns the service it stored")
        .to_string()
}

/// Register one instance with `service_id`, naming both addresses so the registration
/// satisfies whichever of an `A` or `AAAA` record the service configures.
async fn register(router: &MultiServiceRouter, service_id: &str, instance_id: &str) {
    ok(
        router,
        "RegisterInstance",
        json!({
            "ServiceId": service_id,
            "InstanceId": instance_id,
            "Attributes": {
                "AWS_INSTANCE_IPV4": "10.0.0.7",
                "AWS_INSTANCE_IPV6": "2001:db8::7",
            },
        }),
    )
    .await;
}

/// One `A` record and one `AAAA` record, the configuration the DNS-namespace service
/// below is created with.
fn two_records() -> Value {
    json!([{ "Type": "A", "TTL": 60 }, { "Type": "AAAA", "TTL": 300 }])
}

/// The record the change below leaves the DNS-namespace service with: one of the two
/// stored types, retimed. A change may only name record types the service already
/// carries, so this is the whole of what an update can leave behind.
fn one_retimed_record() -> Value {
    json!([{ "Type": "A", "TTL": 120 }])
}

#[tokio::test]
async fn every_listed_summary_reports_what_its_service_holds_when_the_listing_runs() {
    let router = emulator();
    let (_, http_namespace) = namespace(&router, "summary-tracks-http").await;
    let dns_namespace_id = dns_namespace(&router, "summary-tracks-dns").await;

    let http_service = create(
        &router,
        json!({ "Name": "summary-tracks-http-svc", "NamespaceId": http_namespace }),
    )
    .await;
    let dns_service = create(
        &router,
        json!({
            "Name": "summary-tracks-dns-svc",
            "NamespaceId": dns_namespace_id,
            "DnsConfig": { "DnsRecords": two_records() },
        }),
    )
    .await;
    // A service of a DNS namespace that stores no record configuration at all, so the
    // listing spans both reasons a service registers no record.
    let bare_service = create(
        &router,
        json!({ "Name": "summary-tracks-bare-svc", "NamespaceId": dns_namespace_id }),
    )
    .await;

    let http = |instances: usize| Expected {
        service_id: http_service.clone(),
        what: "the HTTP-namespace service",
        dns_records: Value::Null,
        instances,
    };
    let dns = |dns_records: Value, instances: usize| Expected {
        service_id: dns_service.clone(),
        what: "the DNS-namespace service",
        dns_records,
        instances,
    };
    let bare = || Expected {
        service_id: bare_service.clone(),
        what: "the DNS-namespace service created without a DnsConfig",
        dns_records: Value::Null,
        instances: 0,
    };

    assert_listing(
        &router,
        "freshly created",
        &[http(0), dns(two_records(), 0), bare()],
    )
    .await;

    register(&router, &http_service, "i-summary-http-0").await;
    register(&router, &dns_service, "i-summary-dns-0").await;
    register(&router, &dns_service, "i-summary-dns-1").await;
    assert_listing(
        &router,
        "after instances are registered",
        &[http(1), dns(two_records(), 2), bare()],
    )
    .await;

    // A change that names a subset of the stored record types with a new TTL: what the
    // service keeps is the configuration the change leaves behind.
    ok(
        &router,
        "UpdateService",
        json!({
            "Id": dns_service,
            "Service": { "DnsConfig": { "DnsRecords": one_retimed_record() } },
        }),
    )
    .await;
    assert_listing(
        &router,
        "after a change retimes one record and drops the other",
        &[http(1), dns(one_retimed_record(), 2), bare()],
    )
    .await;

    // "If you omit any existing DnsRecords … from an UpdateService request, the
    // configurations are deleted from the service": the service then stores none, so no
    // record list is reported for it any more.
    ok(
        &router,
        "UpdateService",
        json!({ "Id": dns_service, "Service": { "DnsConfig": { "DnsRecords": [] } } }),
    )
    .await;
    assert_listing(
        &router,
        "after a change deletes the last record configuration",
        &[http(1), dns(Value::Null, 2), bare()],
    )
    .await;

    for (service_id, instance_id) in [
        (&http_service, "i-summary-http-0"),
        (&dns_service, "i-summary-dns-0"),
        (&dns_service, "i-summary-dns-1"),
    ] {
        ok(
            &router,
            "DeregisterInstance",
            json!({ "ServiceId": service_id, "InstanceId": instance_id }),
        )
        .await;
    }
    assert_listing(
        &router,
        "after every instance is deregistered again",
        &[http(0), dns(Value::Null, 0), bare()],
    )
    .await;
}
