// SPDX-License-Identifier: CC0-1.0

//! The settings document every operation that reports a security group answers with,
//! driven over HTTP against one running emulator.
//!
//! The rule under test: a security group's `securityGroupSettings` is the service's WHOLE
//! policy for that group — every member of the document has a value from the moment the
//! group exists, the members a request named written over the service's defaults — and
//! every operation that reports a group reports that one document.
//!
//! Where it comes from: `SecurityGroup$securityGroupSettings` is `@required` and documented
//! as "the comprehensive configuration settings that define capabilities and restrictions
//! for members of this security group", and `SecurityGroupSettingsRequest` is "a subset of
//! SecurityGroupSettings containing only the modifiable federation and security settings" —
//! so what a request may name is a subset of what a group carries, and the rest of the
//! document is the service's own policy rather than an absent member.
//!
//! Every case goes through the real multi-service router — route resolution, restJson1
//! deserialization, modelled-constraint validation, the handler and response
//! serialization — so what it asserts is the wire document a client reads.

use std::sync::Arc;

use serde_json::{json, Map, Value};
use service_com_amazonaws_wickr_wickradminapi::state::{
    DEFAULT_FORCE_DEVICE_LOCKOUT, DEFAULT_LOCKOUT_THRESHOLD, DEFAULT_MAX_AUTO_DOWNLOAD_SIZE_BYTES,
    DEFAULT_MAX_TTL_SECONDS, DEFAULT_MAX_UPLOAD_SIZE_BYTES, DEFAULT_PASSWORD_MIN_LENGTH,
    DEFAULT_SECURITY_GROUP_ID, DEFAULT_SHREDDER_INTENSITY, FEDERATION_MODES,
};
use smithy_server_runtime::MultiServiceRouter;

/// The status `CreateNetwork` answers a create it carried out with.
const CREATE_NETWORK_STATUS: u16 = 201;

/// Every member a reported `securityGroupSettings` carries.
///
/// The modelled ones are the member list of
/// `smithy_query(query="shape",shape="SecurityGroupSettings")` less the two the recorded
/// wire does not carry (`enableFileDownload` and `isAtoEnabled`); the rest are the members
/// the recorded wire carries and the on-disk model does not declare, which this service
/// projects from its own fixed policy
/// (`src/ops/types/security_group_settings_wire.rs`).
const SETTINGS_MEMBERS: &[&str] = &[
    "activeDirectoryOutOfSync",
    "allowCombinedDashboard",
    "alwaysReauthenticate",
    "atakPackageValues",
    "awsNetworkType",
    "calling",
    "canAddContact",
    "canChangePassword",
    "canCreateRoom",
    "canStartCall",
    "certificatePinningEnabled",
    "checkForUpdates",
    "chimeLauncherIntegEnabled",
    "enableAtak",
    "enableBotButtonsInRooms",
    "enableClientMetrics",
    "enableCrashReports",
    "enableGuestFederation",
    "enableMlsProtocol",
    "enableNotificationPreview",
    "enableOpenAccessOption",
    "enableRestrictedGlobalFederation",
    "enableRichProfileCard",
    "enableTrustedDataFormat",
    "federationMode",
    "filesEnabled",
    "forceDeviceLockout",
    "forceOpenAccess",
    "forceReadReceipts",
    "friendFinder",
    "globalFederation",
    "inviteUser",
    "isLinkPreviewEnabled",
    "legacyDownload",
    "locationAllowMaps",
    "locationEnabled",
    "lockoutThreshold",
    "maxAutoDownloadSize",
    "maxBor",
    "maxNonSsoSessionMinutes",
    "maxTtl",
    "maxUploadSize",
    "messageForwardingEnabled",
    "onlyShowInNetwork",
    "passwordRequirements",
    "permittedNetworks",
    "permittedWickrAwsNetworks",
    "permittedWickrEnterpriseNetworks",
    "presenceEnabled",
    "quickResponses",
    "readReceiptConfig",
    "showMasterRecoveryKey",
    "shredder",
    "ssoMaxIdleMinutes",
    "trustedDataFormat",
    "useDirectorySearch",
    "useHostedFederatedCalls",
    "verificationMode",
];

