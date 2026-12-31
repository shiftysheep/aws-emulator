// SPDX-License-Identifier: CC0-1.0

//! The FORM of the `EndpointId` a register mints, end to end over HTTP.
//!
//! The RULE pinned here: every `EndpointId` this service mints is exactly 64 lowercase
//! hexadecimal characters with no separator — `^[0-9a-f]{64}$` — and that one id is what the
//! register answers and what every later call on the endpoint echoes back. The model alone
//! does not say so: `smithy_query(query="operation",operation="RegisterAppInstanceUserEndpoint")`
//! targets `EndpointId` at `String64` (len 0..64, pattern `.*`), which the form fills to its
//! full width; the form itself is recorded behaviour, which is why a client that stores an
//! endpoint id in a fixed-width column or validates it against a pattern derived from
//! production ids depends on it.
//!
//! The rows span what the rule generalises over: the endpoint `Type` a register carries
//! (every value of `AppInstanceUserEndpointType`), which optional members it carries, which
//! `AppInstanceUser` it is addressed to, and how many endpoints one user holds — the form is
//! the same for every minted id, and no two registers mint one twice.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::app_instance_lifecycle::{uri_encode, Emulator};

/// Every value of `AppInstanceUserEndpointType`.
///
/// Source: `smithy_query(query="shape",shape="AppInstanceUserEndpointType")` — the enum is
/// `APNS | APNS_SANDBOX | GCM`.
const ENDPOINT_TYPES: [&str; 3] = ["APNS", "APNS_SANDBOX", "GCM"];

/// The form of every `EndpointId` the service mints: 64 lowercase hexadecimal characters.
const MINTED_ENDPOINT_ID: &str = r"^[0-9a-f]{64}$";

/// A well-formed Amazon Pinpoint application ARN, which an endpoint's `ResourceArn` names
/// (`smithy_query(query="operation",operation="RegisterAppInstanceUserEndpoint")`); Pinpoint
/// writes an application as `apps/<application-id>` under its `mobiletargeting` ARN
/// namespace, with the id the 32 hexadecimal characters it mints.
fn pinpoint_arn(seed: u128) -> String {
    format!("arn:aws:mobiletargeting:us-east-1:123456789012:apps/{seed:032x}")
}

/// `POST /app-instance-users/{AppInstanceUserArn}/endpoints`.
async fn register(emulator: &Emulator, user_arn: &str, body: Value) -> (u16, Value) {
    emulator
        .call(
            "POST",
            &format!("/app-instance-users/{}/endpoints", uri_encode(user_arn)),
            Some(body),
        )
        .await
}

/// The `EndpointId` a served register answered with.
async fn minted_id(emulator: &Emulator, case: &str, user_arn: &str, body: Value) -> String {
    let (status, answer) = register(emulator, user_arn, body).await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected the register to answer 201, got {status} {answer:?}"
    );
    answer["EndpointId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the register returned no EndpointId: {answer:?}"))
        .to_string()
}

/// One row of the register table: the case's label, the endpoint `Type`, which user the
/// register is addressed to, and the optional `Name`/`AllowMessages` pair it carries.
type RegisterRow = (
    &'static str,
    &'static str,
    &'static str,
    Option<&'static str>,
    Option<&'static str>,
);

