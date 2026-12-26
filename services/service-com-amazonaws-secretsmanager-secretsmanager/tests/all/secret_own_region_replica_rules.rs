// SPDX-License-Identifier: CC0-1.0

//! Which Region a replica of a secret may live in, and when the Regions holding one
//! may be changed.
//!
//! Two rules, driven over the wire through the multi-service router:
//!
//! * a secret is no replica of ITSELF, so the Region the secret is homed in is not a
//!   replica Region: naming it wherever a caller names one — `AddReplicaRegions` in
//!   `ReplicateSecretToRegions` and in `CreateSecret`, `RemoveReplicaRegions` in
//!   `RemoveRegionsFromReplication` — is refused `InvalidParameterException` at HTTP
//!   400 with the service's one sentence for a Region code that cannot name a
//!   replica, the same sentence a code naming no AWS Region at all is refused with,
//!   and the request changes nothing;
//! * scheduling a secret's deletion does not take it out of replication management:
//!   "you can recover the secret" until its recovery window elapses, so while the
//!   secret is in that window the calls that say WHICH REGIONS hold a copy of it are
//!   served exactly as for any other secret — it is the calls that write the
//!   secret's content that its deletion state refuses.
//!
//! Each test is a TABLE over the class its rule generalises: the Region the secret
//! is homed in (published Regions of several partitions, including ones no recording
//! of this service cites), the operation and the member carrying the Region, where
//! in the list the Region sits, the length of the recovery window, and whether the
//! replica was added before or after the deletion was scheduled.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The one sentence this service refuses a Region code that cannot name a replica of
/// the secret with: asserted as a literal rather than read from the crate, so the
/// suite pins the text.
const INVALID_REPLICA_REGION: &str = "Invalid replica region.";

/// The modelled error class it is refused in.
const PARAMETER: &str = "InvalidParameterException";

/// The status a freshly requested replica carries
/// (`ReplicationStatusType$Status`), and the key a replica that named none is
/// encrypted under (`ReplicaRegionType$KmsKeyId`: "If you don't include this field,
/// Secrets Manager uses `aws/secretsmanager`").
const IN_PROGRESS: &str = "InProgress";
const MANAGED_KEY_ALIAS: &str = "alias/aws/secretsmanager";

/// A fresh emulator holding only this service, over its own engine.
fn emulator() -> MultiServiceRouter {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(EmulatedService::new(engine));
    router
}

