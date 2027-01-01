// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for WHERE a Site-to-Site VPN tunnel's pre-shared key is kept, driven over
//! the wire the service actually speaks: `ec2Query`, an `application/x-www-form-urlencoded` POST
//! whose body carries `Action=…`, answered with XML — with Amazon Web Services Secrets Manager
//! mounted beside EC2 on ONE engine, exactly as the assembled emulator mounts them, so every
//! secret this suite asserts on is read back through the service that OWNS secrets.
//!
//! The rule under test: `PreSharedKeyStorage` names one of two PLACES a tunnel's key is kept —
//! "`Standard` (stored in the Site-to-Site VPN service) or `SecretsManager` (stored in Amazon Web
//! Services Secrets Manager)" (`CreateVpnConnectionRequest$PreSharedKeyStorage`, and the same
//! member on `ModifyVpnTunnelOptions`) — so:
//!
//! 1. A CREATE PUTS THE KEYS WHERE THE REQUEST ASKED: a connection in `Standard` storage (the
//!    mode a request that names none gets) reports each tunnel's key on its own tunnel options
//!    and names no secret, while one in `SecretsManager` storage reports no tunnel key at all and
//!    names "the ARN of the Secrets Manager secret storing the pre-shared key(s) for the VPN
//!    connection" (`VpnConnection$PreSharedKeyArn`) — a secret whose value states one field per
//!    tunnel, keyed by that tunnel's own outside IP address.
//! 2. A MODIFY MOVES ONE TUNNEL'S KEY: the operation names ONE tunnel, so a storage change moves
//!    that tunnel's key and leaves every other tunnel of the connection where it is — in either
//!    direction, and whatever else the request names, INCLUDING nothing else at all (an empty
//!    `TunnelOptions` specification states no option to change, and on this wire is the only form
//!    an empty one can take).
//! 3. A KEY IS IN ONE PLACE AT A TIME: a key the request itself names is stored in the place the
//!    storage mode names and reported from nowhere else, and a key outside the charset its member
//!    publishes is refused with the place left exactly as it was.
//! 4. A VALUE OUTSIDE THE PUBLISHED CATALOG IS REFUSED by both operations, and changes nothing.
//!
//! Every table row is a distinct input along what those rules generalise over: which mode the
//! request names (and whether it names one), which tunnel it names, which direction the key
//! moves, whether the request carries a key of its own, and which clause of the key's published
//! charset a refused value breaks.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::wire::{child, child_text, document, param, set_items, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The outside address of the customer gateway device every connection here runs to, from the
/// documentation range `TEST-NET-3` (RFC 5737), so no row names a routable address.
const CUSTOMER_GATEWAY_ADDRESS: &str = "203.0.113.12";

/// The BGP ASN of that device, inside the range `CreateCustomerGatewayRequest$BgpAsn` publishes.
const CUSTOMER_GATEWAY_BGP_ASN: &str = "65001";

/// The sentence EC2 refuses a pre-shared key outside its published charset with, spelled here
/// independently of the service so the suite pins the WIRE text: the member as the model
/// declares it, and nothing of the key the request sent — it is the secret the two ends
/// authenticate with.
const MALFORMED_KEY_MESSAGE: &str = "Value for parameter PreSharedKey is invalid.";

/// The emulator these cases drive: EC2 and Secrets Manager on one shared engine, which is how
/// the router assembles them — a connection's keys are written into that service's own store, so
/// the suite reads them back through its own `GetSecretValue`.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(ec2::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router
}

