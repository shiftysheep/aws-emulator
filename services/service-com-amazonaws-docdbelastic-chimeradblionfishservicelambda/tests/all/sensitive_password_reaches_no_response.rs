// SPDX-License-Identifier: CC0-1.0

//! The administrator password a cluster is created or updated with reaches NO answer this
//! service sends.
//!
//! RULE: a value the model marks `@sensitive` is held by the service and disclosed by
//! none of its answers, so whichever operation is called, whichever resource it is called
//! on and whether it succeeds or is refused, the password is absent from the status, the
//! headers and the body the caller gets back — no modelled output shape has a member for
//! it, and a refusal states its rule rather than the value that broke it.
//!
//! The crate asserts that invariant per record in `state.rs` (every projection of a
//! record is rendered there and none shows the secret); this suite asserts it where a
//! caller can see it, over EVERY operation the service binds. The rows span what the rule
//! generalises over: the authentication type the password belongs to, its length (the
//! shortest and the longest the service accepts) and the characters it is drawn from,
//! each cluster's password being its own value — and the lifecycle below carries each one
//! through a rotation, a snapshot, a copy of that snapshot, a restore from it, a stop, a
//! start and every read and refusal in between, so a secret copied onto a resource
//! minted from another resource is scanned for too.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

/// The region the suite signs with.
const REGION: &str = "us-west-2";

/// Every operation this service binds, which the lifecycle test below must have called:
/// the census the suite is only complete against.
///
/// Source: the service's bound operations (`smithy_query(query="list_operations")`, the
/// same list the crate's `OPERATIONS.md` renders).
const BOUND_OPERATIONS: &[&str] = &[
    "ApplyPendingMaintenanceAction",
    "CopyClusterSnapshot",
    "CreateCluster",
    "CreateClusterSnapshot",
    "DeleteCluster",
    "DeleteClusterSnapshot",
    "GetCluster",
    "GetClusterSnapshot",
    "GetPendingMaintenanceAction",
    "ListClusterSnapshots",
    "ListClusters",
    "ListPendingMaintenanceActions",
    "ListTagsForResource",
    "RestoreClusterFromSnapshot",
    "StartCluster",
    "StopCluster",
    "TagResource",
    "UntagResource",
    "UpdateCluster",
];

/// The longest `adminUserPassword` the service accepts.
///
/// Source: `CreateClusterInput$adminUserPassword` doc — "Must contain from 8 to 100
/// characters", the bound `state::PASSWORD_LEN` carries.
const PASSWORD_MAX_LEN: usize = 100;

/// The shortest one it accepts, the other end of the same sentence.
const PASSWORD_MIN_LEN: usize = 8;

/// Percent-encode one `@httpLabel` value, the way an AWS SDK does: a label is a single
/// path segment and an ARN carries both `:` and `/`, so neither may survive raw.
fn label(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            other => format!("%{other:02X}"),
        })
        .collect()
}

/// The emulator under test, plus what the suite has told it in confidence.
struct Probe {
    router: MultiServiceRouter,
    /// Every `@sensitive` value the suite has sent, each with the case that sent it. Once
    /// a value is in here EVERY later answer is scanned for it, so a secret surfacing on
    /// another resource, another operation or a later call is caught as well.
    secrets: Vec<(String, String)>,
    /// The operations whose answers have been scanned, for the census above.
    exercised: BTreeSet<&'static str>,
}

