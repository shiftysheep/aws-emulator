// SPDX-License-Identifier: CC0-1.0

//! What the Data API tells a caller whose SECRET its owner would not hand over, driven
//! against the service that owns the secret: Secrets Manager refuses the retrieval as an
//! authorization failure, and the Data API reports it as one — never as a secret that is
//! not there.
//!
//! The owners of the cluster, the secret and the caller's identity are mounted beside the
//! Data API on one shared engine (the `call_preconditions` harness), so the refusal under
//! test is the real answer of the real owner rather than a fixture.

use serde_json::{json, Value};

use crate::call_preconditions::{Cloud, DATABASE};
use crate::sql_data_api::error_code;

/// The engine the cluster of these cases runs.
const POSTGRESQL: &str = "aurora-postgresql";

/// The action a Data API call needs on the secret it authenticates with, which is the one
/// the policy below denies.
const SECRET_READ: &str = "secretsmanager:GetSecretValue";

/// The table the cases write into, so what a refused call did NOT write is visible once
/// the denial is lifted.
const LEDGER: &str = "CREATE TABLE ledger (id INT PRIMARY KEY)";

/// RULE: the secret leg of the Data API's precondition chain reports the answer Secrets
/// Manager gave as the class that answer is — a retrieval its owner would not authorize is
/// HTTP 403 `AccessDeniedException` carrying "Failed to fetch secret <arn>: " and the
/// owner's own reason, not one of `SecretsErrorException`'s conditions — so a caller can
/// tell a denial it can lift from a secret that is gone. Nothing the refused calls asked
/// for is performed, and the identical calls are served once the deny statement is removed.
///
/// The rows differ along which operation of the chain made the call: the two that carry a
/// statement and the one that opens a transaction, each authenticating with the denied
/// secret.
#[tokio::test]
async fn a_secret_its_owner_denies_is_an_authorization_failure() {
    let cloud = Cloud::new();
    let (cluster, managed) = cloud
        .create_cluster_running("denied-secret-cluster", POSTGRESQL, true)
        .await;    // A secret of the caller's own holding the cluster's login — the master user with the
    // password the control plane holds for it — which is the secret the resource policy
    // below is put on.
    let secret = cloud
        .create_secret_for_the_login("denied-secret-login", &managed)
        .await;
    cloud
        .run(json!({
            "resourceArn": cluster,
            "secretArn": secret,
            "database": DATABASE,
            "sql": LEDGER,
        }))
        .await;

    deny_the_read_of(&cloud, &secret).await;

    // The reason comes from the service that OWNS the secret: its own refusal of the same
    // retrieval, which is what the Data API's message closes on.
    let reason = refused_retrieval(&cloud, &secret).await;
    assert!(
        reason.contains(&format!("is not authorized to perform: {SECRET_READ}")),
        "the owner's refusal must name the action it denied, got {reason:?}"
    );
    assert!(
        reason.ends_with("with an explicit deny in a resource-based policy"),
        "the owner's refusal must name the document that denied it, got {reason:?}"
    );
    let expected = format!("Failed to fetch secret {secret}: {reason}");

    // (case, the path, the members the call carries)
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "a statement through the denied secret",
            "/Execute",
            json!({"sql": "INSERT INTO ledger (id) VALUES (1)"}),
        ),
        (
            "a batch through the denied secret",
            "/BatchExecute",
            json!({
                "sql": "INSERT INTO ledger (id) VALUES (:id)",
                "parameterSets": [
                    [{"name": "id", "value": {"longValue": 2}}],
                    [{"name": "id", "value": {"longValue": 3}}],
                ],
            }),
        ),
        (
            "a transaction opened through the denied secret",
            "/BeginTransaction",
            json!({}),
        ),
    ];

    for (case, path, members) in rows {
        let mut body = members;
        body["resourceArn"] = json!(cluster);
        body["secretArn"] = json!(secret);
        body["database"] = json!(DATABASE);
        let (status, refused) = cloud.call(path, body).await;
        assert_eq!(
            (status, error_code(&refused), refused["message"].clone()),
            (403, "AccessDeniedException", json!(expected)),
            "case {case:?}: expected 403 AccessDeniedException and {expected:?}, got {status} \
             {refused}"
        );
    }

    // The denial is lifted by removing the statement that made it, and the identical calls
    // are served again — which is also what makes the rows readable: not one of the refused
    // calls wrote anything.
    allow_the_read_of(&cloud, &secret).await;
    let stored = stored_ids(&cloud, &cluster, &secret).await;
    assert!(
        stored.is_empty(),
        "case after the refused calls: no row may be written, got {stored:?}"
    );

    let (status, served) = cloud
        .batch(json!({
            "resourceArn": cluster,
            "secretArn": secret,
            "database": DATABASE,
            "sql": "INSERT INTO ledger (id) VALUES (:id)",
            "parameterSets": [
                [{"name": "id", "value": {"longValue": 2}}],
                [{"name": "id", "value": {"longValue": 3}}],
            ],
        }))
        .await;
    assert_eq!(
        status, 200,
        "case the identical batch once the deny is removed: got {status} {served}"
    );
    let stored = stored_ids(&cloud, &cluster, &secret).await;
    assert_eq!(
        stored,
        vec![2, 3],
        "case the identical batch once the deny is removed: expected its rows, got {stored:?}"
    );
}

/// Put a resource policy on `secret` denying the account's callers the read the Data API
/// makes, the way an operator locks one secret down.
async fn deny_the_read_of(cloud: &Cloud, secret: &str) {
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "DenyTheDataApi",
            "Effect": "Deny",
            "Principal": {
                "AWS": format!("arn:aws:iam::{}:root", engine::emulator_account_id()),
            },
            "Action": SECRET_READ,
            "Resource": "*",
        }],
    });
    cloud
        .secrets()
        .put_resource_policy()
        .secret_id(secret)
        .resource_policy(document.to_string())
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!(
                "PutResourcePolicy must be served: {}",
                aws_smithy_types::error::display::DisplayErrorContext(&error)
            )
        });
}

/// Take that policy off again.
async fn allow_the_read_of(cloud: &Cloud, secret: &str) {
    cloud
        .secrets()
        .delete_resource_policy()
        .secret_id(secret)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!(
                "DeleteResourcePolicy must be served: {}",
                aws_smithy_types::error::display::DisplayErrorContext(&error)
            )
        });
}

/// What the secret's OWN service answers the same retrieval with, as the sentence it words
/// the refusal in.
async fn refused_retrieval(cloud: &Cloud, secret: &str) -> String {
    use aws_sdk_secretsmanager::error::ProvideErrorMetadata;

    let error = cloud
        .secrets()
        .get_secret_value()
        .secret_id(secret)
        .send()
        .await
        .err()
        .unwrap_or_else(|| panic!("GetSecretValue on the denied secret must be refused"));
    assert_eq!(
        error.code(),
        Some("AccessDeniedException"),
        "the owner refuses a denied retrieval as an authorization failure, got {:?}",
        error.code()
    );
    error
        .message()
        .unwrap_or_else(|| panic!("the owner's refusal carries its reason"))
        .to_string()
}

/// The ids the cluster's table holds now, read through the Data API itself.
async fn stored_ids(cloud: &Cloud, cluster: &str, secret: &str) -> Vec<i64> {
    let read = cloud
        .run(json!({
            "resourceArn": cluster,
            "secretArn": secret,
            "database": DATABASE,
            "sql": "SELECT id FROM ledger ORDER BY id",
        }))
        .await;
    read["records"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|record| record[0]["longValue"].as_i64().unwrap_or(i64::MIN))
        .collect()
}