/// One `action` call carrying `params`, as its HTTP status and XML body.
async fn call(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// The text of the first element named `name` anywhere in `body`.
fn first_text(case: &str, body: &str, name: &str) -> String {
    let parsed = document(case, body);
    parsed
        .descendants()
        .find(|node| node.is_element() && node.tag_name().name() == name)
        .and_then(|node| node.text().map(str::to_string))
        .unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// One create of another resource this suite needs, requiring success, answering the id it
/// reported under `id_member`.
async fn create_resource(
    case: &str,
    router: &MultiServiceRouter,
    action: &str,
    params: &[Param],
    id_member: &str,
) -> String {
    let (status, body) = call(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    first_text(case, &body, id_member)
}

/// The two devices a connection runs between: a customer gateway and a virtual private gateway,
/// both of this account.
async fn gateway_pair(case: &str, router: &MultiServiceRouter) -> (String, String) {
    let customer_gateway_id = create_resource(
        case,
        router,
        "CreateCustomerGateway",
        &[
            param("Type", ec2::state::GATEWAY_TYPE_IPSEC_1),
            param("IpAddress", CUSTOMER_GATEWAY_ADDRESS),
            param("BgpAsn", CUSTOMER_GATEWAY_BGP_ASN),
        ],
        "customerGatewayId",
    )
    .await;
    let vpn_gateway_id = create_resource(
        case,
        router,
        "CreateVpnGateway",
        &[param("Type", ec2::state::GATEWAY_TYPE_IPSEC_1)],
        "vpnGatewayId",
    )
    .await;
    (customer_gateway_id, vpn_gateway_id)
}

/// Create one VPN connection carrying `extra`, requiring success, and answer the body the create
/// reported.
async fn create_connection(case: &str, router: &MultiServiceRouter, extra: &[Param]) -> String {
    let (customer_gateway_id, vpn_gateway_id) = gateway_pair(case, router).await;
    let mut params = vec![
        param("CustomerGatewayId", &customer_gateway_id),
        param("Type", ec2::state::GATEWAY_TYPE_IPSEC_1),
        param("VpnGatewayId", &vpn_gateway_id),
    ];
    params.extend(extra.iter().cloned());
    let (status, body) = call(router, "CreateVpnConnection", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateVpnConnection, got {status} with body \
         {body}"
    );
    body
}

/// The connection a response carries: the element with a `vpnConnectionId` child.
fn reported_connection<'a, 'i>(
    case: &str,
    parsed: &'a roxmltree::Document<'i>,
) -> roxmltree::Node<'a, 'i> {
    parsed
        .descendants()
        .find(|node| node.is_element() && child(*node, "vpnConnectionId").is_some())
        .unwrap_or_else(|| panic!("case {case:?}: no connection (no <vpnConnectionId>) reported"))
}

/// Each tunnel of the reported connection, as `(outside IP address, the key it reports)` — the
/// key being `None` for a tunnel that reports none at all.
fn reported_tunnels(case: &str, body: &str) -> Vec<(String, Option<String>)> {
    let parsed = document(case, body);
    let connection = reported_connection(case, &parsed);
    let options = child(connection, "options")
        .unwrap_or_else(|| panic!("case {case:?}: the connection reports no <options>: {body}"));
    set_items(options, "tunnelOptionSet")
        .into_iter()
        .map(|tunnel| {
            (
                child_text(tunnel, "outsideIpAddress").unwrap_or_default(),
                child_text(tunnel, "preSharedKey"),
            )
        })
        .collect()
}

/// The `preSharedKeyArn` the reported connection names, or `None` when it names none.
fn reported_secret_arn(case: &str, body: &str) -> Option<String> {
    let parsed = document(case, body);
    child_text(reported_connection(case, &parsed), "preSharedKeyArn")
}

/// The id of the reported connection.
fn reported_id(case: &str, body: &str) -> String {
    first_text(case, body, "vpnConnectionId")
}

/// The connection as `DescribeVpnConnections` reports it.
async fn described(case: &str, router: &MultiServiceRouter, vpn_connection_id: &str) -> String {
    let (status, body) = call(
        router,
        "DescribeVpnConnections",
        &[param("VpnConnectionId.1", vpn_connection_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeVpnConnections, got {status} with body \
         {body}"
    );
    body
}

/// What Secrets Manager's OWN read answers for `secret_id`: the fields its current value states,
/// or `None` when that service holds no such secret.
///
/// The handle a connection publishes as `preSharedKeyArn` has to resolve where a client would
/// look it up, so it is read through that service's own `GetSecretValue` — the awsJson1_1 wire
/// Secrets Manager speaks — rather than compared against text this suite formats.
async fn secret_fields(router: &MultiServiceRouter, secret_id: &str) -> Option<BTreeMap<String, String>> {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://secretsmanager.{REGION}.amazonaws.com/"))
        .header("host", format!("secretsmanager.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", "secretsmanager.GetSecretValue")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/\
                 secretsmanager/aws4_request, SignedHeaders=host, Signature=unverified"
            ),
        )
        .body(bytes::Bytes::from(
            json!({ "SecretId": secret_id }).to_string(),
        ))
        .expect("a well-formed Secrets Manager request");
    let response = router.dispatch(request).await;
    if response.status().as_u16() != 200 {
        return None;
    }
    let body: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    let text = body.get("SecretString")?.as_str()?.to_string();
    let fields: BTreeMap<String, String> =
        serde_json::from_str(&text).expect("the key secret states a JSON object of text fields");
    Some(fields)
}

/// Whether `value` is a pre-shared key the API accepts: "allowed characters are alphanumeric
/// characters, periods (.), and underscores (_). Must be between 8 and 64 characters in length
/// and cannot start with zero (0)" (`VpnTunnelOptionsSpecification$PreSharedKey`), spelled here
/// independently of the service so the suite pins the published rule.
fn is_a_published_key(value: &str) -> bool {
    (8..=64).contains(&value.chars().count())
        && !value.starts_with('0')
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '.' | '_'))
}

/// One `ModifyVpnTunnelOptions` call naming the tunnel at `outside_ip_address` of
/// `vpn_connection_id`, carrying `fields` and nothing else.
async fn modify(
    router: &MultiServiceRouter,
    vpn_connection_id: &str,
    outside_ip_address: &str,
    fields: &[Param],
) -> (u16, String) {
    let mut params = vec![
        param("VpnConnectionId", vpn_connection_id),
        param("VpnTunnelOutsideIpAddress", outside_ip_address),
    ];
    params.extend(fields.iter().cloned());
    call(router, "ModifyVpnTunnelOptions", &params).await
}

/// The same call, requiring success, as the body it reported.
async fn modified(
    case: &str,
    router: &MultiServiceRouter,
    vpn_connection_id: &str,
    outside_ip_address: &str,
    fields: &[Param],
) -> String {
    let (status, body) = modify(router, vpn_connection_id, outside_ip_address, fields).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ModifyVpnTunnelOptions, got {status} with body \
         {body}"
    );
    body
}

/// One row of the create table: the mode the request names (`None` for a request that names
/// none) and whether the keys then live in the connection's secret.
struct CreateCase {
    case: &'static str,
    extra: Vec<Param>,
    in_secrets_manager: bool,
}

/// A create puts the keys of the connection's tunnels in the place the request asked for, and
/// reports them from there and nowhere else.
#[tokio::test]
async fn a_create_keeps_the_keys_where_the_storage_mode_names() {
    let rows = vec![
        CreateCase {
            case: "no storage mode named at all",
            extra: Vec::new(),
            in_secrets_manager: false,
        },
        CreateCase {
            case: "the standard mode named explicitly",
            extra: vec![param(
                "PreSharedKeyStorage",
                ec2::state::PRE_SHARED_KEY_STORAGE_STANDARD,
            )],
            in_secrets_manager: false,
        },
        CreateCase {
            case: "the Secrets Manager mode",
            extra: vec![param(
                "PreSharedKeyStorage",
                ec2::state::PRE_SHARED_KEY_STORAGE_SECRETS_MANAGER,
            )],
            in_secrets_manager: true,
        },
        CreateCase {
            case: "the Secrets Manager mode with a key the request names for one tunnel",
            extra: vec![
                param(
                    "PreSharedKeyStorage",
                    ec2::state::PRE_SHARED_KEY_STORAGE_SECRETS_MANAGER,
                ),
                param("Options.TunnelOptions.1.PreSharedKey", "Branch.office_1"),
            ],
            in_secrets_manager: true,
        },
        CreateCase {
            case: "the Secrets Manager mode on tunnels addressed with IPv6",
            extra: vec![
                param(
                    "PreSharedKeyStorage",
                    ec2::state::PRE_SHARED_KEY_STORAGE_SECRETS_MANAGER,
                ),
                param("Options.OutsideIpAddressType", "Ipv6"),
            ],
            in_secrets_manager: true,
        },
    ];

    for row in rows {
        let case = row.case;
        // One emulator per row, so a row's own store holds only what it created.
        let router = emulator();
        let created = create_connection(case, &router, &row.extra).await;
        let vpn_connection_id = reported_id(case, &created);
        // Every member of the answer reads back through the describe, so the create and the
        // read cannot disagree about where a key is.
        for (read, body) in [
            ("the create", created.clone()),
            (
                "the describe",
                described(case, &router, &vpn_connection_id).await,
            ),
        ] {
            let case = format!("{case} as {read} reports it");
            let case = case.as_str();
            let tunnels = reported_tunnels(case, &body);
            assert_eq!(
                tunnels.len(),
                2,
                "case {case:?}: a connection is brought up with two tunnels, got {tunnels:?}"
            );
            let secret_arn = reported_secret_arn(case, &body);
            if !row.in_secrets_manager {
                assert_eq!(
                    secret_arn, None,
                    "case {case:?}: a connection whose keys the VPN service holds names no \
                     secret, got {secret_arn:?}"
                );
                for (address, key) in &tunnels {
                    let key = key.clone().unwrap_or_default();
                    assert!(
                        is_a_published_key(&key),
                        "case {case:?}: the tunnel at {address} must report a published key, \
                         got {key:?}"
                    );
                }
                continue;
            }

            let secret_arn = secret_arn.unwrap_or_else(|| {
                panic!("case {case:?}: a connection whose keys Secrets Manager holds names the \
                        secret, got {body}")
            });
            for (address, key) in &tunnels {
                assert_eq!(
                    key, &None,
                    "case {case:?}: the tunnel at {address} must report no key of its own, got \
                     {key:?}"
                );
            }
            let fields = secret_fields(&router, &secret_arn).await.unwrap_or_else(|| {
                panic!("case {case:?}: Secrets Manager must hold the secret {secret_arn}")
            });
            let addressed: BTreeSet<String> =
                tunnels.iter().map(|(address, _)| address.clone()).collect();
            let stated: BTreeSet<String> = fields.keys().cloned().collect();
            assert_eq!(
                stated, addressed,
                "case {case:?}: the secret must state one field per tunnel outside address, \
                 got {stated:?} for {addressed:?}"
            );
            for (address, key) in &fields {
                assert!(
                    is_a_published_key(key),
                    "case {case:?}: the key the secret holds for {address} must be a published \
                     key, got {key:?}"
                );
            }
        }
    }
}

/// A storage change names ONE tunnel, so it moves that tunnel's key and leaves the other where
/// it is — in both directions, and for a request that names nothing but the mode.
#[tokio::test]
async fn a_modify_moves_the_named_tunnel_s_key_and_leaves_the_other() {
    let case = "a connection whose keys the VPN service holds";
    let router = emulator();
    let created = create_connection(case, &router, &[]).await;
    let vpn_connection_id = reported_id(case, &created);
    let held = reported_tunnels(case, &created);
    let (first, first_key) = held[0].clone();
    let (second, second_key) = held[1].clone();
    let first_key = first_key.expect("a tunnel in standard storage reports its key");
    let second_key = second_key.expect("a tunnel in standard storage reports its key");

    // The storage-only change: an empty TunnelOptions specification, which on this wire is
    // every form an empty one can take, beside the mode the key moves to.
    let moved = modified(
        case,
        &router,
        &vpn_connection_id,
        &first,
        &[param(
            "PreSharedKeyStorage",
            ec2::state::PRE_SHARED_KEY_STORAGE_SECRETS_MANAGER,
        )],
    )
    .await;
    let secret_arn = reported_secret_arn(case, &moved)
        .unwrap_or_else(|| panic!("case {case:?}: the connection must name its secret: {moved}"));
    let tunnels: BTreeMap<String, Option<String>> =
        reported_tunnels(case, &moved).into_iter().collect();
    assert_eq!(
        tunnels.get(&first),
        Some(&None),
        "case {case:?}: the moved tunnel must report no key of its own"
    );
    assert_eq!(
        tunnels.get(&second),
        Some(&Some(second_key.clone())),
        "case {case:?}: the other tunnel must keep the key it is running with"
    );
    let fields = secret_fields(&router, &secret_arn)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: Secrets Manager must hold {secret_arn}"));
    assert_eq!(
        fields,
        BTreeMap::from([(first.clone(), first_key.clone())]),
        "case {case:?}: the secret must hold the moved tunnel's own key and nothing else"
    );

    // The second tunnel moves too: one secret per connection, now stating both tunnels.
    let both = modified(
        case,
        &router,
        &vpn_connection_id,
        &second,
        &[param(
            "PreSharedKeyStorage",
            ec2::state::PRE_SHARED_KEY_STORAGE_SECRETS_MANAGER,
        )],
    )
    .await;
    assert_eq!(
        reported_secret_arn(case, &both),
        Some(secret_arn.clone()),
        "case {case:?}: a second tunnel moving into storage must not mint a second secret"
    );
    let fields = secret_fields(&router, &secret_arn)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: Secrets Manager must hold {secret_arn}"));
    assert_eq!(
        fields,
        BTreeMap::from([
            (first.clone(), first_key.clone()),
            (second.clone(), second_key.clone()),
        ]),
        "case {case:?}: the secret must hold one key per tunnel in that storage"
    );

    // And back: the key the secret held is reported by the tunnel again.
    let back = modified(
        case,
        &router,
        &vpn_connection_id,
        &first,
        &[param(
            "PreSharedKeyStorage",
            ec2::state::PRE_SHARED_KEY_STORAGE_STANDARD,
        )],
    )
    .await;
    let tunnels: BTreeMap<String, Option<String>> =
        reported_tunnels(case, &back).into_iter().collect();
    assert_eq!(
        tunnels.get(&first),
        Some(&Some(first_key.clone())),
        "case {case:?}: a tunnel back in standard storage reports the key it is running with"
    );
    let fields = secret_fields(&router, &secret_arn)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: Secrets Manager must hold {secret_arn}"));
    assert_eq!(
        fields,
        BTreeMap::from([(second.clone(), second_key.clone())]),
        "case {case:?}: the secret must no longer hold the key the tunnel took back"
    );

    // The last tunnel leaving storage leaves no key for a secret to hold, so the connection
    // names none and the secret is gone.
    let empty = modified(
        case,
        &router,
        &vpn_connection_id,
        &second,
        &[param(
            "PreSharedKeyStorage",
            ec2::state::PRE_SHARED_KEY_STORAGE_STANDARD,
        )],
    )
    .await;
    assert_eq!(
        reported_secret_arn(case, &empty),
        None,
        "case {case:?}: a connection with no key in storage names no secret"
    );
    assert_eq!(
        secret_fields(&router, &secret_arn).await,
        None,
        "case {case:?}: the secret that held no key must be gone"
    );
    let read = described(case, &router, &vpn_connection_id).await;
    let tunnels: BTreeMap<String, Option<String>> =
        reported_tunnels(case, &read).into_iter().collect();
    assert_eq!(
        tunnels,
        BTreeMap::from([
            (first, Some(first_key)),
            (second, Some(second_key)),
        ]),
        "case {case:?}: the describe must report the keys the tunnels are running with"
    );
}

/// A key the REQUEST names is stored in the place the storage mode names and reported from
/// nowhere else; a value outside the charset that member publishes is refused and leaves the
/// place exactly as it was.
///
/// The accepted rows span the published length at both bounds and the two punctuation characters
/// the charset admits; the refused rows span each clause of that sentence — too short, too long,
/// a leading zero, and a character outside the set.
#[tokio::test]
async fn a_key_the_request_names_goes_to_the_place_the_mode_names() {
    // `(case, the key the request names, whether the member accepts it)`.
    let rows: [(&str, &str, bool); 8] = [
        ("the shortest published key", "Eight123", true),
        (
            "the longest published key",
            "Abcdefghij1234567890Abcdefghij1234567890Abcdefghij1234567890ABCD",
            true,
        ),
        ("a key carrying a period", "branch.office.1", true),
        ("a key carrying an underscore", "branch_office_1", true),
        ("a key one character short", "Seven12", false),
        (
            "a key one character past the limit",
            "Abcdefghij1234567890Abcdefghij1234567890Abcdefghij1234567890ABCDE",
            false,
        ),
        ("a key starting with zero", "0leadingzero", false),
        ("a key carrying a hyphen", "has-a-hyphen1", false),
    ];

    for (case, key, accepted) in rows {
        assert_eq!(
            is_a_published_key(key),
            accepted,
            "case {case:?}: the row must state what the published charset says about {key:?}"
        );
        let router = emulator();
        let created = create_connection(case, &router, &[]).await;
        let vpn_connection_id = reported_id(case, &created);
        let (address, held_key) = reported_tunnels(case, &created)[0].clone();
        let held_key = held_key.expect("a tunnel in standard storage reports its key");

        let (status, body) = modify(
            &router,
            &vpn_connection_id,
            &address,
            &[
                param(
                    "PreSharedKeyStorage",
                    ec2::state::PRE_SHARED_KEY_STORAGE_SECRETS_MANAGER,
                ),
                param("TunnelOptions.PreSharedKey", key),
            ],
        )
        .await;

        if !accepted {
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400 for a key outside the published charset, got \
                 {status} with body {body}"
            );
            assert_eq!(
                super::ec2_query::error_code(&body),
                ec2::state::INVALID_PARAMETER_VALUE,
                "case {case:?}: expected the parameter-value code, got the body {body}"
            );
            assert_eq!(
                super::ec2_query::error_message(&body),
                MALFORMED_KEY_MESSAGE,
                "case {case:?}: expected the sentence EC2 words for that parameter, got {body}"
            );
            assert!(
                !body.contains(key),
                "case {case:?}: the refusal must not echo the key, got {body}"
            );
            let read = described(case, &router, &vpn_connection_id).await;
            assert_eq!(
                reported_secret_arn(case, &read),
                None,
                "case {case:?}: a refused modify must leave the connection naming no secret"
            );
            let tunnels: BTreeMap<String, Option<String>> =
                reported_tunnels(case, &read).into_iter().collect();
            assert_eq!(
                tunnels.get(&address),
                Some(&Some(held_key.clone())),
                "case {case:?}: a refused modify must leave the tunnel's key where it was"
            );
            continue;
        }

        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 for a published key, got {status} with body {body}"
        );
        let secret_arn = reported_secret_arn(case, &body)
            .unwrap_or_else(|| panic!("case {case:?}: the connection must name its secret"));
        let tunnels: BTreeMap<String, Option<String>> =
            reported_tunnels(case, &body).into_iter().collect();
        assert_eq!(
            tunnels.get(&address),
            Some(&None),
            "case {case:?}: a tunnel whose key the secret holds reports none of its own"
        );
        let fields = secret_fields(&router, &secret_arn)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: Secrets Manager must hold {secret_arn}"));
        assert_eq!(
            fields.get(&address).map(String::as_str),
            Some(key),
            "case {case:?}: the secret must hold the key the request named"
        );
    }
}