impl Probe {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The suite is about response bodies, not about SigV4 verification.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_docdbelastic_chimeradblionfishservicelambda::EmulatedService::new(
                engine,
            ),
        );
        Self {
            router,
            secrets: Vec::new(),
            exercised: BTreeSet::new(),
        }
    }

    /// Record one `@sensitive` value the suite is about to send, so every answer from now
    /// on is scanned for it.
    fn confide(&mut self, case: &str, secret: &str) {
        assert!(
            !secret.is_empty(),
            "case {case:?}: a password the suite sends must be a real value, got {secret:?}"
        );
        self.secrets.push((case.to_string(), secret.to_string()));
    }

    /// Send one request, scan everything it answers for every confided secret, and return
    /// its status and parsed body (`Value::Null` when the body is empty).
    async fn answer(
        &mut self,
        operation: &'static str,
        case: &str,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> (u16, Value) {
        assert!(
            BOUND_OPERATIONS.contains(&operation),
            "case {case:?}: {operation} is not an operation this service binds"
        );
        let payload = body.map(|body| body.to_string()).unwrap_or_default();
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://docdb-elastic.{REGION}.amazonaws.com{path}"))
            .header("host", format!("docdb-elastic.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20260101/{REGION}/docdb-elastic/\
                     aws4_request, SignedHeaders=host;x-amz-date, Signature=deadbeef"
                ),
            )
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let headers: String = response
            .headers()
            .iter()
            .map(|(name, value)| format!("{name}: {}\n", String::from_utf8_lossy(value.as_bytes())))
            .collect();
        let raw = String::from_utf8_lossy(&response.into_body()).to_string();
        let served = format!("{status}\n{headers}{raw}");

        for (confided_by, secret) in &self.secrets {
            // Both the value itself and the form JSON would carry it in, so a secret that
            // reached the body with a character escaped is caught too.
            let escaped = serde_json::to_string(secret).expect("a string serialises as JSON");
            let escaped = escaped.trim_matches('"');
            assert!(
                !escaped.is_empty(),
                "case {case:?}: the value being looked for must be a real one, got {secret:?}"
            );
            assert!(
                !served.contains(secret.as_str()) && !served.contains(escaped),
                "case {case:?}: {operation} must not disclose the @sensitive password \
                 confided by {confided_by:?}, got {served}"
            );
        }

        self.exercised.insert(operation);
        let parsed = match raw.is_empty() {
            true => Value::Null,
            false => serde_json::from_str(&raw).unwrap_or_else(|error| {
                panic!("case {case:?}: {operation} must answer JSON ({error}): {raw}")
            }),
        };
        (status, parsed)
    }

    /// Send one request that must be answered 200, and return its body.
    async fn served(
        &mut self,
        operation: &'static str,
        case: &str,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Value {
        let (status, answered) = self.answer(operation, case, method, path, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {operation} must answer 200, got {status} with {answered}"
        );
        answered
    }

    /// Poll `GetCluster` until the cluster reports `wanted` — the status the clock owes it
    /// after the lifecycle call just made — and answer the cluster.
    ///
    /// The deadline is deliberately generous (a minute of 50 ms looks): the wait is for
    /// the CONDITION, so a loaded host cannot exhaust it.
    async fn cluster_in(&mut self, case: &str, cluster_arn: &str, wanted: &str) -> Value {
        let path = format!("/cluster/{}", label(cluster_arn));
        for _ in 0..1200 {
            let answered = self.served("GetCluster", case, "GET", &path, None).await;
            if answered["cluster"]["status"].as_str() == Some(wanted) {
                return answered["cluster"].clone();
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("case {case:?}: the cluster never reached {wanted}");
    }
}

/// One row: a cluster whose administrator password is its own, and the password it is
/// later rotated to.
struct Row {
    case: &'static str,
    /// What this row's cluster, snapshot and restored cluster are named after.
    stem: &'static str,
    auth_type: &'static str,
    password: String,
    rotated: String,
}

/// The table: authentication type x password length x character domain.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a plain-text password of the shortest accepted length",
            stem: "secretalpha",
            auth_type: "PLAIN_TEXT",
            // Exactly the documented minimum length.
            password: format!("Aq7!{}", "y".repeat(PASSWORD_MIN_LEN - 4)),
            rotated: format!("Bq8!{}", "z".repeat(PASSWORD_MIN_LEN - 4)),
        },
        Row {
            case: "a plain-text password of the longest accepted length",
            stem: "secretbravo",
            auth_type: "PLAIN_TEXT",
            // Exactly the documented maximum length, so the longest value the service
            // holds is scanned for too.
            password: format!("Cq9-{}", "y".repeat(PASSWORD_MAX_LEN - 4)),
            rotated: format!("Dq0-{}", "z".repeat(PASSWORD_MAX_LEN - 4)),
        },
        Row {
            case: "a password drawn from the punctuation and space end of the domain",
            stem: "secretcharlie",
            auth_type: "PLAIN_TEXT",
            password: "Eq1 #$%^&*()_+[]{}|;:,.<>?`~ pass".to_string(),
            rotated: "Fq2 !'()-=\\^|;:,.<>?`~ word".to_string(),
        },
        Row {
            case: "a SECRET_ARN cluster, whose password member names a secret",
            stem: "secretdelta",
            auth_type: "SECRET_ARN",
            password: "arn:aws:secretsmanager:us-west-2:000000000000:secret:Gq3-cluster-admin"
                .to_string(),
            rotated: "arn:aws:secretsmanager:us-west-2:000000000000:secret:Hq4-cluster-admin"
                .to_string(),
        },
    ]
}

