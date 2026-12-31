// SPDX-License-Identifier: CC0-1.0

//! Updating one Wickr security group, driven over HTTP against one running
//! emulator.
//!
//! Every case here goes through the real multi-service router — route
//! resolution, restJson1 deserialization, modelled-constraint validation, the
//! handler, and response serialization — so what it asserts is the wire
//! behaviour a client sees, not an internal call.
//!
//! The rules under test, and where each comes from:
//!
//! * `UpdateSecurityGroup` "updates the properties of an existing security group
//!   in a Wickr network, such as its name or settings", and every member of its
//!   request besides the two path labels is optional, so a member the request
//!   names is written as it stands and a member it leaves out keeps the value
//!   already stored. A structure or list member is one member: naming it writes
//!   that value whole.
//! * Its response carries "the updated security group details, including the new
//!   settings", and `SecurityGroup$modified` is "the timestamp when the security
//!   group was last modified", so the group the update answers with is the record
//!   `GetSecurityGroup` reads back and its `modified` instant is no earlier than
//!   the one the create left.
//! * `federationMode` takes one of "0 (none), 1 (federated - all networks), 2
//!   (restricted - only permitted networks)", so a number outside that set names
//!   no mode at all: a value the API does not admit for the member, refused as a
//!   BAD REQUEST (HTTP 400) naming the member. `enableRestrictedGlobalFederation`
//!   "requires globalFederation to be enabled" and `forceDeviceLockout` "should be
//!   less than lockoutThreshold": a configuration whose members contradict each
//!   other is the modelled `ValidationError` (HTTP 422). Either way it is the
//!   configuration the group would END UP with that is judged.
//! * A "security group … that doesn't exist or has been deleted" answers
//!   `ResourceNotFoundError` (HTTP 404) for an operation that modifies one, in
//!   this API's fixed sentence for a `groupId` naming no group of the network.
//! * `SecurityGroup$isDefault` — "each network has only one default group" — and
//!   `activeMembers` are "the number of active user members currently in the
//!   security group": neither is a property this request carries, so neither
//!   changes when a group is renamed or reconfigured.

use std::sync::Arc;

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_wickr_wickradminapi::state::{
    DEFAULT_FORCE_DEVICE_LOCKOUT, DEFAULT_SECURITY_GROUP_ID, DEFAULT_SECURITY_GROUP_NAME,
    FEDERATION_MODES, SECURITY_GROUP_GONE_MESSAGE,
};

/// The status the model declares for `ResourceNotFoundError` (`@httpError(404)`),
/// which is what an update of a group that is not there is refused with.
const GONE_STATUS: u16 = 404;

/// The status the model declares for `ValidationError` (`@httpError(422)`).
const REFUSED_STATUS: u16 = 422;

/// The status the model declares for `BadRequestError` (`@httpError(400)`), which a value
/// the API does not admit for a settings member is refused with.
const BAD_REQUEST_STATUS: u16 = 400;

/// The status `CreateNetwork` answers a create it carried out with (see
/// `src/ops/create_network.rs`).
const CREATE_NETWORK_STATUS: u16 = 201;

/// A fresh emulator holding only this service, over its own engine, so one test's
/// networks are invisible to another's.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The signature is not the subject here; routing and the handlers are.
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_wickr_wickradminapi::EmulatedService::new(
        engine,
    ));
    router
}

/// One request/response round trip: the HTTP status and the parsed JSON body.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body
        .map(|value| serde_json::to_vec(&value).expect("serialize the request body"))
        .unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "admin.wickr.us-east-1.amazonaws.com")
        // The SigV4 credential scope is how the router picks the service.
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260102/us-east-1/wickr/aws4_request, \
             SignedHeaders=host, Signature=00",
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("build the request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).into_owned()))
    };
    (status, parsed)
}

/// Create a network and return its minted id, failing the test if it was refused.
async fn create_network(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = call(
        router,
        "POST",
        "/networks",
        Some(json!({ "networkName": name, "accessLevel": "STANDARD" })),
    )
    .await;
    assert_eq!(
        status, CREATE_NETWORK_STATUS,
        "CreateNetwork {name:?}: expected {CREATE_NETWORK_STATUS}, got {status} with {body}"
    );
    body["networkId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateNetwork {name:?}: no networkId in {body}"))
        .to_string()
}

/// Create one security group, answering the group the create reported.
async fn create_group(
    router: &MultiServiceRouter,
    network_id: &str,
    name: &str,
    settings: Value,
) -> Value {
    let (status, body) = call(
        router,
        "POST",
        &format!("/networks/{network_id}/security-groups"),
        Some(json!({ "name": name, "securityGroupSettings": settings })),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateSecurityGroup {name:?}: expected 200, got {status} with {body}"
    );
    body["securityGroup"].clone()
}