/// A storage mode outside the catalog the member publishes names neither place, so both
/// operations refuse it and nothing moves.
#[tokio::test]
async fn a_storage_mode_outside_the_published_catalog_is_refused() {
    // Every form a value outside "Standard … or SecretsManager" can take: another place
    // entirely, each published value in another case, and no value at all.
    let rows = [
        "Vault",
        "secretsmanager",
        "STANDARD",
        "standard",
        "SecretsManager ",
        "",
    ];

    for value in rows {
        let case = format!("the storage mode {value:?}");
        let case = case.as_str();
        let router = emulator();
        let (customer_gateway_id, vpn_gateway_id) = gateway_pair(case, &router).await;
        let (status, body) = call(
            &router,
            "CreateVpnConnection",
            &[
                param("CustomerGatewayId", &customer_gateway_id),
                param("Type", ec2::state::GATEWAY_TYPE_IPSEC_1),
                param("VpnGatewayId", &vpn_gateway_id),
                param("PreSharedKeyStorage", value),
            ],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 from CreateVpnConnection, got {status} with body \
             {body}"
        );
        assert_eq!(
            super::ec2_query::error_code(&body),
            ec2::state::INVALID_PARAMETER_VALUE,
            "case {case:?}: expected the parameter-value code from the create, got {body}"
        );

        // And the same value on the modify, against a connection that really has that tunnel.
        let created = create_connection(case, &router, &[]).await;
        let vpn_connection_id = reported_id(case, &created);
        let (address, held_key) = reported_tunnels(case, &created)[0].clone();
        let (status, body) = modify(
            &router,
            &vpn_connection_id,
            &address,
            &[param("PreSharedKeyStorage", value)],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 from ModifyVpnTunnelOptions, got {status} with \
             body {body}"
        );
        assert_eq!(
            super::ec2_query::error_code(&body),
            ec2::state::INVALID_PARAMETER_VALUE,
            "case {case:?}: expected the parameter-value code from the modify, got {body}"
        );
        let read = described(case, &router, &vpn_connection_id).await;
        assert_eq!(
            reported_secret_arn(case, &read),
            None,
            "case {case:?}: a refused modify must leave the connection naming no secret"
        );
        let tunnels: BTreeMap<String, Option<String>> =
            reported_tunnels(case, &read).into_iter().collect();
        assert_eq!(
            tunnels.get(&address),
            Some(&held_key),
            "case {case:?}: a refused modify must leave the tunnel's key where it was"
        );
    }
}
