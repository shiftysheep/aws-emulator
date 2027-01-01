// SPDX-License-Identifier: CC0-1.0

//! WHICH calls a Region holding a SECONDARY replica of a user pool serves, driven
//! through the router exactly as an SDK drives it (`POST /` with `X-Amz-Target:
//! AWSCognitoIdentityProviderService.<Op>`).
//!
//! The RULE under test, in two halves:
//!
//! * A secondary replica reports `INACTIVE` while "the replica has been created,
//!   but is not accepting requests for end-users", and `UpdateUserPoolReplica` is
//!   what "modif[ies] the status to activate or deactivate the replica"
//!   (`smithy_query(query="shape",shape="UserPoolReplicaType")`). So until a call
//!   has set `ACTIVE`, the Region holding that replica serves NO end-user request
//!   of the pool — every one of them is refused `OperationNotEnabledException`,
//!   HTTP 400, with the fixed sentence of that class, which "is thrown when an
//!   operation is not available in the current region… This can occur when
//!   attempting to perform operations that are not supported in secondary replica
//!   regions"
//!   (`smithy_query(query="shape",shape="OperationNotEnabledException")`) — and
//!   from then on it serves the end-user calls that only READ a user.
//! * "The primary replica supports all end user and administrator operations",
//!   while "the secondary replica supports a limited set of end user and
//!   administrator operations" (`UserPoolReplicaType.Role`): an administrator
//!   operation outside that set is refused in the replica Region whatever the
//!   replica reports, while the administrator reads of a replicated user — the
//!   user and its devices — are served there throughout.
//!
//! The Region a request reached is the one it NAMES: its SigV4 credential scope
//! for a signed administrator call, and the regional endpoint host for an
//! end-user call, which the model marks `@optionalAuth` and an SDK sends
//! unsigned. The pool's own Region is the control for every row: it answers each
//! of these calls at the same instants.
//!
//! Why the `ACTIVE` rows expect the end-user reads to be SERVED: the recorded
//! behaviour this rule comes from refuses each of them while the replica is not
//! accepting end-user requests and serves it once the replica has been activated,
//! which is also what `UserPoolReplicaType.Status` describes `INACTIVE` as. What an
//! ACTIVE secondary replica still withholds is a call that creates or changes a
//! user, which the sibling suites
//! (`negative_device_secrets_and_replica_user_state_writes`,
//! `device_and_credential_write_scope`) pin.
//!
//! Every pool, app client, user, device, token and replica here is real: it comes
//! from `CreateUserPool`, `CreateUserPoolClient`, `AdminCreateUser`,
//! `AdminSetUserPassword`, `AdminInitiateAuth`, `ConfirmDevice` and
//! `CreateUserPoolReplica` over the wire.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::device_and_credential_write_scope::{call_unsigned, regional_host};
use super::saml_signing_certificate::{call, error_code, error_message, ok, router};

/// The Region the pool is created in, which holds its primary replica.
const PRIMARY_REGION: &str = "us-east-1";

/// The Region the replica is added to.
const REPLICA_REGION: &str = "eu-west-1";

/// The user every row acts on.
const USERNAME: &str = "ada";

/// A password satisfying a default pool's password policy.
const PASSWORD: &str = "Passw0rd!2024";

/// The configuration a pool needs to be replicated at all: "you must use a
/// multi-region key to enable multi-region replication for a user pool"
/// (`smithy_query(query="shape",shape="KeyConfigurationType")`), which this suite
/// names without creating one, exactly as the sibling replica suites do.
const MULTI_REGION_KEY_ARN: &str = "arn:aws:kms:us-east-1:123456789012:key/multi-region-example";

/// The refusal a call the Region it reached does not serve earns: fixed text for
/// this error class, naming neither the Region, the operation nor the pool.
const NOT_ENABLED: (u16, &str, &str) = (
    400,
    "OperationNotEnabledException",
    "This operation is not enabled in this region for this User Pool",
);

/// A created pool, its app client, and the credentials of one signed-in user of it.
struct Fixture {
    user_pool_id: String,
    client_id: String,
    access_token: String,
    refresh_token: String,
    device_key: String,
}