/// The members each sub-document of the settings carries, by the member it arrives on.
///
/// Same sources: the modelled members of `CallingSettings`, `PasswordRequirements` and
/// `ShredderSettings`, plus the ones the recorded wire carries beside them, and the two
/// sub-documents the model declares no member of `SecurityGroupSettings` for at all.
const SUB_DOCUMENT_MEMBERS: &[(&str, &[&str])] = &[
    (
        "calling",
        &[
            "canAddtoCall",
            "canStart11Call",
            "canStartGroupCall",
            "canStartRoomCall",
            "canStartScreenShare",
            "canVideoCall",
            "forceTcpCall",
        ],
    ),
    (
        "passwordRequirements",
        &["lowercase", "minLength", "numbers", "regex", "symbols", "uppercase"],
    ),
    (
        "shredder",
        &["canProcessInBackground", "canProcessManually", "intensity"],
    ),
    ("readReceiptConfig", &["status", "timestamp"]),
    ("trustedDataFormat", &["provider", "url"]),
];

/// A fresh emulator holding only this service, over its own engine, so one test's networks
/// are invisible to another's.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The signature is not the subject here; the settings document is.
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

/// Create a network and return its minted id.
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

/// Create one security group, answering the id the create minted for it.
async fn create_group(
    router: &MultiServiceRouter,
    case: &str,
    network_id: &str,
    settings: Value,
) -> String {
    let (status, body) = call(
        router,
        "POST",
        &format!("/networks/{network_id}/security-groups"),
        Some(json!({ "name": case, "securityGroupSettings": settings })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateSecurityGroup expected 200, got {status} with {body}"
    );
    assert_settings_complete(case, "CreateSecurityGroup", &body["securityGroup"]);
    body["securityGroup"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no securityGroup.id in {body}"))
        .to_string()
}

/// The settings `group_id` is reported with by each operation that reports a group: the
/// read, the listing and an update that names nothing.
async fn reported_by_every_operation(
    router: &MultiServiceRouter,
    case: &str,
    network_id: &str,
    group_id: &str,
) -> Vec<(&'static str, Value)> {
    let (status, read) = call(
        router,
        "GET",
        &format!("/networks/{network_id}/security-groups/{group_id}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetSecurityGroup expected 200, got {status} with {read}"
    );

    let (status, listing) = call(
        router,
        "GET",
        &format!("/networks/{network_id}/security-groups"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListSecurityGroups expected 200, got {status} with {listing}"
    );
    let listed = listing["securityGroups"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|group| group["id"] == json!(group_id))
        .unwrap_or_else(|| panic!("case {case:?}: {group_id} is not in the listing {listing}"));

    // An update that names neither a name nor a setting still reports the group's whole
    // effective policy: the answer is the group, not a diff.
    let (status, updated) = call(
        router,
        "PATCH",
        &format!("/networks/{network_id}/security-groups/{group_id}"),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdateSecurityGroup expected 200, got {status} with {updated}"
    );

    vec![
        ("GetSecurityGroup", read["securityGroup"].clone()),
        ("ListSecurityGroups", listed),
        ("UpdateSecurityGroup", updated["securityGroup"].clone()),
    ]
}

/// Every member of the settings document, and of each sub-document, is reported with a
/// value.
fn assert_settings_complete(case: &str, operation: &str, group: &Value) {
    let settings = &group["securityGroupSettings"];
    let reported: Map<String, Value> = settings
        .as_object()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?} via {operation}: no settings in {group}"));
    for member in SETTINGS_MEMBERS {
        assert!(
            reported.get(*member).is_some_and(|value| !value.is_null()),
            "case {case:?} via {operation}: expected securityGroupSettings.{member} to \
             carry a value, got {settings}"
        );
    }
    for (document, members) in SUB_DOCUMENT_MEMBERS {
        let sub = &settings[*document];
        for member in *members {
            assert!(
                sub.get(*member).is_some_and(|value| !value.is_null()),
                "case {case:?} via {operation}: expected {document}.{member} to carry a \
                 value, got {sub}"
            );
        }
    }
}

/// A group is created carrying the whole default policy, with the members the request named
/// written over it, and every operation that reports a group reports that one document.
///
/// The rows differ along what the rule generalises over: how much of the modifiable subset
/// the request names (nothing, one member, several), the kind of each named member (a
/// number, a boolean, a mode, a list of plain ids and a list of structures) and whether the
/// named value equals the service's default or differs from it.
#[tokio::test]
async fn every_reported_group_carries_the_whole_settings_document() {
    let router = emulator();
    let network_id = create_network(&router, "settings-net").await;

    // The group every network is seeded with is reported by the same rule, with no request
    // having named anything.
    for (operation, group) in
        reported_by_every_operation(&router, "the default group", &network_id, DEFAULT_SECURITY_GROUP_ID)
            .await
    {
        assert_settings_complete("the default group", operation, &group);
    }

    let rows: Vec<(&str, Value)> = vec![
        ("no setting named", json!({})),
        (
            "one number, above the default",
            json!({ "lockoutThreshold": DEFAULT_LOCKOUT_THRESHOLD + 1 }),
        ),
        (
            "one number, the default itself",
            json!({ "lockoutThreshold": DEFAULT_LOCKOUT_THRESHOLD }),
        ),
        (
            "one boolean, off",
            json!({ "globalFederation": false, "enableRestrictedGlobalFederation": false }),
        ),
        (
            "a mode and the list it restricts",
            json!({
                "federationMode": FEDERATION_MODES[2],
                "permittedNetworks": ["12345678", "87654321"],
            }),
        ),
        (
            "a list of structures",
            json!({
                "globalFederation": true,
                "enableRestrictedGlobalFederation": true,
                "permittedWickrAwsNetworks": [{ "region": "us-west-2", "networkId": "10000001" }],
            }),
        ),
        (
            "every member of the modifiable subset",
            json!({
                "lockoutThreshold": DEFAULT_LOCKOUT_THRESHOLD + 2,
                "permittedNetworks": ["12345678"],
                "enableGuestFederation": true,
                "globalFederation": true,
                "federationMode": FEDERATION_MODES[1],
                "enableRestrictedGlobalFederation": true,
                "permittedWickrAwsNetworks": [{ "region": "eu-west-1", "networkId": "10000002" }],
                "permittedWickrEnterpriseNetworks": [
                    { "domain": "example.com", "networkId": "20000002" }
                ],
            }),
        ),
    ];

    for (case, requested) in rows {
        let group_id = create_group(&router, case, &network_id, requested.clone()).await;
        let reports = reported_by_every_operation(&router, case, &network_id, &group_id).await;
        let (_, first) = &reports[0];
        for (operation, group) in &reports {
            assert_settings_complete(case, operation, group);
            // The members the request named are the group's, whichever operation reports
            // it; everything else is the service's default for that member.
            for (member, value) in requested.as_object().into_iter().flatten() {
                assert_eq!(
                    group["securityGroupSettings"][member], *value,
                    "case {case:?} via {operation}: expected the requested {member} \
                     {value}, got {group}"
                );
            }
            assert_eq!(
                group["securityGroupSettings"], first["securityGroupSettings"],
                "case {case:?}: every operation reporting a group must report one \
                 document, {operation} answered {group}"
            );
        }
    }
}

/// The values the service's default policy states, read back off a group created naming no
/// setting at all.
///
/// Each is a value this emulator exports as a named constant, and each is asserted on the
/// wire so the document a client reads cannot drift from the policy the store seeds.
#[tokio::test]
async fn the_default_policy_states_the_services_own_values() {
    let router = emulator();
    let network_id = create_network(&router, "defaults-net").await;
    let group_id = create_group(&router, "no setting named", &network_id, json!({})).await;
    let (status, read) = call(
        &router,
        "GET",
        &format!("/networks/{network_id}/security-groups/{group_id}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "GetSecurityGroup: expected 200, got {status} with {read}"
    );
    let settings = read["securityGroup"]["securityGroupSettings"].clone();

    for (member, expected) in [
        ("forceDeviceLockout", json!(DEFAULT_FORCE_DEVICE_LOCKOUT)),
        ("lockoutThreshold", json!(DEFAULT_LOCKOUT_THRESHOLD)),
        ("maxTtl", json!(DEFAULT_MAX_TTL_SECONDS)),
        ("maxUploadSize", json!(DEFAULT_MAX_UPLOAD_SIZE_BYTES)),
        (
            "maxAutoDownloadSize",
            json!(DEFAULT_MAX_AUTO_DOWNLOAD_SIZE_BYTES),
        ),
        ("federationMode", json!(FEDERATION_MODES[1])),
    ] {
        assert_eq!(
            settings[member], expected,
            "the default policy: expected {member} {expected}, got {settings}"
        );
    }
    assert_eq!(
        settings["shredder"]["intensity"],
        json!(DEFAULT_SHREDDER_INTENSITY),
        "the default policy: expected the documented shredder intensity, got {settings}"
    );
    assert_eq!(
        settings["passwordRequirements"]["minLength"],
        json!(DEFAULT_PASSWORD_MIN_LENGTH),
        "the default policy: expected the documented minimum password length, got {settings}"
    );
    // The pattern form of the policy states the same minimum length the five numbers do,
    // so the two cannot disagree.
    assert_eq!(
        settings["passwordRequirements"]["regex"],
        json!(format!("^.{{{DEFAULT_PASSWORD_MIN_LENGTH},}}")),
        "the default policy: expected the pattern form of the minimum length, got {settings}"
    );
    // An account suspension threshold above the device one is the relation
    // `forceDeviceLockout` documents ("Should be less than lockoutThreshold"), asserted on
    // the document the wire carried rather than on the constants behind it.
    let device = settings["forceDeviceLockout"].as_i64().unwrap_or_default();
    let account = settings["lockoutThreshold"].as_i64().unwrap_or_default();
    assert!(
        account > device,
        "the default policy: the account threshold {account} must sit above the device \
         threshold {device}, got {settings}"
    );
}

/// The password policy a group stores decides the pattern reported beside it: the pattern
/// is the policy restated, not a constant.
///
/// The rows span the minimum lengths an update can set, including the one the default
/// policy carries and one either side of it.
#[tokio::test]
async fn the_reported_pattern_follows_the_stored_password_policy() {
    let router = emulator();
    let network_id = create_network(&router, "password-net").await;
    let group_id = create_group(&router, "password policy", &network_id, json!({})).await;

    for min_length in [0, 1, DEFAULT_PASSWORD_MIN_LENGTH - 1, DEFAULT_PASSWORD_MIN_LENGTH, 32] {
        let (status, answered) = call(
            &router,
            "PATCH",
            &format!("/networks/{network_id}/security-groups/{group_id}"),
            Some(json!({
                "securityGroupSettings": {
                    "passwordRequirements": { "minLength": min_length }
                }
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case \"minLength {min_length}\": expected 200, got {status} with {answered}"
        );
        let requirements =
            answered["securityGroup"]["securityGroupSettings"]["passwordRequirements"].clone();
        assert_eq!(
            requirements["regex"],
            json!(format!("^.{{{min_length},}}")),
            "case \"minLength {min_length}\": expected the pattern form of the stored \
             minimum length, got {requirements}"
        );
    }
}
