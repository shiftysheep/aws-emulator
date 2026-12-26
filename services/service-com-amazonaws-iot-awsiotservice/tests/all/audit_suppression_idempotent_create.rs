// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of two properties of a DEVICE DEFENDER AUDIT SUPPRESSION that
//! hold however it was written: a create is IDEMPOTENT on its `clientRequestToken`, and
//! "whether a suppression should exist indefinitely or not" is ANSWERED by every reader.
//!
//! The rules under test:
//!
//! * `CreateAuditSuppression$clientRequestToken` is `@idempotencyToken`, which is what a
//!   client retrying a create it never saw the answer to sends again: replaying a create
//!   under the token the pair's own suppression was created with, with the same members,
//!   answers the same 200 and
//!   leaves exactly one suppression for that pair, carrying what the request stated. The
//!   token collides only across DIFFERENT pairs, and a second create of one pair under
//!   another token — or under its own token with members that would CHANGE it — is still the
//!   modelled 409;
//! * `suppressIndefinitely` is a boolean the model declares on the suppression, and a
//!   suppression either expires at an instant or exists indefinitely — so a timed one reads
//!   back `false` and an indefinite one `true`, from `DescribeAuditSuppression` and
//!   `ListAuditSuppressions` alike, after every write that defined its expiration and not
//!   only after the create.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! request signed for the `iot` signing name — so what is asserted is what an AWS SDK client
//! would see.
//!
//! The rows span what the rules generalise over rather than one recorded request: which
//! alternative the create states, which `resourceIdentifier` member names the resource, how
//! many times the create is replayed, which audit check the suppression is about, and
//! whether the expiration was last defined by the create or by an update.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Map, Value};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region this suite signs for. None of this behaviour is regional.
const REGION: &str = "us-west-2";

/// A certificate id of the modelled form: `CertificateId` is `length 64..64`,
/// `pattern ^(0x)?[a-fA-F0-9]+$`.
const DEVICE_CERTIFICATE_ID: &str =
    "0f1e2d3c4b5a69780f1e2d3c4b5a69780f1e2d3c4b5a69780f1e2d3c4b5a6978";

/// One emulator: the shared engine plus a router with this service mounted.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    async fn dispatch(&self, method: &str, path: &str, body: &Value) -> Reply {
        let host = format!("iot.{REGION}.amazonaws.com");
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{path}"))
            .header("host", host)
            .header("content-type", "application/json")
            // The credential scope names the `iot` signing name the model's
            // `aws.auth#sigv4` trait declares, which is what routes the request.
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/iot/aws4_request, \
                     SignedHeaders=host, Signature=0123456789abcdef"
                ),
            )
            .body(Bytes::from(body.to_string()))
            .expect("the audit-suppression request is well formed");
        Reply::of(self.router.dispatch(request).await)
    }

    async fn create(&self, body: &Value) -> Reply {
        self.dispatch("POST", "/audit/suppressions/create", body)
            .await
    }

    async fn update(&self, body: &Value) -> Reply {
        self.dispatch("PATCH", "/audit/suppressions/update", body)
            .await
    }

    async fn describe(&self, body: &Value) -> Reply {
        self.dispatch("POST", "/audit/suppressions/describe", body)
            .await
    }

    async fn list(&self, body: &Value) -> Reply {
        self.dispatch("POST", "/audit/suppressions/list", body).await
    }

    /// Every suppression the account holds for `check_name`, as the listing reports them.
    async fn listed(&self, case: &str, check_name: &str) -> Vec<Value> {
        let reply = self
            .list(&json!({ "checkName": check_name, "maxResults": 250 }))
            .await;
        assert_eq!(
            reply.status,
            200,
            "case {case}: expected ListAuditSuppressions to answer 200, got {} body {}",
            reply.status,
            reply.text()
        );
        reply.json()["suppressions"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| panic!("case {case}: expected a suppressions array, got {}", reply.text()))
    }
}

/// A dispatched response, reduced to what the assertions read.
struct Reply {
    status: u16,
    body: Bytes,
}

impl Reply {
    fn of(response: http::Response<Bytes>) -> Self {
        Self {
            status: response.status().as_u16(),
            body: response.into_body(),
        }
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|error| panic!("response body is not JSON ({error}): {}", self.text()))
    }
}

/// The pair a suppression is addressed by.
fn pair(check_name: &str, identifier: &Value) -> Map<String, Value> {
    let mut members = Map::new();
    members.insert("checkName".to_string(), json!(check_name));
    members.insert("resourceIdentifier".to_string(), identifier.clone());
    members
}

/// One row of the idempotency table: a create, and how many times it is replayed verbatim.
struct Replay {
    case: &'static str,
    check_name: &'static str,
    identifier: Value,
    /// The create's members beyond the pair and the token: exactly one expiration
    /// alternative, and a description where the row carries one.
    stated: Value,
    token: &'static str,
    /// How many times the identical request is sent after the first.
    replays: usize,
}