/// Create a replicable pool that remembers devices in [`PRIMARY_REGION`], an app
/// client of it, and a signed-in user with a confirmed device.
async fn fixture(router: &MultiServiceRouter, pool_name: &str) -> Fixture {
    let created = ok(
        router,
        PRIMARY_REGION,
        "CreateUserPool",
        &json!({
            "PoolName": pool_name,
            "UserPoolTier": "ESSENTIALS",
            "KeyConfiguration": {
                "KeyType": "CUSTOMER_MANAGED_KEY",
                "KmsKeyArn": MULTI_REGION_KEY_ARN,
            },
            "DeviceConfiguration": {
                "ChallengeRequiredOnNewDevice": false,
                "DeviceOnlyRememberedOnUserPrompt": false,
            },
        }),
    )
    .await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPool must mint an id, got {created}"))
        .to_string();
    let client = ok(
        router,
        PRIMARY_REGION,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": format!("{pool_name}-client"),
            "ExplicitAuthFlows": ["ALLOW_ADMIN_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        }),
    )
    .await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPoolClient must mint an id, got {client}"))
        .to_string();
    ok(
        router,
        PRIMARY_REGION,
        "AdminCreateUser",
        &json!({ "UserPoolId": user_pool_id, "Username": USERNAME, "MessageAction": "SUPPRESS" }),
    )
    .await;
    ok(
        router,
        PRIMARY_REGION,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "Password": PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    let signed_in = ok(
        router,
        PRIMARY_REGION,
        "AdminInitiateAuth",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientId": client_id,
            "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": USERNAME, "PASSWORD": PASSWORD },
        }),
    )
    .await;
    let result = &signed_in["AuthenticationResult"];
    let access_token = result["AccessToken"]
        .as_str()
        .unwrap_or_else(|| panic!("a sign-in must issue an access token, got {signed_in}"))
        .to_string();
    let refresh_token = result["RefreshToken"]
        .as_str()
        .unwrap_or_else(|| panic!("a sign-in must issue a refresh token, got {signed_in}"))
        .to_string();
    let device_key = result["NewDeviceMetadata"]["DeviceKey"]
        .as_str()
        .unwrap_or_else(|| panic!("a sign-in must mint a device key, got {signed_in}"))
        .to_string();
    ok(
        router,
        PRIMARY_REGION,
        "ConfirmDevice",
        &json!({
            "AccessToken": access_token,
            "DeviceKey": device_key,
            "DeviceSecretVerifierConfig": {
                "PasswordVerifier": "ZGV2aWNlLXBhc3N3b3JkLXZlcmlmaWVy",
                "Salt": "ZGV2aWNlLXNhbHQ",
            },
            "DeviceName": "laptop",
        }),
    )
    .await;
    Fixture {
        user_pool_id,
        client_id,
        access_token,
        refresh_token,
        device_key,
    }
}

/// Replicate `user_pool_id` into [`REPLICA_REGION`] from its own Region.
async fn replicate(router: &MultiServiceRouter, user_pool_id: &str) {
    ok(
        router,
        PRIMARY_REGION,
        "CreateUserPoolReplica",
        &json!({ "UserPoolId": user_pool_id, "RegionName": REPLICA_REGION }),
    )
    .await;
}

/// Set the status of the replica of `user_pool_id` in [`REPLICA_REGION`].
async fn set_replica_status(router: &MultiServiceRouter, user_pool_id: &str, status: &str) {
    let updated = ok(
        router,
        PRIMARY_REGION,
        "UpdateUserPoolReplica",
        &json!({
            "UserPoolId": user_pool_id,
            "RegionName": REPLICA_REGION,
            "Status": status,
        }),
    )
    .await;
    assert_eq!(
        updated["UserPoolReplica"]["Status"].as_str(),
        Some(status),
        "the update must answer the status it stored, got {updated}"
    );
}

/// One end-user call: what it asks for, and the body that asks for it.
struct EndUserCall {
    case: &'static str,
    operation: &'static str,
    body: Value,
}

/// The end-user surface this suite drives, spanning what the rule generalises
/// over: the user's own profile, its authentication factors, one of its devices,
/// every device it holds, its passkeys, and a refresh of its tokens — which
/// between them cover the self-service calls a replicated pool's user makes.
fn end_user_calls(fixture: &Fixture) -> Vec<EndUserCall> {
    vec![
        EndUserCall {
            case: "the signed-in user's own profile",
            operation: "GetUser",
            body: json!({ "AccessToken": fixture.access_token }),
        },
        EndUserCall {
            case: "the signed-in user's authentication factors",
            operation: "GetUserAuthFactors",
            body: json!({ "AccessToken": fixture.access_token }),
        },
        EndUserCall {
            case: "one remembered device of the signed-in user",
            operation: "GetDevice",
            body: json!({
                "AccessToken": fixture.access_token,
                "DeviceKey": fixture.device_key,
            }),
        },
        EndUserCall {
            case: "every remembered device of the signed-in user",
            operation: "ListDevices",
            body: json!({ "AccessToken": fixture.access_token }),
        },
        EndUserCall {
            case: "the signed-in user's passkeys",
            operation: "ListWebAuthnCredentials",
            body: json!({ "AccessToken": fixture.access_token }),
        },
        EndUserCall {
            case: "a refresh of the user's tokens",
            operation: "GetTokensFromRefreshToken",
            body: json!({
                "RefreshToken": fixture.refresh_token,
                "ClientId": fixture.client_id,
                "DeviceKey": fixture.device_key,
            }),
        },
    ]
}

