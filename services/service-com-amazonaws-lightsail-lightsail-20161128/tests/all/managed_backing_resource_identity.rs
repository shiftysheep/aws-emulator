// SPDX-License-Identifier: CC0-1.0

//! What this service PUBLISHES for a resource it runs for an account in an
//! account of its OWN — a managed relational database, a DNS zone, a
//! load-balancer SSL/TLS certificate — and for the recordsets inside such a
//! zone. Driven over the wire through the same front door a client uses (`POST
//! /` with `X-Amz-Target: Lightsail_20161128.<Operation>` and an `awsJson1_1`
//! body, dispatched by the multi-service router), so the handlers and the read
//! projections are exercised rather than bypassed.
//!
//! The rules under test:
//!
//! * `supportCode` — "The support code. Include this code in your email to
//!   support when you have questions about an instance or another resource in
//!   Lightsail. This code enables our support team to look up your Lightsail
//!   information" (`RelationalDatabase$supportCode`, `Domain$supportCode` and
//!   `LoadBalancerTlsCertificate$supportCode`, whose own sentence names the load
//!   balancer or the certificate) — names the AWS resource BEHIND the record by
//!   the ADDRESS the service that runs that resource knows it by: the identifier
//!   this service gave the DB instance a database runs as or the zone a domain's
//!   recordsets live in, and the ARN the certificate manager issued the
//!   certificate under. Never the NAME the caller chose, never the account the
//!   call was signed for and never the record's own id — those identify the
//!   Lightsail record, which a caller already reads in the ARN.
//! * `RelationalDatabaseEndpoint` — `$port` is "the port that the database is
//!   listening on" and `$address` is "the DNS address of the database" — is the
//!   port the blueprint's ENGINE listens on (a property of the engine, not of
//!   the process serving it) and a DNS NAME this emulator announces the database
//!   at, carrying the DB instance behind it. The engine is SERVED: the socket
//!   the core bound for that database accepts a connection.
//! * `DomainEntry$id` (`NonEmptyString`) — "the ID of the domain recordset
//!   entry", the handle `UpdateDomainEntry` and `DeleteDomainEntry` address an
//!   entry by — is the service's own handle on the recordset, written as the
//!   number this service keys one by: one entry keeps one id (an update of its
//!   values keeps it), no two entries of a zone share one, and it is written in
//!   none of the forms this store keys its own records by.
//!
//! The rows span what those rules generalise over: the KIND of managed resource
//! behind the record (a database, a zone, a certificate), both database engines
//! the blueprint catalog publishes and more than one major version of one of
//! them, the Region the resource is created in, and the type, name and target of
//! the recordsets a zone carries.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_lightsail_lightsail_20161128::state;

// The harness and the control-plane fixtures this test target already exposes,
// rather than standing a second one up.
use crate::instance_lifecycle::Emulator;
use crate::relational_database_engine_endpoint::{
    available_database, published_endpoint, served_socket,
};

/// The canonical emulator account (`engine::EMULATOR_ACCOUNT_ID`) every ARN
/// carries — and which no support code may carry.
const ACCOUNT: &str = "000000000000";

/// The Region the database and certificate rows are created in.
const REGION: &str = "us-west-2";

/// The Region the domain APIs are served from, which is where a zone is created.
const DOMAIN_REGION: &str = "us-east-1";

// ---------------------------------------------------------------------------
// The support code of a resource this service runs in an account of its own
// ---------------------------------------------------------------------------

/// One database row: the blueprint it is created from and the port that
/// blueprint's engine listens on.
struct DatabaseRow {
    case: &'static str,
    name: &'static str,
    blueprint_id: &'static str,
    engine_port: i64,
}

/// The database rows: both engines the catalog publishes, and a second major
/// version of one of them, so neither the port nor the endpoint form is pinned
/// to one blueprint.
const DATABASE_ROWS: &[DatabaseRow] = &[
    DatabaseRow {
        case: "the default MySQL blueprint",
        name: "backing-identity-mysql",
        blueprint_id: "mysql_8_4",
        engine_port: 3306,
    },
    DatabaseRow {
        case: "the default PostgreSQL blueprint",
        name: "backing-identity-postgres",
        blueprint_id: "postgres_18",
        engine_port: 5432,
    },
    DatabaseRow {
        case: "another PostgreSQL major version",
        name: "backing-identity-postgres-13",
        blueprint_id: "postgres_13",
        engine_port: 5432,
    },
];