/// The rows: both expiration alternatives, identifier members of three kinds, a description
/// and none, and one replay against several.
fn replays() -> Vec<Replay> {
    vec![
        Replay {
            case: "an indefinite suppression replayed once",
            check_name: "CONFLICTING_CLIENT_IDS_CHECK",
            identifier: json!({ "clientId": "retried-device" }),
            stated: json!({ "suppressIndefinitely": true, "description": "retried create" }),
            token: "retry-token-1",
            replays: 1,
        },
        Replay {
            case: "a timed suppression replayed three times",
            check_name: "DEVICE_CERTIFICATE_EXPIRING_CHECK",
            identifier: json!({ "deviceCertificateId": DEVICE_CERTIFICATE_ID }),
            stated: json!({ "expirationDate": 2_000_000_000_i64 }),
            token: "retry_token_2",
            replays: 3,
        },
        Replay {
            case: "a nested identifier, replayed once",
            check_name: "IOT_POLICY_OVERLY_PERMISSIVE_CHECK",
            identifier: json!({
                "policyVersionIdentifier": {
                    "policyName": "fleet-wide-publish",
                    "policyVersionId": "2",
                },
            }),
            stated: json!({ "suppressIndefinitely": true }),
            token: "RETRY-TOKEN-3",
            replays: 1,
        },
    ]
}

/// RULE: a replayed create under the pair's own `clientRequestToken` answers the same 200 and
/// leaves exactly one suppression, carrying what the request stated.
#[tokio::test]
async fn a_replayed_client_request_token_answers_the_create_again() {
    let emulator = Emulator::new();

    for row in replays() {
        let mut body = pair(row.check_name, &row.identifier);
        for (name, value) in row
            .stated
            .as_object()
            .unwrap_or_else(|| panic!("case {}: expected an object of members", row.case))
        {
            body.insert(name.clone(), value.clone());
        }
        body.insert("clientRequestToken".to_string(), json!(row.token));
        let body = Value::Object(body);

        let first = emulator.create(&body).await;
        assert_eq!(
            first.status,
            200,
            "case {}: expected the first create to answer 200, got {} body {}",
            row.case,
            first.status,
            first.text()
        );
        let created = emulator.describe(&Value::Object(pair(row.check_name, &row.identifier))).await;
        assert_eq!(
            created.status,
            200,
            "case {}: expected the created suppression to be readable, got {} body {}",
            row.case,
            created.status,
            created.text()
        );

        for replay in 1..=row.replays {
            let again = emulator.create(&body).await;
            assert_eq!(
                (again.status, again.text()),
                (first.status, first.text()),
                "case {} replay {replay}: expected the replay to answer the first call's \
                 response, got {} body {}",
                row.case,
                again.status,
                again.text()
            );
            let read = emulator
                .describe(&Value::Object(pair(row.check_name, &row.identifier)))
                .await;
            assert_eq!(
                read.json(),
                created.json(),
                "case {} replay {replay}: expected the stored suppression to stand, got {}",
                row.case,
                read.text()
            );
        }

        // Exactly ONE suppression for the pair, however many times the create was replayed.
        let listed = emulator.listed(row.case, row.check_name).await;
        let matching = listed
            .iter()
            .filter(|entry| entry.get("resourceIdentifier") == created.json().get("resourceIdentifier"))
            .count();
        assert_eq!(
            matching, 1,
            "case {}: expected exactly one suppression for the pair, got {listed:?}",
            row.case
        );
    }
}

/// RULE: the token collides only across DIFFERENT pairs — a second create of one pair under
/// another token is the modelled 409, and the replay above is not that case.
#[tokio::test]
async fn a_second_create_of_one_pair_under_another_token_is_still_a_conflict() {
    let emulator = Emulator::new();
    let check_name = "CONFLICTING_CLIENT_IDS_CHECK";
    let identifier = json!({ "clientId": "conflicting-device" });

    let mut body = pair(check_name, &identifier);
    body.insert("suppressIndefinitely".to_string(), json!(true));
    body.insert("clientRequestToken".to_string(), json!("first-token"));
    let created = emulator.create(&Value::Object(body)).await;
    assert_eq!(
        created.status,
        200,
        "case setup: expected the create to answer 200, got {} body {}",
        created.status,
        created.text()
    );

    // (case, the token the second create carries, the status it must answer)
    let rows: Vec<(&str, &str, u16)> = vec![
        ("the pair's own token", "first-token", 200),
        ("a token of its own", "second-token", 409),
    ];
    for (case, token, expected) in rows {
        let mut repeat = pair(check_name, &identifier);
        repeat.insert("suppressIndefinitely".to_string(), json!(true));
        repeat.insert("clientRequestToken".to_string(), json!(token));
        let reply = emulator.create(&Value::Object(repeat)).await;
        assert_eq!(
            reply.status, expected,
            "case {case}: expected {expected}, got {} body {}",
            reply.status,
            reply.text()
        );
    }

    // A repeat under the pair's own token that would CHANGE the suppression is not a replay
    // of its create: the rows differ from the stored record in one member each — the
    // description, and the expiration definition — and each is the conflict over the pair
    // rather than a 200 that wrote nothing.
    let changed: Vec<(&str, Value)> = vec![
        (
            "another description",
            json!({ "suppressIndefinitely": true, "description": "changed" }),
        ),
        (
            "another expiration definition",
            json!({ "expirationDate": 2_000_000_000_i64 }),
        ),
    ];
    for (case, stated) in changed {
        let mut repeat = pair(check_name, &identifier);
        for (name, value) in stated
            .as_object()
            .unwrap_or_else(|| panic!("case {case}: expected an object of members"))
        {
            repeat.insert(name.clone(), value.clone());
        }
        repeat.insert("clientRequestToken".to_string(), json!("first-token"));
        let reply = emulator.create(&Value::Object(repeat)).await;
        assert_eq!(
            reply.status,
            409,
            "case {case}: expected 409 for a repeat that would change the suppression, got {} \
             body {}",
            reply.status,
            reply.text()
        );
        // …and the stored record stands exactly as the first create left it.
        let read = emulator
            .describe(&Value::Object(pair(check_name, &identifier)))
            .await;
        assert_eq!(
            read.json(),
            json!({
                "checkName": check_name,
                "resourceIdentifier": identifier.clone(),
                "suppressIndefinitely": true,
            }),
            "case {case}: expected the refused repeat to leave the record alone, got {}",
            read.text()
        );
    }
}

