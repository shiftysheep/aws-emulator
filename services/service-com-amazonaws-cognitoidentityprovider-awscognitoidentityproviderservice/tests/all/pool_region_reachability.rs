// SPDX-License-Identifier: CC0-1.0

//! WHICH Region answers for a user pool, and which of its Regions serves an
//! operation at all.
//!
//! Two rules are under test, both about the Region a request was addressed to
//! rather than about anything the request carries.
//!
//! * WHERE A POOL EXISTS. A user pool lives in the Region it was created in and
//!   reaches another Region only as a replica of itself, added there by
//!   `CreateUserPoolReplica`. So the Regions that HOLD a pool are the one
//!   holding its primary replica and the ones holding a secondary replica, and
//!   no other: a request naming the pool — by its `UserPoolId`, or by an access
//!   token the pool minted — through any other Region's endpoint resolves no
//!   pool of that id and is refused as the absent pool it is there,
//!   `ResourceNotFoundException`, which "is thrown when the Amazon Cognito
//!   service can't find the requested resource"
//!   (`smithy_query(query="doc",shape="ResourceNotFoundException")`), HTTP 404,
//!   worded as the ASKING OPERATION words every pool lookup it cannot resolve — a
//!   not-found sentence belongs to the operation that answers it rather than to the
//!   resource kind. A READ addressed to a
//!   Region that does hold the pool is served there, secondary replica
//!   included.
//! * WHAT A SECONDARY REPLICA REGION DOES NOT SERVE. "The primary replica
//!   supports all end user and administrator operations", while "the secondary
//!   replica supports a limited set of end user and administrator operations.
//!   Generally, only administrator operations that set configurations specific
//!   to the replica, and only end-user operations that do not create or change
//!   attributes of a user are supported"
//!   (`smithy_query(query="doc",shape="UserPoolReplicaType",member="Role")`). A
//!   user's sessions and the users an import job places are the pool's own data
//!   rather than one replica's configuration, so such a Region serves neither,
//!   and refuses with `OperationNotEnabledException`, which "is thrown when an
//!   operation is not available in the current region ... when attempting to
//!   perform operations that are not supported in secondary replica regions"
//!   (`smithy_query(query="doc",shape="OperationNotEnabledException")`), HTTP
//!   400, carrying the fixed sentence of that class. The Region is decided
//!   AHEAD of the operation's own preconditions — what a Region does not serve
//!   it does not evaluate — so the refusal is the same whatever state the
//!   resource the call names is in, and the call changes nothing.
//!
//! WHICH Region a request reached is what the request NAMES: its SigV4
//! credential scope, or — for the operations the model marks `@optionalAuth`
//! with no auth scheme, which a client signs not at all — the endpoint host it
//! was addressed to. A request that names a Region nowhere is served, since
//! nothing about it says it reached a replica.
//!
//! The rows span what the rules generalise over: WHICH Region the request named
//! (the pool's own, one holding a secondary replica, one the pool was never
//! replicated to, and none at all), HOW the request names it (a credential
//! scope and an endpoint host), WHAT names the pool (an id and an access token)
//! and, for the second rule, WHICH status the replica is in (still `CREATING`,
//! and settled) and WHICH state the resource the call names is in. Every wait
//! looks again for the CONDITION a listing reports rather than for a duration.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::device_and_credential_write_scope::{
    call_unsigned, regional_host, HOST_NAMING_NO_REGION,
};
use super::saml_signing_certificate::{call, error_code, error_message, ok, router};

/// The Region every fixture creates its pool in, which holds its primary
/// replica.
const PRIMARY_REGION: &str = "us-east-1";

/// The Region a replica of the pool is added to.
const REPLICA_REGION: &str = "eu-west-1";

/// A Region the pool is never replicated to, which therefore holds no pool of
/// its id at all.
const AWAY_REGION: &str = "ap-south-1";

/// The user every fixture signs in.
const USERNAME: &str = "ada";