/// RULE: a Region holding a secondary replica that is not `ACTIVE` is "not
/// accepting requests for end-users", so every end-user call of the pool
/// addressed there is refused `OperationNotEnabledException` with that class's
/// fixed sentence; once the replica is `ACTIVE` the Region serves them; and the
/// pool's own Region serves them at every instant.
#[tokio::test]
async fn a_replica_region_accepts_no_end_user_request_until_it_is_activated() {
    let router = router();
    let fixture = fixture(&router, "replica-end-user").await;
    let calls = end_user_calls(&fixture);

    // The control FIRST: the pool's own Region serves every one of them, so no row
    // below is refused because the call itself cannot be answered.
    for call in &calls {
        let (status, payload) = call_unsigned(
            &router,
            &regional_host(PRIMARY_REGION),
            call.operation,
            &call.body,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: the pool's own Region serves {}, got {status} with {payload}",
            call.case, call.operation
        );
    }

    replicate(&router, &fixture.user_pool_id).await;

    // A replica a create has just added is coming up and is not accepting end-user
    // requests; one a call has DEACTIVATED is not accepting them either, which is
    // the other status `UpdateReplicaStatusType` admits
    // (`smithy_query(query="shape",shape="UpdateReplicaStatusType")`).
    for not_accepting in ["the replica a create has just added", "a deactivated replica"] {
        if not_accepting == "a deactivated replica" {
            set_replica_status(&router, &fixture.user_pool_id, "INACTIVE").await;
        }
        for call in &calls {
            let (status, payload) = call_unsigned(
                &router,
                &regional_host(REPLICA_REGION),
                call.operation,
                &call.body,
            )
            .await;
            assert_eq!(
                (status, error_code(&payload), error_message(&payload)),
                NOT_ENABLED,
                "case {not_accepting:?} / {:?}: {} must be refused in the replica Region, got \
                 {status} with {payload}",
                call.case,
                call.operation
            );
        }
    }

    // Activated, the same Region serves the same calls: what an ACTIVE secondary
    // replica withholds is a call that creates or changes a user, not a read.
    set_replica_status(&router, &fixture.user_pool_id, "ACTIVE").await;
    for call in &calls {
        let (status, payload) = call_unsigned(
            &router,
            &regional_host(REPLICA_REGION),
            call.operation,
            &call.body,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: an ACTIVE replica Region serves {}, got {status} with {payload}",
            call.case, call.operation
        );
    }
}

/// RULE: the administrator operations a secondary replica Region does not serve
/// are refused there `OperationNotEnabledException` whatever the replica reports,
/// while the administrator READS of the replicated user it does serve answer in
/// that Region at the same instants — and the pool's own Region serves both.
#[tokio::test]
async fn a_replica_region_serves_the_administrator_reads_it_supports_and_no_other() {
    let router = router();
    let fixture = fixture(&router, "replica-admin-reads").await;
    let user = json!({ "UserPoolId": fixture.user_pool_id, "Username": USERNAME });
    replicate(&router, &fixture.user_pool_id).await;

    // The rows differ along the administrator read: the user's authentication
    // factors, which a replica Region does not serve at all, beside the reads of the
    // replicated user and its devices, which it does.
    for status_now in ["CREATING or INACTIVE", "ACTIVE"] {
        if status_now == "ACTIVE" {
            set_replica_status(&router, &fixture.user_pool_id, "ACTIVE").await;
        }
        let (status, payload) = call(
            &router,
            REPLICA_REGION,
            "AdminGetUserAuthFactors",
            &user,
        )
        .await;
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            NOT_ENABLED,
            "case {status_now:?}: AdminGetUserAuthFactors must be refused in the replica Region, \
             got {status} with {payload}"
        );
        for (case, operation) in [
            ("the replicated user", "AdminGetUser"),
            ("the replicated user's devices", "AdminListDevices"),
        ] {
            let (status, payload) = call(&router, REPLICA_REGION, operation, &user).await;
            assert_eq!(
                status, 200,
                "case {status_now:?} / {case:?}: the replica Region serves {operation}, got \
                 {status} with {payload}"
            );
        }
    }

    // CONTROL: the pool's own Region, which "supports all end user and administrator
    // operations", answers the refused one too.
    let served = ok(
        &router,
        PRIMARY_REGION,
        "AdminGetUserAuthFactors",
        &user,
    )
    .await;
    assert_eq!(
        served["Username"].as_str(),
        Some(USERNAME),
        "the pool's own Region serves AdminGetUserAuthFactors, got {served}"
    );
}