/// Carry one row's cluster through every operation the service binds, scanning each
/// answer for the row's secrets.
async fn exercise(probe: &mut Probe, row: &Row) {
    let case = row.case;
    probe.confide(case, &row.password);

    // The create, which is the one call that is GIVEN the password.
    let created = probe
        .served(
            "CreateCluster",
            case,
            "POST",
            "/cluster",
            Some(json!({
                "clusterName": row.stem,
                "authType": row.auth_type,
                "adminUserName": format!("{}admin", row.stem),
                "adminUserPassword": row.password,
                "shardCapacity": 2,
                "shardCount": 1,
                "tags": {"team": "db"},
            })),
        )
        .await;
    let cluster_arn = created["cluster"]["clusterArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the created cluster carries its ARN: {created}"))
        .to_string();
    let cluster_path = format!("/cluster/{}", label(&cluster_arn));
    let cluster_tags = format!("/tags/{}", label(&cluster_arn));

    // Every read of the cluster itself, and of the views it appears in.
    probe
        .served("GetCluster", case, "GET", &cluster_path, None)
        .await;
    probe.served("ListClusters", case, "GET", "/clusters", None).await;
    probe
        .served(
            "GetPendingMaintenanceAction",
            case,
            "GET",
            &format!("/pending-action/{}", label(&cluster_arn)),
            None,
        )
        .await;
    probe
        .served(
            "ListPendingMaintenanceActions",
            case,
            "GET",
            "/pending-actions",
            None,
        )
        .await;
    probe
        .served("ListTagsForResource", case, "GET", &cluster_tags, None)
        .await;

    // The tag writes, whose outputs have no members at all, and the read between them.
    probe
        .served(
            "TagResource",
            case,
            "POST",
            &cluster_tags,
            Some(json!({"tags": {"owner": "qa"}})),
        )
        .await;
    probe
        .served("ListTagsForResource", case, "GET", &cluster_tags, None)
        .await;
    probe
        .served(
            "UntagResource",
            case,
            "DELETE",
            &format!("{cluster_tags}?tagKeys=owner"),
            None,
        )
        .await;

    // The rotation: a second password the record now holds, and which the answer to the
    // very call that set it must not report back.
    probe.confide(case, &row.rotated);
    probe
        .served(
            "UpdateCluster",
            case,
            "PUT",
            &cluster_path,
            Some(json!({"adminUserPassword": row.rotated})),
        )
        .await;
    probe.cluster_in(case, &cluster_arn, "ACTIVE").await;

    // A snapshot of the cluster persists the source configuration — the administrator
    // password included, so a restore can rebuild the cluster — which is exactly the copy
    // of the secret no answer may carry.
    let snapshot = probe
        .served(
            "CreateClusterSnapshot",
            case,
            "POST",
            "/cluster-snapshot",
            Some(json!({"clusterArn": cluster_arn, "snapshotName": format!("{}snap", row.stem)})),
        )
        .await;
    let snapshot_arn = snapshot["snapshot"]["snapshotArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the snapshot carries its ARN: {snapshot}"))
        .to_string();
    probe
        .served(
            "GetClusterSnapshot",
            case,
            "GET",
            &format!("/cluster-snapshot/{}", label(&snapshot_arn)),
            None,
        )
        .await;
    probe
        .served("ListClusterSnapshots", case, "GET", "/cluster-snapshots", None)
        .await;
    probe
        .served(
            "ListTagsForResource",
            case,
            "GET",
            &format!("/tags/{}", label(&snapshot_arn)),
            None,
        )
        .await;
    let copy = probe
        .served(
            "CopyClusterSnapshot",
            case,
            "POST",
            &format!("/cluster-snapshot/{}/copy", label(&snapshot_arn)),
            Some(json!({"targetSnapshotName": format!("{}copy", row.stem)})),
        )
        .await;
    let copy_arn = copy["snapshot"]["snapshotArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the copied snapshot carries its ARN: {copy}"))
        .to_string();

    // A cluster restored from that snapshot keeps the source's administrator credentials,
    // so the restore's own answer and every read of the new cluster are scanned too.
    let restored = probe
        .served(
            "RestoreClusterFromSnapshot",
            case,
            "POST",
            &format!("/cluster-snapshot/{}/restore", label(&snapshot_arn)),
            Some(json!({"clusterName": format!("{}r", row.stem)})),
        )
        .await;
    let restored_arn = restored["cluster"]["clusterArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the restored cluster carries its ARN: {restored}"))
        .to_string();
    probe
        .served(
            "GetCluster",
            case,
            "GET",
            &format!("/cluster/{}", label(&restored_arn)),
            None,
        )
        .await;
    probe.served("ListClusters", case, "GET", "/clusters", None).await;

    // An opt-in, which a cluster with nothing scheduled refuses: a refusal is an answer
    // too.
    probe
        .answer(
            "ApplyPendingMaintenanceAction",
            case,
            "POST",
            "/pending-action",
            Some(json!({
                "resourceArn": cluster_arn,
                "applyAction": "OS_UPDATE",
                "optInType": "NEXT_MAINTENANCE",
            })),
        )
        .await;

    // The rest of the lifecycle: stopped, started and taken away again.
    probe
        .served(
            "StopCluster",
            case,
            "POST",
            &format!("{cluster_path}/stop"),
            None,
        )
        .await;
    probe.cluster_in(case, &cluster_arn, "STOPPED").await;
    probe
        .served(
            "StartCluster",
            case,
            "POST",
            &format!("{cluster_path}/start"),
            None,
        )
        .await;
    probe.cluster_in(case, &cluster_arn, "ACTIVE").await;

    probe
        .served(
            "DeleteClusterSnapshot",
            case,
            "DELETE",
            &format!("/cluster-snapshot/{}", label(&copy_arn)),
            None,
        )
        .await;
    probe
        .served(
            "DeleteClusterSnapshot",
            case,
            "DELETE",
            &format!("/cluster-snapshot/{}", label(&snapshot_arn)),
            None,
        )
        .await;
    probe
        .served(
            "DeleteCluster",
            case,
            "DELETE",
            &format!("/cluster/{}", label(&restored_arn)),
            None,
        )
        .await;
    probe
        .served("DeleteCluster", case, "DELETE", &cluster_path, None)
        .await;
}

