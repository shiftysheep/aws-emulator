// SPDX-License-Identifier: CC0-1.0

//! What a static IP's `supportCode` names — driven over the wire.
//!
//! Every case here goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: Lightsail_20161128.<Operation>` and an `awsJson1_1` body,
//! dispatched by the multi-service router, so the handlers and the read
//! projections are exercised rather than bypassed. The `Authorization` header
//! carries only a credential SCOPE, which is what names the Region a request is
//! made in.
//!
//! The rule under test: a resource's support code — "The support code. Include
//! this code in your email to support when you have questions about an instance
//! or another resource in Lightsail. This code enables our support team to look
//! up your Lightsail information" (`StaticIp$supportCode`, and the same sentence
//! on every resource that carries one) — is the ADDRESS of the AWS resource that
//! BACKS the Lightsail resource: the account the service holds that resource in,
//! a `/`, and the identifier the service running it addresses it by. A static IP
//! IS the reservation of one public address ("allocates a static IP address"),
//! and the service that hands public addresses out addresses a reservation by the
//! ADDRESS itself, so the code names the address the record reports as its
//! `ipAddress`. It therefore follows the ADDRESS and not the record — a name
//! reallocated onto another address reports another code — publishes neither the
//! account the call was signed for nor the Lightsail record's own identifier, is
//! the same on every read of one reservation and on the listing as on the
//! singular read, and no two reservations share one.
//!
//! The HTTP harness and the address shape check are the ones this test target
//! already publishes: this suite carries no second copy of either.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::instance_lifecycle::{is_modelled_ipv4, Emulator};
use service_com_amazonaws_lightsail_lightsail_20161128::state;

/// The canonical emulator account (`engine::EMULATOR_ACCOUNT_ID`) every ARN
/// carries — and which a support code, naming the account the SERVICE holds the
/// backing resource in, must not carry.
const ACCOUNT: &str = "000000000000";

/// The region a request that carries no SigV4 credential scope is served in
/// (`state::DEFAULT_REGION`).
const DEFAULT_REGION: &str = "us-east-1";

/// One reservation: the name the request carries and the Region it is made in.
///
/// The rows differ along what the rule generalises over: the form and length of
/// the name the modelled `ResourceName` pattern `^\w[\w\-]*\w$` admits (hyphens,
/// underscores, a leading digit, the shortest name the pattern allows, a long
/// one) and the Region the call is made in — including a request that carries no
/// credential scope at all. Every row is allocated into ONE account, so each
/// draws a different address and the uniqueness half of the rule is checked over
/// reservations that really coexist.
struct Row {
    case: &'static str,
    name: &'static str,
    /// The Region every call of the row is made in, or `None` for a request that
    /// carries no credential scope at all.
    region: Option<&'static str>,
    /// The Region the reservation reports — [`DEFAULT_REGION`] for a request
    /// that names none.
    reported_region: &'static str,
}

/// A name of 64 characters, all admitted by the modelled `ResourceName` pattern.
const LONG_NAME: &str = "support-code-static-ip-with-a-long-but-well-formed-name-abcdefg";

/// The table.
const ROWS: &[Row] = &[
    Row {
        case: "the modelled name example, in no named region",
        name: "StaticIP-Ohio-EXAMPLE",
        region: None,
        reported_region: DEFAULT_REGION,
    },
    Row {
        case: "an underscored name, in another region",
        name: "support_code_static_ip",
        region: Some("us-west-2"),
        reported_region: "us-west-2",
    },
    Row {
        case: "the shortest name the modelled pattern admits",
        name: "ip",
        region: Some("eu-west-1"),
        reported_region: "eu-west-1",
    },
    Row {
        case: "a digit-led mixed name",
        name: "0a-support-code_ip-3",
        region: Some("ap-southeast-2"),
        reported_region: "ap-southeast-2",
    },
    Row {
        case: "a long name, in a region on another continent",
        name: LONG_NAME,
        region: Some("sa-east-1"),
        reported_region: "sa-east-1",
    },
];

/// Allocate the static IP `name` in `region`.
async fn allocate(emulator: &Emulator, region: Option<&str>, name: &str) {
    emulator
        .ok_at(
            None,
            region,
            "AllocateStaticIp",
            json!({"staticIpName": name}),
        )
        .await;
}

/// Release the static IP `name` in `region`.
async fn release(emulator: &Emulator, region: Option<&str>, name: &str) {
    emulator
        .ok_at(None, region, "ReleaseStaticIp", json!({"staticIpName": name}))
        .await;
}

/// The stored static IP `name`, as the SINGULAR read reports it in `region`.
async fn read(emulator: &Emulator, region: Option<&str>, name: &str) -> Value {
    emulator
        .ok_at(None, region, "GetStaticIp", json!({"staticIpName": name}))
        .await["staticIp"]
        .clone()
}