/// RULE: a managed database publishes the port its ENGINE listens on and a DNS
/// name this emulator announces it at, and its support code names the DB
/// instance the service runs it as — the same identifier that name's first label
/// carries — rather than the name the caller chose.
#[tokio::test]
async fn a_database_publishes_its_engines_port_and_the_instance_behind_it() {
    // ONE account holding every row, so the uniqueness half of the rule is
    // checked across databases that really coexist.
    let emulator = Emulator::new();
    let mut codes: BTreeSet<String> = BTreeSet::new();
    let mut addresses: BTreeSet<String> = BTreeSet::new();

    for row in DATABASE_ROWS {
        let case = row.case;
        let database = available_database(&emulator, row.name, row.blueprint_id).await;

        // The DB instance behind the record, as the database service addresses
        // it: what the support code names and what the endpoint host carries.
        let id = record_id(case, &database, "RelationalDatabase");
        let backing = state::backing_database_id(&id);
        let code = support_code(case, &database);
        assert_eq!(
            code,
            state::support_code(&backing),
            "case {case}: expected the support code to name the DB instance behind the \
             database, got {code:?}"
        );
        assert_published_code(case, &code, &[row.name, &id]);
        assert!(
            codes.insert(code.clone()),
            "case {case}: expected a code no other resource holds, got the already-used {code:?}"
        );

        // The endpoint: the engine's own port, and a DNS name of this
        // database's own carrying the DB instance behind it.
        let (address, port) = published_endpoint(case, &database);
        assert_eq!(
            i64::from(port),
            row.engine_port,
            "case {case}: expected the port the blueprint's engine listens on, got {port}"
        );
        assert!(
            address.starts_with(&format!("{backing}.")),
            "case {case}: expected the DB instance behind the database to name the endpoint \
             host, got {address:?}"
        );
        assert!(
            !address.contains(row.name),
            "case {case}: the name the caller chose is the Lightsail record's, not the \
             endpoint host's, got {address:?}"
        );
        assert!(
            addresses.insert(address.clone()),
            "case {case}: expected an endpoint no other database publishes, got the \
             already-used {address:?}"
        );

        // The endpoint ANSWERS: the socket the core bound for this database
        // accepts a connection, so what the control plane published stands for a
        // plane that is really there. The core binds its listeners on the
        // loopback interface, which the socket read off the plane is asserted to
        // name, and that interface is what this client dials.
        let (served_address, served_port) = served_socket(&emulator, case, row.name);
        let dialled = tokio::net::TcpStream::connect(("127.0.0.1", served_port)).await;
        assert!(
            dialled.is_ok(),
            "case {case}: expected the endpoint published as {address}:{port} to accept a \
             connection at {served_address}:{served_port}, got {dialled:?}"
        );

        // Reading does not re-mint either member.
        let again = emulator
            .ok(
                "GetRelationalDatabase",
                json!({"relationalDatabaseName": row.name}),
            )
            .await["relationalDatabase"]
            .clone();
        assert_eq!(
            (again["supportCode"].as_str(), &again["masterEndpoint"]),
            (Some(code.as_str()), &database["masterEndpoint"]),
            "case {case}: expected every read to report the same code and endpoint, got \
             {again:?}"
        );
    }
}