/// A password satisfying a default pool's password policy.
const PASSWORD: &str = "Passw0rd!2024";

/// The configuration a pool needs to be replicated at all: "a user pool with
/// multi-Region replication requires a customer-managed key", which this suite
/// names without creating one, exactly as the sibling replica suites do.
const MULTI_REGION_KEY_ARN: &str = "arn:aws:kms:us-east-1:123456789012:key/multi-region-example";

/// The logging role a user import job carries, in the form `ArnType`'s pattern
/// demands (`smithy_query(query="operation",operation="CreateUserImportJob")`).
const IMPORT_LOGS_ROLE: &str = "arn:aws:iam::123456789012:role/cognito-import";

/// The refusal a Region that does not serve an operation answers: entirely
/// fixed text for this error class, naming neither the operation, the Region nor
/// the pool.
const NOT_ENABLED_IN_REGION: (u16, &str, &str) = (
    400,
    "OperationNotEnabledException",
    "This operation is not enabled in this region for this User Pool",
);

/// How long a leg of a replica's lifecycle may take before the suite calls it
/// stuck. Generous: the span the emulator owes the transition is far shorter,
/// and only the condition decides when a wait ends.
const BUDGET: Duration = Duration::from_secs(60);

/// How long a wait pauses before looking again.
const LOOK_AGAIN: Duration = Duration::from_millis(20);

/// The whole message a lookup of an absent pool carries, in the operations that word
/// it with the sentence most of this API answers: the pool the request asked for is the
/// one value in it.
fn absent_pool_message(user_pool_id: &str) -> String {
    format!("User pool {user_pool_id} does not exist.")
}

/// A created pool, one of its app clients, and a signed-in user of it.
struct Fixture {
    user_pool_id: String,
    client_id: String,
    access_token: String,
    refresh_token: String,
    device_key: String,
}

/// Create a replicable pool that remembers devices in [`PRIMARY_REGION`], an app
/// client of it, and a confirmed device of a signed-in user.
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
            "ClientName": "region-reachability",
            "ExplicitAuthFlows": [
                "ALLOW_ADMIN_USER_PASSWORD_AUTH",
                "ALLOW_REFRESH_TOKEN_AUTH",
            ],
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
        &json!({ "UserPoolId": user_pool_id, "Username": USERNAME }),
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

/// The status `ListUserPoolReplicas` reports for `region`, or `None` when it
/// lists no replica there.
async fn listed_status(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    region: &str,
) -> Option<String> {
    let listed = ok(
        router,
        PRIMARY_REGION,
        "ListUserPoolReplicas",
        &json!({ "UserPoolId": user_pool_id }),
    )
    .await;
    let found = listed["UserPoolReplicas"]
        .as_array()
        .unwrap_or_else(|| panic!("ListUserPoolReplicas answers a list, got {listed}"))
        .iter()
        .find(|entry| entry["RegionName"] == json!(region))?
        .clone();
    Some(
        found["Status"]
            .as_str()
            .unwrap_or_else(|| panic!("a listed replica carries a status, got {found}"))
            .to_string(),
    )
}

