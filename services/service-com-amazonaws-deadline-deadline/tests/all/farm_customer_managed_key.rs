// SPDX-License-Identifier: CC0-1.0

//! What `CreateFarm` does with the KMS key it is given, and what `DeleteFarm` gives back.
//!
//! Every case drives real `restJson1` requests at this service and real `awsJson1_1` requests
//! at the key service through one router over one shared engine
//! ([`Emulator::with_key_service`]), so the keys are created, moved between states and policed
//! through the service that OWNS them, and the grants asserted here are the ones
//! `kms:ListGrants` reports.
//!
//! THE RULE: a create naming `kmsKeyArn` — "the ARN of the KMS key to use on the farm" — is
//! served only on a key the service can actually be given a permission on, and that permission
//! is taken before any farm exists. So:
//!
//! 1. a key no farm can be created on — one this endpoint holds no key for, one whose key
//!    state admits no cryptographic use, one whose material cannot produce the data keys a
//!    farm's data is sealed under — is refused `ResourceNotFoundException` (404) naming the key
//!    the request sent;
//! 2. a key whose authorities withhold `kms:CreateGrant` from this service's path to it is
//!    refused `AccessDeniedException` (403) with this service's fixed sentence for it;
//! 3. a refused create leaves NO farm and NO grant, and the identical call succeeds once the
//!    key stops refusing it;
//! 4. a farm created on a key of the account's holds exactly ONE grant on that key — for this
//!    service's own service principal as grantee and retiring principal (only the
//!    `kms:ViaService` path the create's authorization is decided against carries a Region),
//!    permitting what the farm's data needs of the key, constrained by an encryption-context
//!    subset naming THAT farm and the account it belongs to — which `DeleteFarm` retires and
//!    which no other farm's delete touches.
//!
//! The rows differ along what the rule generalises over: the key STATE (`Disabled`,
//! `PendingDeletion`, and each restored again), the key KIND (HMAC, asymmetric
//! encrypt/decrypt, and the symmetric encryption key that is accepted), whether the endpoint
//! holds the key at all, WHICH key policy is in force (denying the grant through this service,
//! denying it through ANOTHER service, and the key's original policy), and how many farms share
//! one key.

use serde_json::{json, Value};

use crate::farm_queue_job::{error_code, id_of, string_at, Emulator, REGION};

/// What a farm's grant must permit, exactly (`state::farm_key_grant::GRANT_OPERATIONS`), in the
/// order the key service's model declares the `GrantOperation` enum's values, which is the order
/// a grant reader reports them in.
const GRANT_OPERATIONS: [&str; 5] = [
    "Decrypt",
    "Encrypt",
    "GenerateDataKey",
    "CreateGrant",
    "DescribeKey",
];

/// A well-formed key id (8-4-4-4-12 hexadecimal, the form KMS issues) that this endpoint holds
/// no key under.
const ABSENT_KEY_ID: &str = "49237235-6efc-526d-81b0-747ef643b3e7";

/// The account this emulator presents, which owns every key and farm here.
fn account() -> &'static str {
    ::engine::emulator_account_id()
}

/// This service's own service principal, which is the identity a farm's grant is held by and
/// retired by.
fn service_principal() -> &'static str {
    "deadline.amazonaws.com"
}

/// This service's REGIONAL endpoint name, which is the path a call it makes on a caller's
/// behalf reaches the key by — the value of `kms:ViaService`.
fn via_service() -> String {
    format!("deadline.{REGION}.amazonaws.com")
}

/// A key ARN of this account and Region for the key id `key_id` — the form `kmsKeyArn`'s own
/// `@pattern` admits, which is how a caller names a key to this service.
fn key_arn_of(key_id: &str) -> String {
    format!("arn:aws:kms:{REGION}:{}:key/{key_id}", account())
}

/// Call one key-service operation that must succeed — the creates, state moves and policy
/// writes a case sets up with.
async fn kms_ok(emulator: &Emulator, operation: &str, body: Value, case: &str) -> Value {
    let (status, answer) = emulator.kms(operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must answer 200, got {answer}"
    );
    answer
}