/// RULE: "whether a suppression should exist indefinitely or not" is answered by every
/// reader, from every write that defined the expiration: a timed suppression reads back
/// `false` and an indefinite one `true`, from the single-suppression reader and the listing
/// alike.
#[tokio::test]
async fn every_reader_answers_whether_a_suppression_is_indefinite() {
    let emulator = Emulator::new();
    let check_name = "DEVICE_CERTIFICATE_EXPIRING_CHECK";
    let identifier = json!({ "deviceCertificateId": DEVICE_CERTIFICATE_ID });

    let mut created = pair(check_name, &identifier);
    created.insert("expirationDate".to_string(), json!(1_900_000_000_i64));
    created.insert("description".to_string(), json!("expiry warnings muted"));
    created.insert("clientRequestToken".to_string(), json!("indefinite-flag"));
    let reply = emulator.create(&Value::Object(created)).await;
    assert_eq!(
        reply.status,
        200,
        "case setup: expected the create to answer 200, got {} body {}",
        reply.status,
        reply.text()
    );

    // (case, what the write states, the flag every reader must then answer) — the rows walk
    // the write that defined the expiration from the create onward, through an update that
    // moves the date, one that makes the suppression indefinite, one that states the date
    // and the flag together, and one that states neither and so redefines nothing.
    let rows: Vec<(&str, Option<Value>, bool)> = vec![
        ("as created, a timed suppression", None, false),
        (
            "after an update that moves the date",
            Some(json!({ "expirationDate": 2_000_000_000_i64 })),
            false,
        ),
        (
            "after an update that states the date and the flag",
            Some(json!({
                "expirationDate": 2_100_000_000_i64,
                "suppressIndefinitely": false,
            })),
            false,
        ),
        (
            "after an update that makes it indefinite",
            Some(json!({ "suppressIndefinitely": true })),
            true,
        ),
        (
            "after an update that redefines no expiration",
            Some(json!({ "description": "only the description" })),
            true,
        ),
        (
            "after an update that dates it again",
            Some(json!({ "expirationDate": 2_200_000_000_i64 })),
            false,
        ),
    ];

    for (case, update, indefinitely) in rows {
        if let Some(update) = update {
            let mut body = pair(check_name, &identifier);
            for (name, value) in update
                .as_object()
                .unwrap_or_else(|| panic!("case {case}: expected an object of members"))
            {
                body.insert(name.clone(), value.clone());
            }
            let applied = emulator.update(&Value::Object(body)).await;
            assert_eq!(
                applied.status,
                200,
                "case {case}: expected UpdateAuditSuppression to answer 200, got {} body {}",
                applied.status,
                applied.text()
            );
        }

        let described = emulator
            .describe(&Value::Object(pair(check_name, &identifier)))
            .await;
        assert_eq!(
            described.json().get("suppressIndefinitely"),
            Some(&json!(indefinitely)),
            "case {case}: expected the reader to answer suppressIndefinitely {indefinitely}, \
             got {}",
            described.text()
        );

        let listed = emulator.listed(case, check_name).await;
        let entry = listed
            .iter()
            .find(|entry| entry.get("checkName") == Some(&json!(check_name)))
            .unwrap_or_else(|| panic!("case {case}: the listing must report it, got {listed:?}"));
        assert_eq!(
            entry.get("suppressIndefinitely"),
            Some(&json!(indefinitely)),
            "case {case}: expected the listing to answer suppressIndefinitely {indefinitely}, \
             got {entry:?}"
        );
        // The two readers report ONE record, member for member.
        assert_eq!(
            entry.get("expirationDate"),
            described.json().get("expirationDate"),
            "case {case}: expected the listing and the reader to agree on expirationDate, got \
             {entry:?} against {}",
            described.text()
        );
    }
}