/// Look again until `ListUserPoolReplicas` reports a status for `region` other
/// than `CREATING`: the replica has settled. The wait ends on the CONDITION; the
/// budget is only there so a stuck lifecycle fails instead of hanging.
async fn wait_until_settled(router: &MultiServiceRouter, case: &str, user_pool_id: &str) -> String {
    let deadline = Instant::now() + BUDGET;
    loop {
        let status = listed_status(router, user_pool_id, REPLICA_REGION).await;
        match status.as_deref() {
            Some(settled) if settled != "CREATING" => return settled.to_string(),
            _ => assert!(
                Instant::now() < deadline,
                "case {case:?}: the replica in {REPLICA_REGION} never settled, last saw {status:?}"
            ),
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Assert that `operation`, called in `region` with `body`, is refused as the
/// absent pool that Region holds nothing of, in the words that operation answers
/// every pool lookup it cannot resolve with. The HTTP STATUS is not pinned here:
/// which status this service renders for a not-found refusal is one rule for every
/// operation of it, and the sibling suite `not_found_sentence_per_operation` holds
/// it.
async fn refused_as_absent_pool_in_region(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    operation: &str,
    body: &Value,
    absent: &str,
) {
    let (status, payload) = call(router, region, operation, body).await;
    assert_eq!(
        (
            (400..500).contains(&status),
            error_code(&payload),
            error_message(&payload)
        ),
        (true, "ResourceNotFoundException", absent),
        "case {case:?}: {operation} in {region} must be refused as the absent pool, \
         got {status} with {payload}"
    );
}

/// [`refused_as_absent_pool_in_region`] for a request that carries NO credential
/// scope and names its Region by the endpoint host it was addressed to.
async fn refused_as_absent_pool_at_host(
    router: &MultiServiceRouter,
    case: &str,
    host: &str,
    operation: &str,
    body: &Value,
    absent: &str,
) {
    let (status, payload) = call_unsigned(router, host, operation, body).await;
    assert_eq!(
        (
            (400..500).contains(&status),
            error_code(&payload),
            error_message(&payload)
        ),
        (true, "ResourceNotFoundException", absent),
        "case {case:?}: {operation} at {host} must be refused as the absent pool, \
         got {status} with {payload}"
    );
}

/// Assert that `operation`, called in `region` with `body`, is refused exactly
/// as `expected` says.
async fn refused_in_region(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    operation: &str,
    body: &Value,
    expected: (u16, &str, &str),
) {
    let (status, payload) = call(router, region, operation, body).await;
    assert_eq!(
        (status, error_code(&payload), error_message(&payload)),
        expected,
        "case {case:?}: {operation} in {region} must be refused {expected:?}, \
         got {status} with {payload}"
    );
}

/// Assert that `operation`, called with NO credential scope at `host` and
/// `body`, is refused exactly as `expected` says.
async fn refused_at_host(
    router: &MultiServiceRouter,
    case: &str,
    host: &str,
    operation: &str,
    body: &Value,
    expected: (u16, &str, &str),
) {
    let (status, payload) = call_unsigned(router, host, operation, body).await;
    assert_eq!(
        (status, error_code(&payload), error_message(&payload)),
        expected,
        "case {case:?}: {operation} at {host} must be refused {expected:?}, \
         got {status} with {payload}"
    );
}

/// RULE: a user pool is held by the Region it lives in and by the Regions it has
/// been replicated to, and by no other — so a request naming it through any
/// other Region's endpoint resolves no pool of that id and answers the absent
/// pool, while a read addressed to a Region that does hold the pool is served
/// there.
#[tokio::test]
async fn a_pool_answers_only_where_it_is_held() {
    let router = router();
    let fixture = fixture(&router, "reachability-pool").await;
    let absent = absent_pool_message(&fixture.user_pool_id);
    let clients = json!({ "UserPoolId": fixture.user_pool_id });
    let devices = json!({ "AccessToken": fixture.access_token });

    // The pool's OWN Region answers for it, by either name.
    let listed = ok(&router, PRIMARY_REGION, "ListUserPoolClients", &clients).await;
    let client_ids: Vec<&str> = listed["UserPoolClients"]
        .as_array()
        .unwrap_or_else(|| panic!("ListUserPoolClients answers a list, got {listed}"))
        .iter()
        .filter_map(|entry| entry["ClientId"].as_str())
        .collect();
    assert_eq!(
        client_ids,
        vec![fixture.client_id.as_str()],
        "case \"the pool's own Region\": expected its one app client, got {listed}"
    );
    let (status, payload) =
        call_unsigned(&router, &regional_host(PRIMARY_REGION), "ListDevices", &devices).await;
    let device_keys: Vec<&str> = payload["Devices"]
        .as_array()
        .map(|devices| {
            devices
                .iter()
                .filter_map(|device| device["DeviceKey"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        (status, device_keys),
        (200, vec![fixture.device_key.as_str()]),
        "case \"the pool's own Region, by endpoint host\": expected the confirmed device, \
         got {status} with {payload}"
    );

    // A Region the pool was never replicated to holds no pool of that id, by
    // either name for the pool and either way of naming the Region.
    refused_as_absent_pool_in_region(
        &router,
        "a control-plane read through a Region holding no replica",
        AWAY_REGION,
        "ListUserPoolClients",
        &clients,
        &absent,
    )
    .await;
    refused_as_absent_pool_at_host(
        &router,
        "a token-authorized read through a Region holding no replica",
        &regional_host(AWAY_REGION),
        "ListDevices",
        &devices,
        &absent,
    )
    .await;
    // EVERY token-authenticated device call is the same lookup of the same pool, so
    // each one is refused there and none of them touches the device: the rows differ
    // along the operation and along whether it reads or writes.
    let one_device = json!({
        "AccessToken": fixture.access_token,
        "DeviceKey": fixture.device_key,
    });
    let remember = json!({
        "AccessToken": fixture.access_token,
        "DeviceKey": fixture.device_key,
        "DeviceRememberedStatus": "not_remembered",
    });
    for (operation, body) in [
        ("GetDevice", &one_device),
        ("UpdateDeviceStatus", &remember),
        ("ForgetDevice", &one_device),
    ] {
        refused_as_absent_pool_at_host(
            &router,
            "a token-authorized device call through a Region holding no replica",
            &regional_host(AWAY_REGION),
            operation,
            body,
            &absent,
        )
        .await;
    }
    // Nothing those refusals named was touched: the device is still the one the
    // pool's own Region reports, remembered as its confirmation left it.
    let (status, payload) =
        call_unsigned(&router, &regional_host(PRIMARY_REGION), "GetDevice", &one_device).await;
    assert_eq!(
        (status, payload["Device"]["DeviceKey"].as_str()),
        (200, Some(fixture.device_key.as_str())),
        "case \"the device after the foreign-Region calls\": the device must still be the \
         pool's own Region's, got {status} with {payload}"
    );

    // A request that names a Region NOWHERE — unsigned, addressed to an endpoint
    // whose host carries none — says nothing about which Region it reached, so
    // it is served rather than refused on a guess.
    for (case, operation, body) in [
        ("the app clients", "ListUserPoolClients", &clients),
        ("the user's devices", "ListDevices", &devices),
    ] {
        let (status, payload) =
            call_unsigned(&router, HOST_NAMING_NO_REGION, operation, body).await;
        assert_eq!(
            status, 200,
            "case \"{case} through an endpoint naming no Region\": a request naming no Region \
             is served, got {status} with {payload}"
        );
    }

    // Replicated, the Region that now holds a secondary replica serves the same
    // control-plane READS: the pool's own configuration is readable there from the
    // moment the replica exists.
    ok(
        &router,
        PRIMARY_REGION,
        "CreateUserPoolReplica",
        &json!({ "UserPoolId": fixture.user_pool_id, "RegionName": REPLICA_REGION }),
    )
    .await;
    let served = ok(&router, REPLICA_REGION, "ListUserPoolClients", &clients).await;
    assert_eq!(
        served["UserPoolClients"]
            .as_array()
            .map(|entries| entries.len())
            .unwrap_or_default(),
        1,
        "case \"a control-plane read in the replica Region\": the replica Region holds the pool, \
         got {served}"
    );
    // A call about one of the pool's USERS waits for that replica to be ACTIVATED:
    // "the replica has been created, but is not accepting requests for end-users"
    // (`smithy_query(query="doc",shape="UserPoolReplicaType",member="Status")`) until
    // `UpdateUserPoolReplica` sets `ACTIVE`, and from then on the read is served.
    let (status, payload) =
        call_unsigned(&router, &regional_host(REPLICA_REGION), "ListDevices", &devices).await;
    assert_eq!(
        (status, error_code(&payload)),
        (400, "OperationNotEnabledException"),
        "case \"a token-authorized read in a replica Region that is not accepting end-user \
         requests\": expected the call to be refused, got {status} with {payload}"
    );
    ok(
        &router,
        PRIMARY_REGION,
        "UpdateUserPoolReplica",
        &json!({
            "UserPoolId": fixture.user_pool_id,
            "RegionName": REPLICA_REGION,
            "Status": "ACTIVE",
        }),
    )
    .await;
    let (status, payload) =
        call_unsigned(&router, &regional_host(REPLICA_REGION), "ListDevices", &devices).await;
    assert_eq!(
        status, 200,
        "case \"a token-authorized read in an ACTIVE replica Region\": the replica Region serves \
         the read, got {status} with {payload}"
    );

    // And the Region the pool was never replicated to still holds nothing of it.
    refused_as_absent_pool_in_region(
        &router,
        "a control-plane read through a third Region, after the replica was added",
        AWAY_REGION,
        "ListUserPoolClients",
        &clients,
        &absent,
    )
    .await;
}

/// RULE: a pool the reached Region does not hold is refused in the SAME words that
/// operation answers for a pool it cannot resolve at all — a not-found sentence belongs
/// to the operation that answers it rather than to the resource kind (the rule
/// `per_operation_refusal_wording` and `not_found_sentence_per_operation` hold this API
/// to), and the Region deciding the lookup does not change whose sentence it is.
///
/// The rows span the three wordings this API answers a pool lookup with: the sentence
/// naming the id, the one naming it unspaced, and no sentence at all.
#[tokio::test]
async fn a_region_that_holds_no_pool_refuses_in_the_asking_operations_own_words() {
    let router = router();
    let fixture = fixture(&router, "wording-pool").await;
    // An id satisfying `UserPoolIdType`'s pattern that no create minted: the pool that
    // exists NOWHERE, whose refusal is the wording each row compares against.
    let absent = "us-east-1_absentpool";

    // (the operation, the members it carries beside the pool id)
    let rows: &[(&str, Value)] = &[
        // The sentence the rest of this API answers, `User pool <id> does not exist.`
        ("ListUserPoolClients", json!({})),
        ("DescribeUserPool", json!({})),
        ("ListGroups", json!({})),
        ("GetLogDeliveryConfiguration", json!({})),
        // `UserPool with ID: <id>does not exist.`
        (
            "CreateUserPoolDomain",
            json!({ "Domain": "domain-of-an-unreached-pool" }),
        ),
        // The operations that report the unresolved pool by class alone.
        ("UpdateUserPool", json!({})),
        (
            "CreateUserPoolClient",
            json!({ "ClientName": "client-of-an-unreached-pool" }),
        ),
    ];

    for (operation, beside) in rows {
        let body = |user_pool_id: &str| {
            let mut body = serde_json::Map::new();
            body.insert("UserPoolId".to_string(), json!(user_pool_id));
            for (name, value) in beside.as_object().expect("the members are an object") {
                body.insert(name.clone(), value.clone());
            }
            Value::Object(body)
        };
        // The pool that exists NOWHERE, which is what each operation's own sentence is
        // read from, and the pool this Region does not hold.
        let nowhere = call(&router, PRIMARY_REGION, operation, &body(absent)).await;
        let away = call(
            &router,
            AWAY_REGION,
            operation,
            &body(&fixture.user_pool_id),
        )
        .await;
        // The pool id is the one value either sentence carries, so both are read with
        // it folded away: what the rows compare is the WORDING.
        let read = |(status, payload): &(u16, Value)| {
            (
                (400..500).contains(status),
                error_code(payload).to_string(),
                error_message(payload)
                    .replace(&fixture.user_pool_id, "<pool>")
                    .replace(absent, "<pool>"),
            )
        };
        assert_eq!(
            read(&away),
            read(&nowhere),
            "case {operation:?}: a pool the reached Region does not hold must be refused \
             in the same words as one that cannot be resolved at all, got {:?} against {:?}",
            away.1,
            nowhere.1
        );
        assert_eq!(
            (
                (400..500).contains(&away.0),
                error_code(&away.1)
            ),
            (true, "ResourceNotFoundException"),
            "case {operation:?}: the class is the absent resource's, got {} with {:?}",
            away.0,
            away.1
        );
    }

    // The app-client WRITES report an unresolved pool by the class alone, which is
    // what the corpus records for a rename addressed to a Region that does not hold
    // the pool: `CreateUserPoolClient` is above, and `UpdateUserPoolClient` is here
    // rather than in the rows because the sentence it answers for a pool that cannot
    // be resolved AT ALL is its own pair-addressed one, which
    // `absent_user_pool_before_the_app_client` pins and this change does not touch.
    let (status, payload) = call(
        &router,
        AWAY_REGION,
        "UpdateUserPoolClient",
        &json!({
            "UserPoolId": fixture.user_pool_id,
            "ClientId": fixture.client_id,
            "ClientName": "renamed-through-another-region",
        }),
    )
    .await;
    assert_eq!(
        (
            (400..500).contains(&status),
            error_code(&payload),
            error_message(&payload)
        ),
        (true, "ResourceNotFoundException", ""),
        "case \"UpdateUserPoolClient\": a rename through a Region that holds no pool of that \
         id is refused by the class alone, got {status} with {payload}"
    );
    // And it renamed nothing: the pool's own Region still reports the app client under
    // the name it was created with.
    let described = ok(
        &router,
        PRIMARY_REGION,
        "DescribeUserPoolClient",
        &json!({ "UserPoolId": fixture.user_pool_id, "ClientId": fixture.client_id }),
    )
    .await;
    assert_eq!(
        described["UserPoolClient"]["ClientName"].as_str(),
        Some("region-reachability"),
        "case \"UpdateUserPoolClient\": a refused rename changes nothing, got {described}"
    );
}

/// RULE: a Region holding only a secondary replica of a pool serves neither a
/// revocation of the pool's sessions nor a user import, and says so — with the
/// fixed `OperationNotEnabledException` sentence — AHEAD of the operation's own
/// preconditions, leaving the resource the call named exactly as it was.
#[tokio::test]
async fn a_secondary_replica_region_serves_no_revocation_or_user_import() {
    let router = router();
    let fixture = fixture(&router, "replica-scope-pool").await;
    let created = ok(
        &router,
        PRIMARY_REGION,
        "CreateUserImportJob",
        &json!({
            "UserPoolId": fixture.user_pool_id,
            "JobName": "replica-scope-job",
            "CloudWatchLogsRoleArn": IMPORT_LOGS_ROLE,
        }),
    )
    .await;
    let job_id = created["UserImportJob"]["JobId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserImportJob must mint a job id, got {created}"))
        .to_string();
    let stop = json!({ "UserPoolId": fixture.user_pool_id, "JobId": job_id });
    let revoke = json!({ "ClientId": fixture.client_id, "Token": fixture.refresh_token });

    // In the pool's own Region each operation answers its OWN verdict: the job
    // was never started, so stopping it is the precondition refusal that names
    // the status the job is in — which is what the Region gate below must be
    // asked ahead of.
    refused_in_region(
        &router,
        "the job's own precondition in the pool's Region",
        PRIMARY_REGION,
        "StopUserImportJob",
        &stop,
        (
            400,
            "PreconditionNotMetException",
            "Job is not running. The specified job has a status of Created",
        ),
    )
    .await;

    ok(
        &router,
        PRIMARY_REGION,
        "CreateUserPoolReplica",
        &json!({ "UserPoolId": fixture.user_pool_id, "RegionName": REPLICA_REGION }),
    )
    .await;

    // The gate does not wait for the replica to settle: a Region holding a
    // secondary replica serves none of these whatever status that replica
    // reports, so the rows are driven while it is still `CREATING` and again
    // once it has settled.
    for case in [
        "a replica still being created",
        "a replica that has settled",
    ] {
        if case == "a replica that has settled" {
            let settled = wait_until_settled(&router, case, &fixture.user_pool_id).await;
            assert_ne!(
                settled, "CREATING",
                "case {case:?}: the wait ends on a settled replica, got {settled}"
            );
        }
        // The sessions a user holds are the pool's own data: an unsigned
        // revocation presented to the replica Region's endpoint is refused.
        refused_at_host(
            &router,
            case,
            &regional_host(REPLICA_REGION),
            "RevokeToken",
            &revoke,
            NOT_ENABLED_IN_REGION,
        )
        .await;
        // The users an import job places are the pool's own data too, and the
        // Region is decided AHEAD of the job's own precondition: the same
        // refusal, not the `PreconditionNotMetException` the pool's own Region
        // answers for this very job.
        for (operation, body) in [
            ("StopUserImportJob", stop.clone()),
            (
                "StartUserImportJob",
                json!({ "UserPoolId": fixture.user_pool_id, "JobId": job_id }),
            ),
            (
                "CreateUserImportJob",
                json!({
                    "UserPoolId": fixture.user_pool_id,
                    "JobName": "replica-scope-second-job",
                    "CloudWatchLogsRoleArn": IMPORT_LOGS_ROLE,
                }),
            ),
        ] {
            refused_in_region(
                &router,
                case,
                REPLICA_REGION,
                operation,
                &body,
                NOT_ENABLED_IN_REGION,
            )
            .await;
        }
    }

    // Nothing the replica Region refused happened: the refresh token still
    // exchanges in the pool's own Region, and the pool still holds the one job
    // the create in its own Region stored.
    let refreshed = ok(
        &router,
        PRIMARY_REGION,
        "InitiateAuth",
        &json!({
            "ClientId": fixture.client_id,
            "AuthFlow": "REFRESH_TOKEN_AUTH",
            "AuthParameters": { "REFRESH_TOKEN": fixture.refresh_token },
        }),
    )
    .await;
    assert!(
        refreshed["AuthenticationResult"]["AccessToken"]
            .as_str()
            .is_some_and(|token| !token.is_empty()),
        "case \"after the refused revocations\": the refresh token must still exchange, \
         got {refreshed}"
    );
    let jobs = ok(
        &router,
        PRIMARY_REGION,
        "ListUserImportJobs",
        &json!({ "UserPoolId": fixture.user_pool_id, "MaxResults": 60 }),
    )
    .await;
    let job_ids: Vec<&str> = jobs["UserImportJobs"]
        .as_array()
        .unwrap_or_else(|| panic!("ListUserImportJobs answers a list, got {jobs}"))
        .iter()
        .filter_map(|job| job["JobId"].as_str())
        .collect();
    assert_eq!(
        job_ids,
        vec![job_id.as_str()],
        "case \"after the refused creates\": the pool holds the one job its own Region stored, \
         got {jobs}"
    );

    // And the pool's OWN Region still serves the revocation, which is what makes
    // the refusals above about the Region rather than about the request.
    ok(&router, PRIMARY_REGION, "RevokeToken", &revoke).await;
    let (status, payload) = call(
        &router,
        PRIMARY_REGION,
        "InitiateAuth",
        &json!({
            "ClientId": fixture.client_id,
            "AuthFlow": "REFRESH_TOKEN_AUTH",
            "AuthParameters": { "REFRESH_TOKEN": fixture.refresh_token },
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&payload)),
        (400, "NotAuthorizedException"),
        "case \"after the served revocation\": the revoked refresh token exchanges no longer, \
         got {status} with {payload}"
    );
}