/// RULE: every `EndpointId` a register mints is 64 lowercase hexadecimal characters, no two
/// registers mint the same one, and that id is the one `DescribeAppInstanceUserEndpoint`,
/// `ListAppInstanceUserEndpoints` and `DeregisterAppInstanceUserEndpoint` answer for.
#[tokio::test]
async fn every_minted_endpoint_id_is_sixty_four_lowercase_hex_characters() {
    let form = regex::Regex::new(MINTED_ENDPOINT_ID).expect("the minted-id form is a regex");
    let emulator = Emulator::new();
    let instance = emulator.app_instance("endpoint-id", "tok-endpoint-id").await;
    let first = emulator.user(&instance, "first", "tok-endpoint-id-first").await;
    let second = emulator
        .user(&instance, "second", "tok-endpoint-id-second")
        .await;

    // Rows span the members a register carries and the user it is addressed to: the endpoint
    // type (every modelled value), the optional `Name`/`AllowMessages` pair, and both users.
    let rows: Vec<RegisterRow> = vec![
        ("the required members alone", ENDPOINT_TYPES[0], "first", None, None),
        (
            "a named endpoint opted out of messages",
            ENDPOINT_TYPES[1],
            "first",
            Some("kept"),
            Some("NONE"),
        ),
        (
            "a named endpoint opted in to messages",
            ENDPOINT_TYPES[2],
            "second",
            Some("opted-in"),
            Some("ALL"),
        ),
        (
            "a second endpoint of one type under one user",
            ENDPOINT_TYPES[2],
            "first",
            None,
            None,
        ),
    ];

    let mut minted: BTreeSet<String> = BTreeSet::new();
    let mut registered: Vec<(String, String)> = Vec::new();
    for (index, (case, endpoint_type, owner, name, allow)) in rows.into_iter().enumerate() {
        let user_arn = if owner == "first" { &first } else { &second };
        let mut body = json!({
            "ClientRequestToken": format!("tok-endpoint-id-{index}"),
            "Type": endpoint_type,
            "ResourceArn": pinpoint_arn(index as u128),
            "EndpointAttributes": { "DeviceToken": format!("device-token-{index}") },
        });
        if let Some(name) = name {
            body["Name"] = json!(name);
        }
        if let Some(allow) = allow {
            body["AllowMessages"] = json!(allow);
        }

        let id = minted_id(&emulator, case, user_arn, body).await;
        assert!(
            form.is_match(&id),
            "case {case:?}: expected an EndpointId matching {MINTED_ENDPOINT_ID}, got {id:?} \
             ({} characters)",
            id.chars().count()
        );
        assert!(
            minted.insert(id.clone()),
            "case {case:?}: expected a fresh EndpointId, but {id:?} was already minted"
        );
        registered.push((user_arn.clone(), id.clone()));

        // The id the register answered with is the one every later call on the endpoint
        // carries: a describe reports it back, and the user's listing holds it.
        let (status, described) = emulator
            .call(
                "GET",
                &format!(
                    "/app-instance-users/{}/endpoints/{}",
                    uri_encode(user_arn),
                    uri_encode(&id)
                ),
                None,
            )
            .await;
        assert_eq!(
            (
                status,
                described["AppInstanceUserEndpoint"]["EndpointId"].as_str()
            ),
            (200, Some(id.as_str())),
            "case {case:?}: expected the describe to echo {id:?}, got {status} {described:?}"
        );
        let (status, listed) = emulator
            .call(
                "GET",
                &format!("/app-instance-users/{}/endpoints", uri_encode(user_arn)),
                None,
            )
            .await;
        let listed_ids: Vec<&str> = listed["AppInstanceUserEndpoints"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected an endpoint list, got {listed:?}"))
            .iter()
            .filter_map(|endpoint| endpoint["EndpointId"].as_str())
            .collect();
        assert!(
            status == 200 && listed_ids.contains(&id.as_str()),
            "case {case:?}: expected the listing of {user_arn:?} to hold {id:?}, got {status} \
             {listed_ids:?}"
        );
        assert!(
            listed_ids.iter().all(|listed| form.is_match(listed)),
            "case {case:?}: expected every listed EndpointId to match \
             {MINTED_ENDPOINT_ID}, got {listed_ids:?}"
        );
    }

    // And the minted id is what a deregister is addressed by: the endpoint the first row
    // registered under the first user goes, addressed by the id the register answered with.
    let (gone_user, gone_id) = registered
        .first()
        .cloned()
        .expect("the table registered at least one endpoint");
    let (status, answer) = emulator
        .call(
            "DELETE",
            &format!(
                "/app-instance-users/{}/endpoints/{}",
                uri_encode(&gone_user),
                uri_encode(&gone_id)
            ),
            None,
        )
        .await;
    assert_eq!(
        status, 204,
        "case \"a deregister addressed by a minted EndpointId\": expected 204, got {status} \
         {answer:?}"
    );
    let (status, described) = emulator
        .call(
            "GET",
            &format!(
                "/app-instance-users/{}/endpoints/{}",
                uri_encode(&gone_user),
                uri_encode(&gone_id)
            ),
            None,
        )
        .await;
    assert_eq!(
        status, 403,
        "case \"a describe of the deregistered EndpointId\": expected the endpoint to be \
         gone, got {status} {described:?}"
    );
}