/// Update one security group with `body`.
async fn update_group(
    router: &MultiServiceRouter,
    network_id: &str,
    group_id: &str,
    body: Value,
) -> (u16, Value) {
    call(
        router,
        "PATCH",
        &format!("/networks/{network_id}/security-groups/{group_id}"),
        Some(body),
    )
    .await
}

/// Read one security group back.
async fn get_group(router: &MultiServiceRouter, network_id: &str, group_id: &str) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("/networks/{network_id}/security-groups/{group_id}"),
        None,
    )
    .await
}

/// The `__type` discriminator of an error body, or `""` when there is none.
fn error_code(body: &Value) -> String {
    body["__type"].as_str().unwrap_or_default().to_string()
}

/// The member a `ValidationError` names as the one that was refused.
fn refused_field(body: &Value) -> String {
    body["reasons"][0]["field"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The settings a group carries once an update naming `update` has been applied
/// to a group carrying `stored`, computed over the wire form: each named member
/// replaces the stored one, whole, and nothing else is touched.
///
/// This is the rule the test holds the service to, worked out independently of
/// the handler, so a member the handler forgets shows up as a difference here.
fn expected_settings(stored: &Value, update: Option<&Value>) -> Value {
    let mut merged: Map<String, Value> = stored
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new);
    if let Some(members) = update.and_then(Value::as_object) {
        for (member, value) in members {
            merged.insert(member.clone(), with_projected_members(member, value));
        }
    }
    Value::Object(merged)
}

/// `value` as the service reports it once the members it projects onto a reported
/// sub-document are there.
///
/// Three sub-documents of the settings carry a member the request cannot name — the kinds
/// of call beside `calling`'s modelled three, whether the shredder may run unattended, and
/// the pattern form of the password policy — so a request that replaces one of them whole
/// is still reported with them, the first two from the service's fixed policy and the
/// pattern from the minimum length the same request wrote.
fn with_projected_members(member: &str, value: &Value) -> Value {
    let mut named: Map<String, Value> = match value.as_object() {
        Some(object) => object.clone(),
        None => return value.clone(),
    };
    match member {
        "calling" => {
            for projected in [
                "canAddtoCall",
                "canStartGroupCall",
                "canStartRoomCall",
                "canStartScreenShare",
            ] {
                named.insert(projected.to_string(), json!(true));
            }
        }
        "shredder" => {
            named.insert("canProcessInBackground".to_string(), json!(true));
        }
        "passwordRequirements" => {
            let min_length = named["minLength"].as_i64().unwrap_or_default();
            named.insert("regex".to_string(), json!(format!("^.{{{min_length},}}")));
        }
        _ => return value.clone(),
    }
    Value::Object(named)
}

/// The update bodies one group is walked through, each a row of the class the
/// rule generalises over: the name alone, settings alone, both, a member the
/// group already carries and one it does not, a boolean, a number, a list and a
/// structure, each of the last two also replaced whole, and a request naming
/// nothing at all.
fn update_rows() -> Vec<(&'static str, Value)> {
    vec![
        ("the name alone", json!({ "name": "security" })),
        (
            "a setting the group already carries",
            json!({ "securityGroupSettings": { "lockoutThreshold": DEFAULT_FORCE_DEVICE_LOCKOUT + 2 } }),
        ),
        (
            "a name and a setting the group does not carry yet",
            json!({ "name": "operations", "securityGroupSettings": { "maxTtl": 86400 } }),
        ),
        (
            "a mode and the list it restricts",
            json!({
                "securityGroupSettings": {
                    "federationMode": FEDERATION_MODES[2],
                    "permittedNetworks": ["12345678", "87654321"],
                }
            }),
        ),
        (
            "the same list named again, replaced whole",
            json!({ "securityGroupSettings": { "permittedNetworks": ["11111111"] } }),
        ),
        (
            "an empty list",
            json!({ "securityGroupSettings": { "permittedNetworks": [] } }),
        ),
        (
            "a structure member",
            json!({
                "securityGroupSettings": {
                    "calling": { "canVideoCall": true, "forceTcpCall": false }
                }
            }),
        ),
        (
            "the same structure named again, replaced whole",
            json!({ "securityGroupSettings": { "calling": { "canStart11Call": true } } }),
        ),
        (
            "a member only the full settings shape carries",
            json!({
                "securityGroupSettings": {
                    "passwordRequirements": { "minLength": 12, "numbers": 1 }
                }
            }),
        ),
        (
            "a boolean set to false",
            json!({ "securityGroupSettings": { "filesEnabled": false } }),
        ),
        (
            "a number of zero",
            json!({ "securityGroupSettings": { "maxBor": 0 } }),
        ),
        (
            "settings naming no member",
            json!({ "securityGroupSettings": {} }),
        ),
        ("neither name nor settings", json!({})),
    ]
}

#[tokio::test]
async fn an_update_writes_the_members_it_names_and_keeps_the_rest() {
    let router = emulator();
    let network_id = create_network(&router, "sg-update").await;
    let created = create_group(
        &router,
        &network_id,
        "engineering",
        json!({
            "federationMode": FEDERATION_MODES[1],
            "lockoutThreshold": DEFAULT_FORCE_DEVICE_LOCKOUT + 2,
        }),
    )
    .await;
    let group_id = created["id"].as_str().unwrap_or_default().to_string();
    let created_modified = created["modified"].as_i64().unwrap_or_default();

    let mut expected_name = created["name"].clone();
    let mut expected = created["securityGroupSettings"].clone();

    for (case, body) in update_rows() {
        expected = expected_settings(&expected, body.get("securityGroupSettings"));
        if let Some(name) = body.get("name") {
            expected_name = name.clone();
        }

        let (status, answered) = update_group(&router, &network_id, &group_id, body.clone()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} with {answered}"
        );
        let group = answered["securityGroup"].clone();

        assert_eq!(
            group["id"], created["id"],
            "case {case:?}: an update must report the group it was asked about, got {group}"
        );
        assert_eq!(
            group["name"], expected_name,
            "case {case:?}: expected the name {expected_name}, got {group}"
        );
        assert_eq!(
            group["securityGroupSettings"], expected,
            "case {case:?}: expected the settings {expected}, got {group}"
        );
        assert_eq!(
            group["isDefault"],
            json!(false),
            "case {case:?}: an update does not make a group the network's default one, \
             got {group}"
        );
        assert!(
            group["modified"]
                .as_i64()
                .is_some_and(|secs| secs >= created_modified && secs > 0),
            "case {case:?}: modified must be no earlier than the create's \
             {created_modified}, got {group}"
        );

        // READ BACK: the same record, through the operation that reports one group.
        let (status, fetched) = get_group(&router, &network_id, &group_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetSecurityGroup expected 200, got {status} with {fetched}"
        );
        assert_eq!(
            fetched["securityGroup"], group,
            "case {case:?}: GetSecurityGroup must report what the update stored, got {fetched}"
        );
    }

    // Another group of the same network is untouched by all of that.
    let (status, other) = get_group(&router, &network_id, DEFAULT_SECURITY_GROUP_ID).await;
    assert_eq!(
        status, 200,
        "the default group: expected 200, got {status} with {other}"
    );
    assert_eq!(
        other["securityGroup"]["name"],
        json!(DEFAULT_SECURITY_GROUP_NAME),
        "the default group must keep the name it was seeded with, got {other}"
    );

    // The default group is updated like any other, and stays the default one.
    let (status, renamed) = update_group(
        &router,
        &network_id,
        DEFAULT_SECURITY_GROUP_ID,
        json!({
            "name": "everyone",
            "securityGroupSettings": { "lockoutThreshold": DEFAULT_FORCE_DEVICE_LOCKOUT + 3 },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the default group\": expected 200, got {status} with {renamed}"
    );
    assert_eq!(
        renamed["securityGroup"]["name"],
        json!("everyone"),
        "case \"the default group\": expected the new name, got {renamed}"
    );
    assert_eq!(
        renamed["securityGroup"]["isDefault"],
        json!(true),
        "case \"the default group\": it is still the network's default one, got {renamed}"
    );
}

#[tokio::test]
async fn an_update_keeps_the_members_the_group_holds() {
    let router = emulator();
    let network_id = create_network(&router, "sg-members").await;
    let created = create_group(&router, &network_id, "with members", json!({})).await;
    let group_id = created["id"].as_str().unwrap_or_default().to_string();

    let (status, body) = call(
        &router,
        "POST",
        &format!("/networks/{network_id}/users"),
        Some(json!({
            "users": [
                { "username": "a@example.com", "securityGroupIds": [group_id] },
                { "username": "b@example.com", "securityGroupIds": [group_id] },
            ]
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "BatchCreateUser: expected 200, got {status} with {body}"
    );

    let (status, answered) = update_group(
        &router,
        &network_id,
        &group_id,
        json!({
            "name": "renamed",
            "securityGroupSettings": { "lockoutThreshold": DEFAULT_FORCE_DEVICE_LOCKOUT + 4 },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"rename a group with members\": expected 200, got {status} with {answered}"
    );
    assert_eq!(
        answered["securityGroup"]["activeMembers"],
        json!(2),
        "case \"rename a group with members\": membership is not a property this request \
         carries, got {answered}"
    );
    assert_eq!(
        answered["securityGroup"]["botMembers"],
        json!(0),
        "case \"rename a group with members\": nothing here creates a bot, got {answered}"
    );
}

#[tokio::test]
async fn an_update_is_judged_on_the_configuration_the_group_ends_up_with() {
    let router = emulator();
    let network_id = create_network(&router, "sg-judge").await;

    // Every mode the documentation names is accepted, one at a time, on a group
    // created without one.
    let modes = create_group(&router, &network_id, "modes", json!({})).await;
    let modes_id = modes["id"].as_str().unwrap_or_default().to_string();
    for mode in FEDERATION_MODES {
        let (status, answered) = update_group(
            &router,
            &network_id,
            &modes_id,
            json!({ "securityGroupSettings": { "federationMode": mode } }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case \"federationMode {mode}\": expected 200, got {status} with {answered}"
        );
        assert_eq!(
            answered["securityGroup"]["securityGroupSettings"]["federationMode"],
            json!(mode),
            "case \"federationMode {mode}\": expected the mode the update named, got {answered}"
        );
    }

    // A mode outside that set names no mode at all — a value the API does not admit
    // for the member, refused as a bad request — while restricted global federation
    // has nothing to narrow unless global federation is enabled beside it, and an
    // account threshold must stay above the device one: those two are configurations
    // whose members contradict each other.
    //
    // Each row is (case, the update body, the expected error code, and the member a
    // field-level refusal names — `None` where the refusal names no member).
    type Refusal = (&'static str, Value, &'static str, Option<&'static str>);
    let refusals: Vec<Refusal> = vec![
        (
            "a mode below the first one",
            json!({ "securityGroupSettings": { "federationMode": FEDERATION_MODES[0] - 1 } }),
            "BadRequestError",
            None,
        ),
        (
            "a mode one past the last one",
            json!({
                "securityGroupSettings": {
                    "federationMode": FEDERATION_MODES[FEDERATION_MODES.len() - 1] + 1
                }
            }),
            "BadRequestError",
            None,
        ),
        (
            "a mode far outside the set",
            json!({ "securityGroupSettings": { "federationMode": 99 } }),
            "BadRequestError",
            None,
        ),
        (
            "an account threshold at the stored device threshold",
            json!({
                "securityGroupSettings": { "lockoutThreshold": DEFAULT_FORCE_DEVICE_LOCKOUT }
            }),
            "ValidationError",
            None,
        ),
        (
            "an account threshold below the stored device threshold",
            json!({
                "securityGroupSettings": { "lockoutThreshold": DEFAULT_FORCE_DEVICE_LOCKOUT - 1 }
            }),
            "ValidationError",
            None,
        ),
        (
            "restricted global federation with an allow-list but nothing to restrict",
            json!({
                "securityGroupSettings": {
                    "enableRestrictedGlobalFederation": true,
                    "globalFederation": false,
                    "permittedWickrAwsNetworks": [
                        { "region": "eu-west-1", "networkId": "40000004" }
                    ],
                }
            }),
            "ValidationError",
            Some("enableRestrictedGlobalFederation"),
        ),
        (
            "restricted global federation turned on as global federation goes off",
            json!({
                "securityGroupSettings": {
                    "enableRestrictedGlobalFederation": true,
                    "globalFederation": false,
                }
            }),
            "ValidationError",
            Some("enableRestrictedGlobalFederation"),
        ),
    ];
    let before = get_group(&router, &network_id, &modes_id).await.1;
    for (case, body, expected_code, field) in refusals {
        let (status, answered) = update_group(&router, &network_id, &modes_id, body).await;
        let expected_status = if expected_code == "BadRequestError" {
            BAD_REQUEST_STATUS
        } else {
            REFUSED_STATUS
        };
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected {expected_status}, got {status} with {answered}"
        );
        assert_eq!(
            error_code(&answered),
            expected_code,
            "case {case:?}: expected {expected_code}, got {answered}"
        );
        match field {
            Some(field) => assert_eq!(
                refused_field(&answered),
                field,
                "case {case:?}: expected the refusal to name {field}, got {answered}"
            ),
            // A refusal naming no member states its sentence instead, and that sentence
            // carries no part of the submitted settings.
            None => {
                let message = answered["message"].as_str().unwrap_or_default();
                assert!(
                    !message.is_empty() && !message.chars().any(|c| c.is_ascii_digit()),
                    "case {case:?}: expected a sentence carrying no submitted value, \
                     got {answered}"
                );
            }
        }
        let (status, after) = get_group(&router, &network_id, &modes_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the group must still be readable, got {status} with {after}"
        );
        assert_eq!(
            after["securityGroup"], before["securityGroup"],
            "case {case:?}: a refused update must leave the group as it was, got {after}"
        );
    }

    // The prerequisite the configuration needs may be one the group already holds:
    // the same member that was refused above is accepted on a group whose stored
    // settings enable global federation.
    let federated = create_group(
        &router,
        &network_id,
        "federated",
        json!({ "globalFederation": true }),
    )
    .await;
    let federated_id = federated["id"].as_str().unwrap_or_default().to_string();
    let (status, answered) = update_group(
        &router,
        &network_id,
        &federated_id,
        json!({ "securityGroupSettings": { "enableRestrictedGlobalFederation": true } }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the prerequisite is already stored\": expected 200, got {status} with {answered}"
    );
    let settings = answered["securityGroup"]["securityGroupSettings"].clone();
    assert_eq!(
        settings,
        expected_settings(
            &federated["securityGroupSettings"],
            Some(&json!({ "enableRestrictedGlobalFederation": true })),
        ),
        "case \"the prerequisite is already stored\": expected the stored members kept beside \
         the new one, got {answered}"
    );
}

#[tokio::test]
async fn an_update_of_a_security_group_that_is_not_there_is_refused() {
    let router = emulator();
    let network_id = create_network(&router, "sg-gone").await;
    let elsewhere = create_network(&router, "sg-elsewhere").await;
    let created = create_group(&router, &elsewhere, "over there", json!({})).await;
    let elsewhere_group = created["id"].as_str().unwrap_or_default().to_string();
    // Well formed per `NetworkId` (`^[0-9]{8}$`) and never minted by this store.
    let unknown_network = "99999999";

    let rows: Vec<(&str, String, String)> = vec![
        (
            "an unknown group id",
            network_id.clone(),
            "77".to_string(),
        ),
        (
            "an id that is not a number",
            network_id.clone(),
            "engineering".to_string(),
        ),
        (
            "a group of another network",
            network_id.clone(),
            elsewhere_group.clone(),
        ),
        (
            "a network this store never minted",
            unknown_network.to_string(),
            DEFAULT_SECURITY_GROUP_ID.to_string(),
        ),
    ];
    for (case, network, group) in rows {
        let (status, body) = update_group(
            &router,
            &network,
            &group,
            json!({
                "name": "renamed",
                "securityGroupSettings": { "lockoutThreshold": DEFAULT_FORCE_DEVICE_LOCKOUT + 5 },
            }),
        )
        .await;
        assert_eq!(
            status, GONE_STATUS,
            "case {case:?}: expected {GONE_STATUS}, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundError",
            "case {case:?}: expected ResourceNotFoundError, got {body}"
        );
        assert_eq!(
            body["message"].as_str(),
            Some(SECURITY_GROUP_GONE_MESSAGE),
            "case {case:?}: expected the fixed refusal sentence, got {body}"
        );
    }

    // The group of the other network was not renamed by the attempt above.
    let (status, fetched) = get_group(&router, &elsewhere, &elsewhere_group).await;
    assert_eq!(
        status, 200,
        "the group of the other network: expected 200, got {status} with {fetched}"
    );
    assert_eq!(
        fetched["securityGroup"], created,
        "the group of the other network must be untouched, got {fetched}"
    );

    // A network's groups go with the network: once it is deleted there is no group
    // under it to update.
    let (status, deleted) = call(
        &router,
        "DELETE",
        &format!("/networks/{elsewhere}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "DeleteNetwork: expected 200, got {status} with {deleted}"
    );
    let (status, body) = update_group(
        &router,
        &elsewhere,
        &elsewhere_group,
        json!({ "name": "too late" }),
    )
    .await;
    assert_eq!(
        status, GONE_STATUS,
        "case \"after the network was deleted\": expected {GONE_STATUS}, got {status} with {body}"
    );
    assert_eq!(
        body["message"].as_str(),
        Some(SECURITY_GROUP_GONE_MESSAGE),
        "case \"after the network was deleted\": expected the fixed refusal sentence, got {body}"
    );
}