/// Send one `awsJson1_1` request signed for `region` and return its status and body.
async fn call(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let staked = crate::secret_client_request_token::with_staked_version(operation, body);
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://secretsmanager.{region}.amazonaws.com/"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("secretsmanager.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential=AKIDEXAMPLE/20260101/{region}/secretsmanager/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=deadbeef"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&staked).expect("the request body is serializable"),
        ))
        .expect("a valid request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One request that must be served, answered with its body.
async fn ok(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: Value,
    case: &str,
) -> Value {
    let (status, parsed) = call(router, region, operation, &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from {operation} in {region}, got {status} with body {parsed}"
    );
    parsed
}

/// The status, the error class and the message one request is answered with.
async fn answer(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: Value,
) -> (u16, String, String) {
    let (status, parsed) = call(router, region, operation, &body).await;
    let raw = parsed
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    (
        status,
        raw.split('#').next_back().unwrap_or(raw).to_string(),
        parsed
            .get("Message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
    )
}

/// The Regions a `ReplicationStatus` reports, in the order it reports them.
fn replica_regions(parsed: &Value) -> Vec<String> {
    parsed
        .get("ReplicationStatus")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry.get("Region").and_then(Value::as_str))
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: the Region a secret is homed in is no replica Region of that secret, so
/// naming it wherever a replica Region is named is refused with the one sentence for
/// a Region code that cannot name a replica, and the request changes nothing.
///
/// The rows differ along the Region the secret is homed in — published Regions of
/// several partitions, including ones no recording cites — the operation and the
/// member carrying the Region, and where in the list that Region sits: alone, before
/// a Region that does take a replica, and after one.
#[tokio::test]
async fn a_secrets_own_region_is_refused_wherever_a_replica_region_is_named() {
    // Published Regions (`emulator_telemetry::policy::KNOWN_REGIONS`, "every AWS
    // region the wire may carry"), spanning the commercial, GovCloud and China
    // partitions, with the other Region each row replicates to. Each home Region is
    // one a request reaches without an opt-in — the Regions AWS turns on for every
    // account, and the Regions of the partitions that carry no opt status at all —
    // since the endpoint admission is a rule of its own.
    let homes: &[(&str, &str)] = &[
        ("us-west-2", "us-east-1"),
        ("eu-central-1", "eu-west-3"),
        ("ap-northeast-3", "ap-southeast-4"),
        ("us-gov-east-1", "us-gov-west-1"),
        ("cn-north-1", "cn-northwest-1"),
    ];

    for (home, other) in homes {
        assert!(
            ::emulator_telemetry::policy::KNOWN_REGIONS.contains(home)
                && ::emulator_telemetry::policy::KNOWN_REGIONS.contains(other),
            "case {home:?}: both rows have to be published Regions"
        );
        let router = emulator();
        let name = "homed";
        ok(
            &router,
            home,
            "CreateSecret",
            json!({"Name": name, "SecretString": "s3cret"}),
            home,
        )
        .await;
        // One replica in another Region, which every refusal below has to leave in
        // place.
        ok(
            &router,
            home,
            "ReplicateSecretToRegions",
            json!({"SecretId": name, "AddReplicaRegions": [{"Region": other}]}),
            home,
        )
        .await;

        // (case, the operation, the body naming the secret's own Region)
        let rows: Vec<(String, &str, Value)> = vec![
            (
                format!("{home}: its own Region alone in AddReplicaRegions"),
                "ReplicateSecretToRegions",
                json!({"SecretId": name, "AddReplicaRegions": [{"Region": home}]}),
            ),
            (
                format!("{home}: its own Region before a Region that takes a replica"),
                "ReplicateSecretToRegions",
                json!({
                    "SecretId": name,
                    "AddReplicaRegions": [{"Region": home}, {"Region": other}],
                }),
            ),
            (
                format!("{home}: its own Region after a Region that takes a replica"),
                "ReplicateSecretToRegions",
                json!({
                    "SecretId": name,
                    "AddReplicaRegions": [{"Region": other}, {"Region": home}],
                }),
            ),
            (
                format!("{home}: its own Region named with a KMS key"),
                "ReplicateSecretToRegions",
                json!({
                    "SecretId": name,
                    "AddReplicaRegions": [{"Region": home, "KmsKeyId": MANAGED_KEY_ALIAS}],
                }),
            ),
            (
                format!("{home}: its own Region alone in RemoveReplicaRegions"),
                "RemoveRegionsFromReplication",
                json!({"SecretId": name, "RemoveReplicaRegions": [home]}),
            ),
            (
                format!("{home}: its own Region before a Region holding a replica"),
                "RemoveRegionsFromReplication",
                json!({"SecretId": name, "RemoveReplicaRegions": [home, other]}),
            ),
            (
                format!("{home}: the creating Region in a create's AddReplicaRegions"),
                "CreateSecret",
                json!({
                    "Name": "created-in-its-own-region",
                    "SecretString": "s3cret",
                    "AddReplicaRegions": [{"Region": home}],
                }),
            ),
        ];

        for (case, operation, body) in rows {
            let (status, code, message) = answer(&router, home, operation, body).await;
            assert_eq!(
                (status, code.as_str(), message.as_str()),
                (400, PARAMETER, INVALID_REPLICA_REGION),
                "case {case:?}: expected 400 {PARAMETER} {INVALID_REPLICA_REGION:?} from \
                 {operation}, got {status} {code} {message:?}"
            );
        }

        // Nothing moved: the replica the setup created is still the only one, and
        // the secret the refused create named was never stored.
        let described = ok(
            &router,
            home,
            "DescribeSecret",
            json!({"SecretId": name}),
            home,
        )
        .await;
        assert_eq!(
            replica_regions(&described),
            vec![(*other).to_string()],
            "case {home:?}: expected the refusals to change no replica, got {described}"
        );
        let (status, code, _) = answer(
            &router,
            home,
            "DescribeSecret",
            json!({"SecretId": "created-in-its-own-region"}),
        )
        .await;
        assert_eq!(
            (status, code.as_str()),
            (400, "ResourceNotFoundException"),
            "case {home:?}: expected the refused create to have stored no secret, got {status} \
             {code}"
        );
    }
}

/// RULE: a secret in its recovery window still exists, so the calls that say which
/// Regions hold a copy of it are served there — a Region may be added and removed
/// again — while the calls that write the secret's content are refused.
///
/// The rows differ along the length of the recovery window the deletion named, the
/// Region the replica is placed in, and whether the replica was added before the
/// deletion was scheduled or after it.
#[tokio::test]
async fn replica_regions_are_managed_while_a_secret_is_in_its_recovery_window() {
    // (case, the recovery window the delete names, the replica Region, whether the
    // replica is added BEFORE the deletion is scheduled).
    //
    // The windows are the published bounds of
    // `DeleteSecretRequest$RecoveryWindowInDays` (7..30 days) and the default the
    // member documents when the request names none (30 days, named by `None`).
    let rows: &[(&str, Option<u64>, &str, bool)] = &[
        ("the shortest window, added after", Some(7), "us-east-1", false),
        ("the longest window, added after", Some(30), "eu-west-1", false),
        ("the default window, added after", None, "ap-south-1", false),
        ("the shortest window, added before", Some(7), "sa-east-1", true),
        ("the default window, added before", None, "ca-central-1", true),
    ];

    const HOME: &str = "us-west-2";

    for (case, window, replica_region, before) in rows {
        let router = emulator();
        let name = "pending";
        ok(
            &router,
            HOME,
            "CreateSecret",
            json!({"Name": name, "SecretString": "s3cret"}),
            case,
        )
        .await;
        if *before {
            ok(
                &router,
                HOME,
                "ReplicateSecretToRegions",
                json!({"SecretId": name, "AddReplicaRegions": [{"Region": replica_region}]}),
                case,
            )
            .await;
            // A primary with a live replica is not deleted while it holds one, so
            // the row that replicates first takes the Region away again before
            // scheduling the deletion and replicates to it once more below.
            ok(
                &router,
                HOME,
                "RemoveRegionsFromReplication",
                json!({"SecretId": name, "RemoveReplicaRegions": [replica_region]}),
                case,
            )
            .await;
        }

        let delete = match window {
            Some(days) => json!({"SecretId": name, "RecoveryWindowInDays": days}),
            None => json!({"SecretId": name}),
        };
        let deleted = ok(&router, HOME, "DeleteSecret", delete, case).await;
        assert!(
            deleted.get("DeletionDate").is_some(),
            "case {case:?}: expected the secret to be scheduled for deletion, got {deleted}"
        );

        // The content of a secret in the recovery window is not written.
        for (operation, body) in [
            (
                "PutSecretValue",
                json!({"SecretId": name, "SecretString": "written while pending"}),
            ),
            (
                "TagResource",
                json!({"SecretId": name, "Tags": [{"Key": "k", "Value": "v"}]}),
            ),
        ] {
            let (status, code, _) = answer(&router, HOME, operation, body).await;
            assert_eq!(
                (status, code.as_str()),
                (400, "InvalidRequestException"),
                "case {case:?}: expected {operation} on a secret in its recovery window to be \
                 refused, got {status} {code}"
            );
        }

        // Which Regions hold a copy of it IS changed: the replica is requested and
        // reported as being created, under the managed key, with the primary's ARN.
        let replicated = ok(
            &router,
            HOME,
            "ReplicateSecretToRegions",
            json!({"SecretId": name, "AddReplicaRegions": [{"Region": replica_region}]}),
            case,
        )
        .await;
        let entries = replicated
            .get("ReplicationStatus")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            entries.len(),
            1,
            "case {case:?}: expected one replication entry, got {replicated}"
        );
        assert_eq!(
            (
                entries[0].get("Region").and_then(Value::as_str),
                entries[0].get("Status").and_then(Value::as_str),
                entries[0].get("KmsKeyId").and_then(Value::as_str),
            ),
            (
                Some(*replica_region),
                Some(IN_PROGRESS),
                Some(MANAGED_KEY_ALIAS)
            ),
            "case {case:?}: expected the requested Region reported as being created under the \
             managed key, got {replicated}"
        );
        assert!(
            replicated
                .get("ARN")
                .and_then(Value::as_str)
                .is_some_and(|arn| arn.contains(&format!(":{HOME}:"))),
            "case {case:?}: expected the primary secret's ARN back, got {replicated}"
        );

        // The replica is a secret of its own Region, and the primary reports it
        // while it is still in the recovery window.
        let described = ok(
            &router,
            HOME,
            "DescribeSecret",
            json!({"SecretId": name}),
            case,
        )
        .await;
        assert_eq!(
            replica_regions(&described),
            vec![(*replica_region).to_string()],
            "case {case:?}: expected the replica on the pending secret, got {described}"
        );
        assert!(
            described.get("DeletedDate").is_some(),
            "case {case:?}: expected the secret to still be in its recovery window, got \
             {described}"
        );
        let replica = ok(
            &router,
            replica_region,
            "DescribeSecret",
            json!({"SecretId": name}),
            case,
        )
        .await;
        assert_eq!(
            replica.get("PrimaryRegion").and_then(Value::as_str),
            Some(HOME),
            "case {case:?}: expected the replica to name the Region of its primary, got {replica}"
        );

        // And removed again, which leaves the replication view empty and the Region
        // holding no secret of this name.
        let removed = ok(
            &router,
            HOME,
            "RemoveRegionsFromReplication",
            json!({"SecretId": name, "RemoveReplicaRegions": [replica_region]}),
            case,
        )
        .await;
        assert!(
            replica_regions(&removed).is_empty(),
            "case {case:?}: expected an empty replication view once the replica is gone, got \
             {removed}"
        );
        let (status, code, _) = answer(
            &router,
            replica_region,
            "DescribeSecret",
            json!({"SecretId": name}),
        )
        .await;
        assert_eq!(
            (status, code.as_str()),
            (400, "ResourceNotFoundException"),
            "case {case:?}: expected the replica to be gone from {replica_region}, got {status} \
             {code}"
        );
    }
}