/// RULE: a DNS zone's support code names the ZONE the service holds the
/// recordsets in, and a load-balancer certificate's names the certificate the
/// certificate manager issued — neither is the name the caller chose.
#[tokio::test]
async fn a_zone_and_a_certificate_publish_the_resource_behind_them() {
    let emulator = Emulator::new();
    let mut codes: BTreeSet<String> = BTreeSet::new();

    // Two zones, so the rule is not pinned to one name: one a plain name, one
    // longer and more hyphenated.
    for (case, zone_name) in [
        ("a DNS zone", "backing-identity-zone.example"),
        (
            "another DNS zone, with a longer name",
            "a-much-longer-backing-identity-zone-name.example",
        ),
    ] {
        emulator
            .ok_at(
                None,
                Some(DOMAIN_REGION),
                "CreateDomain",
                json!({"domainName": zone_name}),
            )
            .await;
        let domain = emulator
            .ok_at(
                None,
                Some(DOMAIN_REGION),
                "GetDomain",
                json!({"domainName": zone_name}),
            )
            .await["domain"]
            .clone();
        let id = record_id(case, &domain, "Domain");
        let code = support_code(case, &domain);
        assert_eq!(
            code,
            state::support_code(&state::backing_dns_zone_id(&id)),
            "case {case}: expected the support code to name the zone the service holds, got \
             {code:?}"
        );
        assert_published_code(case, &code, &[zone_name, &id]);
        assert!(
            codes.insert(code.clone()),
            "case {case}: expected a code no other resource holds, got the already-used {code:?}"
        );
    }

    // Two certificates on one load balancer, so the rule is not pinned to one
    // certificate either.
    let balancer = "backing-identity-balancer";
    emulator
        .ok_at(
            None,
            Some(REGION),
            "CreateLoadBalancer",
            json!({"loadBalancerName": balancer, "instancePort": 80}),
        )
        .await;
    for (case, certificate_name, domain_name) in [
        (
            "a load-balancer certificate",
            "backing-identity-cert",
            "shop.example",
        ),
        (
            "a second certificate on the same load balancer",
            "backing-identity-second-cert",
            "pay.example",
        ),
    ] {
        emulator
            .ok_at(
                None,
                Some(REGION),
                "CreateLoadBalancerTlsCertificate",
                json!({
                    "loadBalancerName": balancer,
                    "certificateName": certificate_name,
                    "certificateDomainName": domain_name,
                }),
            )
            .await;
        let reported = emulator
            .ok_at(
                None,
                Some(REGION),
                "GetLoadBalancerTlsCertificates",
                json!({"loadBalancerName": balancer}),
            )
            .await["tlsCertificates"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .find(|certificate| certificate["name"].as_str() == Some(certificate_name))
            .unwrap_or_else(|| panic!("case {case}: expected the certificate to be reported"));

        let id = record_id(case, &reported, "LoadBalancerTlsCertificate");
        let code = support_code(case, &reported);
        assert_eq!(
            code,
            state::support_code(&state::backing_certificate_arn(REGION, &id)),
            "case {case}: expected the support code to name the certificate the certificate \
             manager issued, got {code:?}"
        );
        assert_published_code(case, &code, &[certificate_name, domain_name, &id]);
        assert!(
            codes.insert(code.clone()),
            "case {case}: expected a code no other resource holds, got the already-used {code:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// The handle a domain recordset entry is addressed by
// ---------------------------------------------------------------------------

/// One recordset a caller adds to the zone: the entry's own name, type and
/// target.
struct EntryRow {
    name: &'static str,
    entry_type: &'static str,
    target: &'static str,
}

/// The recordset rows: the types a caller adds, at the apex and on subdomains,
/// pointing at an address, a name and a text value.
const ENTRY_ROWS: &[EntryRow] = &[
    // An address record on a subdomain.
    EntryRow {
        name: "www.entry-id-zone.example",
        entry_type: "A",
        target: "192.0.2.10",
    },
    // A second address record, on another subdomain.
    EntryRow {
        name: "api.entry-id-zone.example",
        entry_type: "A",
        target: "192.0.2.11",
    },
    // A canonical name record.
    EntryRow {
        name: "shop.entry-id-zone.example",
        entry_type: "CNAME",
        target: "www.entry-id-zone.example",
    },
    // A text record at the zone apex.
    EntryRow {
        name: "entry-id-zone.example",
        entry_type: "TXT",
        target: "\"v=spf1 -all\"",
    },
];

/// RULE: every recordset entry of a zone — the delegation the create provisions
/// and every entry a caller adds — carries the service's own handle on that
/// recordset: a number this service keys it by rather than a value of the form
/// this store keys its own records by, one per entry, kept across an update of
/// the entry's values and accepted back by the calls that address an entry.
#[tokio::test]
async fn every_recordset_entry_carries_the_services_own_handle() {
    let emulator = Emulator::new();
    let zone = "entry-id-zone.example";
    emulator
        .ok_at(
            None,
            Some(DOMAIN_REGION),
            "CreateDomain",
            json!({"domainName": zone}),
        )
        .await;
    for row in ENTRY_ROWS {
        emulator
            .ok_at(
                None,
                Some(DOMAIN_REGION),
                "CreateDomainEntry",
                json!({
                    "domainName": zone,
                    "domainEntry": {
                        "name": row.name,
                        "type": row.entry_type,
                        "target": row.target,
                    },
                }),
            )
            .await;
    }

    let entries = zone_entries(&emulator, zone).await;
    let mut ids: BTreeSet<String> = BTreeSet::new();
    for entry in &entries {
        let case = format!(
            "{} {}",
            entry["type"].as_str().unwrap_or_default(),
            entry["name"].as_str().unwrap_or_default()
        );
        let id = entry["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: expected an entry id, got {entry:?}"))
            .to_string();
        assert!(
            !id.is_empty() && id.chars().all(|character| character.is_ascii_digit()),
            "case {case}: expected the number this service keys the recordset by, got {id:?}"
        );
        assert!(
            !is_uuid_shaped(&id),
            "case {case}: an entry id is no value of the form this store keys its records by, \
             got {id:?}"
        );
        assert!(
            ids.insert(id.clone()),
            "case {case}: expected a handle no other entry of this zone holds, got the \
             already-used {id:?}"
        );
    }
    assert_eq!(
        entries.len(),
        ENTRY_ROWS.len() + 5,
        "expected the zone's delegation and every entry added to it, got {entries:?}"
    );

    // Reading changes nothing: the same handles come back.
    let again = zone_entries(&emulator, zone).await;
    assert_eq!(
        again, entries,
        "expected the second read to report the same entries, got {again:?}"
    );

    // An UPDATE of an entry's values keeps the handle the entry entered the zone
    // with — it is what a caller addresses the entry by — and a DELETE under that
    // handle removes that one entry.
    let updated = &ENTRY_ROWS[0];
    let handle = entries
        .iter()
        .find(|entry| entry["name"].as_str() == Some(updated.name))
        .and_then(|entry| entry["id"].as_str())
        .unwrap_or_else(|| panic!("expected the entry {} to be reported", updated.name))
        .to_string();
    emulator
        .ok_at(
            None,
            Some(DOMAIN_REGION),
            "UpdateDomainEntry",
            json!({
                "domainName": zone,
                "domainEntry": {
                    "id": handle,
                    "name": updated.name,
                    "type": updated.entry_type,
                    "target": "192.0.2.99",
                },
            }),
        )
        .await;
    let after_update = zone_entries(&emulator, zone).await;
    let moved = after_update
        .iter()
        .find(|entry| entry["id"].as_str() == Some(handle.as_str()))
        .unwrap_or_else(|| panic!("expected the updated entry to keep its handle {handle:?}"));
    assert_eq!(
        moved["target"].as_str(),
        Some("192.0.2.99"),
        "expected the update to reach the entry its handle addressed, got {moved:?}"
    );

    emulator
        .ok_at(
            None,
            Some(DOMAIN_REGION),
            "DeleteDomainEntry",
            json!({"domainName": zone, "domainEntry": {"id": handle}}),
        )
        .await;
    let after_delete = zone_entries(&emulator, zone).await;
    assert!(
        after_delete
            .iter()
            .all(|entry| entry["id"].as_str() != Some(handle.as_str())),
        "expected the delete to remove the entry its handle addressed, got {after_delete:?}"
    );
    assert_eq!(
        after_delete.len(),
        entries.len() - 1,
        "expected the delete to remove exactly one entry, got {after_delete:?}"
    );
}

// ---------------------------------------------------------------------------
// Reading the records back
// ---------------------------------------------------------------------------

/// The `supportCode` of `record`, asserted present.
fn support_code(case: &str, record: &Value) -> String {
    record["supportCode"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected a supportCode, got {record:?}"))
        .to_string()
}

/// Assert `code` is published in the `<account>/<identifier>` frame a support
/// code carries and names none of `caller_values` — the names the caller chose
/// and the record's own id, which identify the Lightsail record rather than the
/// resource behind it.
fn assert_published_code(case: &str, code: &str, caller_values: &[&str]) {
    let (account, identifier) = code
        .split_once('/')
        .unwrap_or_else(|| panic!("case {case}: expected '<account>/<identifier>', got {code:?}"));
    assert!(
        account.len() == 12 && account.chars().all(|character| character.is_ascii_digit()),
        "case {case}: expected the account the service holds the backing resource in, got \
         {account:?}"
    );
    assert!(
        !identifier.is_empty(),
        "case {case}: expected the identifier of the backing resource, got {code:?}"
    );
    assert!(
        !code.contains(ACCOUNT),
        "case {case}: a support code names the account the service holds the backing resource \
         in, never the one the call was signed for, got {code:?}"
    );
    for value in caller_values {
        assert!(
            !code.contains(value),
            "case {case}: a support code names the resource behind the record, never {value:?}, \
             got {code:?}"
        );
    }
}

/// The id in `record`'s ARN, which is the Lightsail record's own.
fn record_id(case: &str, record: &Value, resource_type: &str) -> String {
    let arn = record["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected an arn, got {record:?}"));
    let marker = format!(":{resource_type}/");
    arn.split_once(&marker)
        .map(|(_, id)| id.to_string())
        .unwrap_or_else(|| panic!("case {case}: expected an arn naming {resource_type}, got {arn}"))
}

/// Every recordset entry the zone `name` reports.
async fn zone_entries(emulator: &Emulator, name: &str) -> Vec<Value> {
    emulator
        .ok_at(
            None,
            Some(DOMAIN_REGION),
            "GetDomain",
            json!({"domainName": name}),
        )
        .await["domain"]["domainEntries"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// Whether `value` is written in the form this store keys its own records by:
/// five hexadecimal groups of 8-4-4-4-12.
fn is_uuid_shaped(value: &str) -> bool {
    let lengths: Vec<usize> = value.split('-').map(str::len).collect();
    lengths == vec![8, 4, 4, 4, 12]
        && value
            .chars()
            .all(|character| character == '-' || character.is_ascii_hexdigit())
}