/// The `KeyState` the key service reports for `key_arn`, read back so a case asserts against
/// the state KMS itself says the key is in rather than against the call that moved it.
async fn key_state(emulator: &Emulator, key_arn: &str, case: &str) -> String {
    let described = kms_ok(emulator, "DescribeKey", json!({ "KeyId": key_arn }), case).await;
    described["KeyMetadata"]["KeyState"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: DescribeKey reports no KeyState: {described}"))
        .to_string()
}

/// The grants the key service reports on `key_arn` whose grantee is THIS service — what a key
/// owner auditing the key reads, so every assertion below is about grants the service that owns
/// them reports.
async fn service_grants(emulator: &Emulator, key_arn: &str, case: &str) -> Vec<Value> {
    let listed = kms_ok(emulator, "ListGrants", json!({ "KeyId": key_arn }), case).await;
    listed["Grants"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: ListGrants reports no Grants: {listed}"))
        .iter()
        .filter(|grant| grant["GranteePrincipal"].as_str() == Some(service_principal()))
        .cloned()
        .collect()
}

/// The grant the key `key_arn` holds for the farm `farm_id`, or `None` when it holds none.
async fn farm_grant(
    emulator: &Emulator,
    key_arn: &str,
    farm_id: &str,
    case: &str,
) -> Option<Value> {
    service_grants(emulator, key_arn, case)
        .await
        .into_iter()
        .find(|grant| {
            grant["Constraints"]["EncryptionContextSubset"]["aws:deadline:farmId"].as_str()
                == Some(farm_id)
        })
}

/// `POST /2023-10-12/farms`, naming `kms_key_arn` when there is one.
async fn create_farm(emulator: &Emulator, display_name: &str, kms_key_arn: Option<&str>) -> (u16, Value) {
    let mut body = json!({ "displayName": display_name });
    if let Some(key) = kms_key_arn {
        body["kmsKeyArn"] = json!(key);
    }
    emulator.post("/2023-10-12/farms", body).await
}

/// The `displayName`s of every farm this service holds, as `ListFarms` reports them.
async fn listed_farms(emulator: &Emulator) -> Vec<String> {
    let (status, body) = emulator.get("/2023-10-12/farms").await;
    assert_eq!(status, 200, "ListFarms: expected 200, got {status} with {body}");
    body["farms"]
        .as_array()
        .unwrap_or_else(|| panic!("ListFarms reports no farms: {body}"))
        .iter()
        .map(|farm| string_at(farm, "displayName"))
        .collect()
}

/// The message a refused answer carries.
fn message(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string()
}

// ---------------------------------------------------------------------------
// RULES 1 and 3: a key no farm can be created on refuses the create, and leaves nothing
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_key_no_farm_can_be_created_on_refuses_the_create() {
    let emulator = Emulator::with_key_service();

    // A disabled key and a key awaiting deletion: two key states that admit no cryptographic
    // use, each moved there through the key service's own operations and read back from it
    // before the create is attempted.
    let disabled = emulator.created_key("a disabled key", json!({})).await;
    kms_ok(
        &emulator,
        "DisableKey",
        json!({ "KeyId": disabled }),
        "a disabled key",
    )
    .await;
    let pending_deletion = emulator
        .created_key("a key awaiting deletion", json!({}))
        .await;
    kms_ok(
        &emulator,
        "ScheduleKeyDeletion",
        json!({ "KeyId": pending_deletion, "PendingWindowInDays": 7 }),
        "a key awaiting deletion",
    )
    .await;
    for (case, key_arn, expected) in [
        ("a disabled key", &disabled, "Disabled"),
        ("a key awaiting deletion", &pending_deletion, "PendingDeletion"),
    ] {
        let state = key_state(&emulator, key_arn, case).await;
        assert_eq!(
            state, expected,
            "case {case:?}: the key service must report the key as {expected}, got {state:?}"
        );
    }

    // Two kinds of key whose material cannot produce the data keys a farm's data is sealed
    // under: a MAC key, and an asymmetric key pair.
    let hmac = emulator
        .created_key(
            "a MAC key",
            json!({ "KeySpec": "HMAC_256", "KeyUsage": "GENERATE_VERIFY_MAC" }),
        )
        .await;
    let asymmetric = emulator
        .created_key(
            "an asymmetric key pair",
            json!({ "KeySpec": "RSA_2048", "KeyUsage": "ENCRYPT_DECRYPT" }),
        )
        .await;

    // (case, the farm's display name, the key the request names, whether the key service holds
    // a key under it at all)
    let rows: Vec<(&str, &str, String, bool)> = vec![
        ("a disabled key", "farm-on-a-disabled-key", disabled.clone(), true),
        (
            "a key awaiting deletion",
            "farm-on-a-deleting-key",
            pending_deletion.clone(),
            true,
        ),
        ("a MAC key", "farm-on-a-mac-key", hmac.clone(), true),
        (
            "an asymmetric key pair",
            "farm-on-an-asymmetric-key",
            asymmetric.clone(),
            true,
        ),
        (
            "a key this endpoint holds none of",
            "farm-on-an-absent-key",
            key_arn_of(ABSENT_KEY_ID),
            false,
        ),
        (
            "a key of another account",
            "farm-on-another-accounts-key",
            format!("arn:aws:kms:{REGION}:111122223333:key/{ABSENT_KEY_ID}"),
            false,
        ),
    ];

    for (case, display_name, key_arn, held) in &rows {
        let (status, body) = create_farm(&emulator, display_name, Some(key_arn)).await;
        let expected = format!("The key {key_arn} could not be found.");
        assert_eq!(
            (status, error_code(&body), message(&body)),
            (404, "ResourceNotFoundException".to_string(), expected.clone()),
            "case {case:?}: expected 404 {expected:?}, got {status} with {body}"
        );
        if *held {
            let grants = service_grants(&emulator, key_arn, case).await;
            assert!(
                grants.is_empty(),
                "case {case:?}: a refused create must leave no grant, got {grants:?}"
            );
        }
    }

    // ...and none of those creates left a farm behind, while the identical call on a key the
    // service CAN be granted on is served.
    let farms = listed_farms(&emulator).await;
    assert!(
        farms.is_empty(),
        "case \"every refused create\": expected no farm, got {farms:?}"
    );
    let usable = emulator
        .created_key("a symmetric encryption key", json!({}))
        .await;
    let (status, body) = create_farm(&emulator, "farm-on-a-usable-key", Some(&usable)).await;
    assert_eq!(
        status, 200,
        "case \"a symmetric encryption key\": expected 200, got {status} with {body}"
    );
}

#[tokio::test]
async fn a_disabled_key_refuses_the_create_until_it_is_enabled_again() {
    let emulator = Emulator::with_key_service();
    let key_arn = emulator
        .created_key("the key that is turned off and on", json!({}))
        .await;

    // (case, the key-service call that moves the key, the status the create must answer)
    let rows: [(&str, Option<&str>, u16); 3] = [
        ("the key as created", None, 200),
        ("the key disabled", Some("DisableKey"), 404),
        ("the key enabled again", Some("EnableKey"), 200),
    ];
    let mut served = 0;
    for (index, (case, move_it, expected)) in rows.into_iter().enumerate() {
        if let Some(operation) = move_it {
            kms_ok(&emulator, operation, json!({ "KeyId": key_arn }), case).await;
        }
        let display_name = format!("farm-{index}");
        let (status, body) = create_farm(&emulator, &display_name, Some(&key_arn)).await;
        assert_eq!(
            status, expected,
            "case {case:?}: expected {expected}, got {status} with {body}"
        );
        if expected == 200 {
            served += 1;
        }
        // The key carries one grant per create it served and none for the one it refused.
        let grants = service_grants(&emulator, &key_arn, case).await;
        assert_eq!(
            grants.len(),
            served,
            "case {case:?}: expected {served} grant(s) on the key, got {grants:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// RULES 2 and 3: the key policy is what decides whether this service may be granted the key
// ---------------------------------------------------------------------------

/// A key policy that keeps the account's own permissions and DENIES `action` for requests that
/// reach the key through `via_service` — the statement a client fences a service out of its key
/// with.
fn fencing_policy(sid: &str, action: &str, via_service: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Id": "key-default-1",
        "Statement": [
            {
                "Sid": "Enable IAM User Permissions",
                "Effect": "Allow",
                "Principal": { "AWS": format!("arn:aws:iam::{}:root", account()) },
                "Action": "kms:*",
                "Resource": "*"
            },
            {
                "Sid": sid,
                "Effect": "Deny",
                "Principal": { "AWS": "*" },
                "Action": action,
                "Resource": "*",
                "Condition": { "StringEquals": { "kms:ViaService": via_service } }
            }
        ]
    })
    .to_string()
}

#[tokio::test]
async fn a_key_policy_fencing_this_service_out_refuses_the_create() {
    let emulator = Emulator::with_key_service();
    let key_arn = emulator.created_key("the fenced key", json!({})).await;

    // The key's own policy, read through the key service, so each row can put it back and the
    // next row starts from the policy the key was created with.
    let original = string_at(
        &kms_ok(
            &emulator,
            "GetKeyPolicy",
            json!({ "KeyId": key_arn }),
            "the fenced key",
        )
        .await,
        "Policy",
    );

    // (case, the farm's display name, the policy in force, the status the create must answer)
    let rows: Vec<(&str, &str, String, u16)> = vec![
        (
            "the policy the key was created with",
            "fenced-allowed",
            original.clone(),
            200,
        ),
        (
            "kms:CreateGrant denied through this service",
            "fenced-grant",
            fencing_policy(
                "RefuseGrantsToDeadline",
                "kms:CreateGrant",
                &via_service(),
            ),
            403,
        ),
        (
            "kms:CreateGrant denied through ANOTHER service",
            "fenced-other",
            fencing_policy(
                "RefuseGrantsToDynamoDb",
                "kms:CreateGrant",
                &format!("dynamodb.{REGION}.amazonaws.com"),
            ),
            200,
        ),
        (
            "the original policy restored",
            "fenced-restored",
            original.clone(),
            200,
        ),
    ];

    let mut served = 0;
    for (case, display_name, policy, expected) in &rows {
        kms_ok(
            &emulator,
            "PutKeyPolicy",
            json!({ "KeyId": key_arn, "Policy": policy }),
            case,
        )
        .await;

        let (status, body) = create_farm(&emulator, display_name, Some(&key_arn)).await;
        assert_eq!(
            status, *expected,
            "case {case:?}: expected {expected}, got {status} with {body}"
        );
        if *expected == 403 {
            assert_eq!(
                (error_code(&body), message(&body)),
                (
                    "AccessDeniedException".to_string(),
                    "Request could not be completed: User does not have sufficient access to \
                     perform CreateGrant"
                        .to_string()
                ),
                "case {case:?}: expected this service's sentence for a withheld grant, got {body}"
            );
        } else {
            served += 1;
        }
        // A refused create takes no grant, and a served one takes exactly one: the key's grant
        // count is the number of farms it carries.
        let grants = service_grants(&emulator, &key_arn, case).await;
        assert_eq!(
            grants.len(),
            served,
            "case {case:?}: expected {served} grant(s) on the key, got {grants:?}"
        );
    }

    // ...and the farm the refused create would have made is not there.
    let farms = listed_farms(&emulator).await;
    assert!(
        !farms.iter().any(|name| name == "fenced-grant"),
        "case \"a refused create\": expected no farm for it, got {farms:?}"
    );
}

// ---------------------------------------------------------------------------
// RULE 4: the grant a farm holds, and the delete that retires it
// ---------------------------------------------------------------------------

/// Assert that `grant` is the grant the farm `farm_id` holds on the key `key_arn`: this
/// service's own service principal as grantee and retiring principal, the account that owns the
/// key as the issuing account, exactly [`GRANT_OPERATIONS`], and an encryption-context subset
/// naming that farm and the account it belongs to, and nothing else.
fn assert_farm_grant(grant: &Value, key_arn: &str, farm_id: &str, case: &str) {
    let principal = service_principal();
    assert_eq!(
        (
            grant["GranteePrincipal"].as_str(),
            grant["RetiringPrincipal"].as_str()
        ),
        (Some(principal), Some(principal)),
        "case {case:?}: the grant must be held and retired by this service's own principal, got \
         {grant}"
    );
    assert_eq!(
        grant["KeyId"].as_str(),
        Some(key_arn),
        "case {case:?}: the grant must be on the farm's key, got {grant}"
    );
    assert_eq!(
        grant["IssuingAccount"].as_str(),
        Some(format!("arn:aws:iam::{}:root", account()).as_str()),
        "case {case:?}: the grant must be issued by the account that owns the key, got {grant}"
    );
    assert_eq!(
        grant["Operations"],
        json!(GRANT_OPERATIONS),
        "case {case:?}: the grant must permit exactly what the farm needs, got {grant}"
    );
    assert_eq!(
        grant["Constraints"],
        json!({
            "EncryptionContextSubset": {
                "aws:deadline:farmId": farm_id,
                "aws:deadline:accountId": account(),
            }
        }),
        "case {case:?}: the grant must be scoped to this farm of this account, got {grant}"
    );
}

#[tokio::test]
async fn a_farm_on_a_customer_key_holds_a_farm_scoped_grant_retired_on_delete() {
    let emulator = Emulator::with_key_service();
    let key_arn = emulator.created_key("the farm key", json!({})).await;
    let baseline = service_grants(&emulator, &key_arn, "the farm key").await;
    assert!(
        baseline.is_empty(),
        "case \"a key nothing uses yet\": expected no grant, got {baseline:?}"
    );

    // Two farms on ONE key, so each grant has to be told from the other by the farm it names,
    // and one farm on no key at all, which takes none.
    let mut farms: Vec<(&str, String)> = Vec::new();
    for case in ["the first farm", "the second farm"] {
        let (status, body) = create_farm(&emulator, case, Some(&key_arn)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} with {body}"
        );
        farms.push((case, id_of(&body, "farmId")));
    }
    let keyless = emulator.farm("a farm on no key of the account's").await;

    for (case, farm_id) in &farms {
        let grant = farm_grant(&emulator, &key_arn, farm_id, case)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: the key holds no grant for {farm_id}"));
        assert_farm_grant(&grant, &key_arn, farm_id, case);

        // ...and the key the farm was created on is what every later read of it reports.
        let (status, body) = emulator.get(&format!("/2023-10-12/farms/{farm_id}")).await;
        assert_eq!(
            (status, string_at(&body, "kmsKeyArn")),
            (200, key_arn.clone()),
            "case {case:?}: GetFarm must report the farm's key, got {status} with {body}"
        );
    }
    assert!(
        farm_grant(&emulator, &key_arn, &keyless, "a farm on no key")
            .await
            .is_none(),
        "case \"a farm on no key\": expected no grant naming it"
    );
    let all = service_grants(&emulator, &key_arn, "both farms").await;
    assert_eq!(
        all.len(),
        farms.len(),
        "case \"two farms on one key\": expected one grant per farm, got {all:?}"
    );

    // Deleting ONE farm retires ITS grant and leaves the other farm's where it is.
    let (first, second) = (&farms[0].1, &farms[1].1);
    let (status, body) = emulator
        .call("DELETE", &format!("/2023-10-12/farms/{first}"), None, None)
        .await;
    assert_eq!(
        status, 200,
        "case \"deleting the first farm\": expected 200, got {status} with {body}"
    );
    assert!(
        farm_grant(&emulator, &key_arn, first, "the deleted farm")
            .await
            .is_none(),
        "case \"the deleted farm\": expected its grant to be retired, got {:?}",
        service_grants(&emulator, &key_arn, "the deleted farm").await
    );
    assert!(
        farm_grant(&emulator, &key_arn, second, "the surviving farm")
            .await
            .is_some(),
        "case \"the surviving farm\": expected its grant to be untouched"
    );

    // ...and deleting the last farm leaves the key carrying nothing of this service's.
    let (status, body) = emulator
        .call("DELETE", &format!("/2023-10-12/farms/{second}"), None, None)
        .await;
    assert_eq!(
        status, 200,
        "case \"deleting the second farm\": expected 200, got {status} with {body}"
    );
    let left = service_grants(&emulator, &key_arn, "every farm deleted").await;
    assert!(
        left.is_empty(),
        "case \"every farm deleted\": expected no grant left on the key, got {left:?}"
    );

    // A farm created again on the same key takes a FRESH grant, so the key records the farm
    // that exists now rather than one that is gone.
    let (status, body) = create_farm(&emulator, "the farm created again", Some(&key_arn)).await;
    assert_eq!(
        status, 200,
        "case \"the farm created again\": expected 200, got {status} with {body}"
    );
    let again = id_of(&body, "farmId");
    let grant = farm_grant(&emulator, &key_arn, &again, "the farm created again")
        .await
        .unwrap_or_else(|| panic!("case \"the farm created again\": the key holds no grant"));
    assert_farm_grant(&grant, &key_arn, &again, "the farm created again");
}