/// The entry the static IP `name` has in the LIST read of `region`.
async fn listed(emulator: &Emulator, region: Option<&str>, name: &str) -> Value {
    let body = emulator
        .ok_at(None, region, "GetStaticIps", json!({}))
        .await;
    body["staticIps"]
        .as_array()
        .unwrap_or_else(|| panic!("case listing {name}: expected a staticIps array, got {body:?}"))
        .iter()
        .find(|entry| entry["name"].as_str() == Some(name))
        .unwrap_or_else(|| panic!("case listing {name}: expected {name} to be listed, got {body:?}"))
        .clone()
}

/// The support code `record` publishes.
fn support_code(case: &str, record: &Value) -> String {
    record["supportCode"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected a supportCode, got {record:?}"))
        .to_string()
}

/// The address `record` reserves.
fn address(case: &str, record: &Value) -> String {
    let address = record["ipAddress"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected a reserved address, got {record:?}"))
        .to_string();
    assert!(
        is_modelled_ipv4(&address),
        "case {case}: expected a reserved IPv4 address, got {address:?}"
    );
    address
}

/// The id the record's own ARN carries — the Lightsail record's internal
/// identifier, which the support code must not publish.
fn record_id(case: &str, region: &str, record: &Value) -> String {
    let arn = record["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected an arn, got {record:?}"));
    let prefix = format!("arn:aws:lightsail:{region}:{ACCOUNT}:StaticIp/");
    arn.strip_prefix(&prefix)
        .unwrap_or_else(|| panic!("case {case}: expected an arn under {prefix:?}, got {arn:?}"))
        .to_string()
}

/// RULE: a static IP's support code names the public address the reservation
/// holds — the value the service that hands those addresses out addresses the
/// reservation by — in the account that service holds it in, on every read of it,
/// and publishes neither the account the call was signed for nor the record's own
/// id.
#[tokio::test]
async fn a_static_ip_publishes_the_support_code_of_the_address_it_reserves() {
    // ONE account holding every row, so the uniqueness assertion below is made
    // over reservations that really coexist.
    let emulator = Emulator::new();
    let mut codes: BTreeSet<String> = BTreeSet::new();

    for row in ROWS {
        let case = row.case;
        allocate(&emulator, row.region, row.name).await;

        let record = read(&emulator, row.region, row.name).await;
        let reserved = address(case, &record);
        let code = support_code(case, &record);
        let id = record_id(case, row.reported_region, &record);

        assert_eq!(
            code,
            state::support_code(&reserved),
            "case {case}: expected the support code of the address this reservation holds \
             ({reserved:?}), got {code:?}"
        );
        assert!(
            !code.contains(ACCOUNT),
            "case {case}: a support code names the account the service holds the reservation in, \
             and least of all the one the call was signed for, got {code:?}"
        );
        assert!(
            code.ends_with(&format!("/{reserved}")),
            "case {case}: the code names the reserved address {reserved:?} the backing service \
             addresses this reservation by, got {code:?}"
        );
        assert!(
            !code.contains(&id),
            "case {case}: the record's own id {id:?} belongs to the arn and to nothing else, got \
             {code:?}"
        );
        assert!(
            codes.insert(code.clone()),
            "case {case}: support code {code:?} was handed out twice"
        );

        // The LIST read answers from the SAME record, and reading twice reports
        // the one code: a read neither re-mints it nor moves the reservation.
        assert_eq!(
            support_code(case, &listed(&emulator, row.region, row.name).await),
            code,
            "case {case}: expected the listing to report the support code the singular read does"
        );
        assert_eq!(
            support_code(case, &read(&emulator, row.region, row.name).await),
            code,
            "case {case}: expected every read of one reservation to report the same support code"
        );
    }
}

/// RULE: the code names the ADDRESS, so a name released and allocated again —
/// which reserves a different address — reports the code of the address it then
/// holds, not the one it held before.
#[tokio::test]
async fn the_support_code_follows_the_address_and_not_the_name() {
    let emulator = Emulator::new();

    for row in ROWS {
        let case = row.case;
        allocate(&emulator, row.region, row.name).await;
        let first = read(&emulator, row.region, row.name).await;
        let first_address = address(case, &first);
        let first_code = support_code(case, &first);

        release(&emulator, row.region, row.name).await;
        allocate(&emulator, row.region, row.name).await;
        let second = read(&emulator, row.region, row.name).await;
        let second_address = address(case, &second);
        let second_code = support_code(case, &second);

        assert_ne!(
            second_address, first_address,
            "case {case}: a fresh reservation holds an address of its own, got {second_address:?}"
        );
        assert_eq!(
            second_code,
            state::support_code(&second_address),
            "case {case}: expected the support code of the address held now ({second_address:?}), \
             got {second_code:?}"
        );
        assert_ne!(
            second_code, first_code,
            "case {case}: the released address took its support code with it, got {second_code:?}"
        );
    }
}