#[tokio::test]
async fn no_answer_of_any_operation_discloses_the_administrator_password() {
    let mut probe = Probe::new();

    for row in rows() {
        exercise(&mut probe, &row).await;
    }

    // Every secret of every row is still being scanned for at the end, so the pass above
    // is a pass over the whole table and not over one row at a time.
    assert_eq!(
        probe.secrets.len(),
        rows().len() * 2,
        "every row confides the password it created with and the one it rotated to, got {}",
        probe.secrets.len()
    );

    // The suite is only a census of this service once every operation it binds has
    // answered at least once.
    let exercised: Vec<&str> = probe.exercised.iter().copied().collect();
    let bound: Vec<&str> = BOUND_OPERATIONS.to_vec();
    assert_eq!(
        exercised, bound,
        "every bound operation must have answered at least once, got {exercised:?}"
    );
}

#[tokio::test]
async fn a_refused_password_is_not_stated_back_in_the_refusal() {
    let mut probe = Probe::new();

    // A cluster to aim the refused updates at. Its own password is confided as well, so
    // the refusals below cannot disclose the stored one either.
    let holder = "Iq5-held-secret".to_string();
    probe.confide("the cluster under test", &holder);
    let created = probe
        .served(
            "CreateCluster",
            "the cluster under test",
            "POST",
            "/cluster",
            Some(json!({
                "clusterName": "refusalholder",
                "authType": "PLAIN_TEXT",
                "adminUserName": "refusaladmin",
                "adminUserPassword": holder,
                "shardCapacity": 2,
                "shardCount": 1,
            })),
        )
        .await;
    let cluster_arn = created["cluster"]["clusterArn"]
        .as_str()
        .expect("the created cluster carries its ARN")
        .to_string();

    // The rows span WHY the value is outside the documented domain: too short, too long,
    // each of the three excepted characters, and a character that is not printable ASCII
    // at all (source: `CreateClusterInput$adminUserPassword` / the same sentence on
    // `UpdateClusterInput$adminUserPassword`).
    let refused: Vec<(&str, String)> = vec![
        (
            "one character short of the minimum",
            format!("Jq6{}", "v".repeat(PASSWORD_MIN_LEN - 4)),
        ),
        (
            "one character past the maximum",
            format!("Kq7-{}", "w".repeat(PASSWORD_MAX_LEN - 3)),
        ),
        (
            "a forward slash",
            "Lq8-with/a-slash".to_string(),
        ),
        (
            "a double quote",
            "Mq9-with\"a-quote".to_string(),
        ),
        ("an at symbol", "Nq0-with@a-symbol".to_string()),
        (
            "a character outside printable ASCII",
            "Oq1-with\u{7}a-bell".to_string(),
        ),
    ];

    for (case, password) in &refused {
        probe.confide(case, password);

        let (status, answered) = probe
            .answer(
                "CreateCluster",
                case,
                "POST",
                "/cluster",
                Some(json!({
                    "clusterName": "refusedcluster",
                    "authType": "PLAIN_TEXT",
                    "adminUserName": "refusedadmin",
                    "adminUserPassword": password,
                    "shardCapacity": 2,
                    "shardCount": 1,
                })),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a password outside the documented domain is refused 400, got \
             {status} with {answered}"
        );

        let (status, answered) = probe
            .answer(
                "UpdateCluster",
                case,
                "PUT",
                &format!("/cluster/{}", label(&cluster_arn)),
                Some(json!({"adminUserPassword": password})),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: the same password is refused 400 on an update, got {status} with \
             {answered}"
        );
    }

    // The cluster is still the one it was created as: a refused update changed nothing,
    // and reading it back discloses nothing either.
    probe
        .served(
            "GetCluster",
            "the cluster under test",
            "GET",
            &format!("/cluster/{}", label(&cluster_arn)),
            None,
        )
        .await;
}
