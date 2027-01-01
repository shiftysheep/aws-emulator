// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a request that addresses a playback configuration
//! the account holds none of, end to end over HTTP.
//!
//! Every assertion here goes through the production router with THIS service
//! mounted on it: a signed request is built, dispatched and the JSON response
//! read back — so what is checked is the emulator's wire behaviour. It mounts
//! this service alone, so it lives in this crate rather than in the router's own
//! test target, which links every service crate at once.
//!
//! The rule under test: a request that addresses a playback configuration by
//! name while the account holds none under that name is refused as NOT FOUND —
//! HTTP 404 under `NotFoundException` — with the sentence MediaTailor words that
//! refusal with ON THE ROUTE THAT ANSWERED, its fixed text unchanged and only
//! the request's name and the account the lookup was made in substituted. The
//! READ words it "configuration <name> not found for awsAccountId: <account>";
//! the write paths word the same miss with the shape's own noun and the name
//! alone, which is why each route carries its own sentence here rather than one
//! wording for the resource kind.
//!
//! The suite in `crate::service` pins each route's sentence on one name; this
//! one spans the forms a missing NAME takes against every route at once: a name
//! never created, a name created and then deleted, a name that differs from a
//! stored one only in case, a prefix of a stored name, a stored name with a
//! suffix, a one-character name, a name of digits and underscores, a name with a
//! dot and a long name — each checked while the account DOES hold another
//! configuration, so a miss is a miss because of the name and not because the
//! store is empty.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region this suite signs for, so the ARN it addresses the alerts read
/// with is the one the request's SigV4 credential scope names.
const REGION: &str = "us-east-1";

/// The account every resource of this emulator belongs to, and so the account
/// a lookup through it is made in (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";

/// The signature a request of this suite carries. It is never verified here
/// (this router runs with request authentication off); the `Authorization`
/// header's CREDENTIAL SCOPE is what routes the request to this service.
const SIGNATURE: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// The refusal a request addressing a configuration the account does not hold
/// is answered with: HTTP 404 under this error code.
const NOT_FOUND_STATUS: u16 = 404;
const NOT_FOUND_CODE: &str = "NotFoundException";

/// The sentence the READ of a playback configuration carries when the account
/// holds none under the name addressed: fixed text around the `Name` the request
/// sent and the account it was looked for in.
fn expected_read_message(name: &str) -> String {
    format!("configuration {name} not found for awsAccountId: {ACCOUNT}")
}

/// The sentence the WRITE paths carry for the same miss, and with them the
/// ARN-addressed alerts read: the shape's own noun and the name the request
/// addressed, with no account clause.
fn expected_write_message(name: &str) -> String {
    format!("PlaybackConfiguration {name} not found")
}

/// One dispatched request's answer.
struct Reply {
    status: u16,
    /// The `x-amzn-errortype` header restJson1 resolves an error shape from.
    error_code: String,
    /// The parsed JSON body, or `Value::Null` for an empty one.
    body: Value,
}

impl Reply {
    fn get(&self, pointer: &str) -> &Value {
        self.body.pointer(pointer).unwrap_or(&Value::Null)
    }

    /// The refusal's text, read under whichever member the error shape that
    /// answered declares for it: this service's one modelled error spells it
    /// `Message`, the shapes it synthesises for the failures its model declares
    /// none for spell it `message`, and a body carries exactly one of the two.
    fn message(&self) -> String {
        match self.get("/Message").as_str() {
            Some(text) => text.to_string(),
            None => self.get("/message").as_str().unwrap_or_default().to_string(),
        }
    }
}

/// The emulator under test: the MediaTailor service mounted on the real router.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(engine));
        Self { router }
    }

    async fn request(&self, method: &str, uri: &str, body: Option<Value>) -> Reply {
        let payload = match body {
            Some(value) => bytes::Bytes::from(serde_json::to_vec(&value).expect("serialize body")),
            None => bytes::Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", format!("api.mediatailor.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20260101/{REGION}/mediatailor/\
                     aws4_request, SignedHeaders=host;x-amz-date, Signature={SIGNATURE}"
                ),
            )
            .header("content-type", "application/json")
            .body(payload)
            .expect("build request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply {
            status,
            error_code,
            body,
        }
    }

    /// `PutPlaybackConfiguration`: every member travels in the body.
    async fn put(&self, name: &str) -> Reply {
        self.request("PUT", "/playbackConfiguration", Some(json!({ "Name": name })))
            .await
    }

    /// `GetPlaybackConfiguration`: `Name` is the `@httpLabel`.
    async fn get(&self, name: &str) -> Reply {
        self.request(
            "GET",
            &format!("/playbackConfiguration/{}", encode(name)),
            None,
        )
        .await
    }

    /// `DeletePlaybackConfiguration`: `Name` is the `@httpLabel`.
    async fn delete(&self, name: &str) -> Reply {
        self.request(
            "DELETE",
            &format!("/playbackConfiguration/{}", encode(name)),
            None,
        )
        .await
    }

    /// `ConfigureLogsForPlaybackConfiguration`: the configuration it addresses
    /// travels in the body as `PlaybackConfigurationName`.
    async fn configure_logs(&self, name: &str) -> Reply {
        self.request(
            "PUT",
            "/configureLogs/playbackConfiguration",
            Some(json!({ "PlaybackConfigurationName": name, "PercentEnabled": 10 })),
        )
        .await
    }

    /// `ListAlerts`: the resource it addresses travels in the query string as
    /// the ARN of a playback configuration, which carries the configuration's
    /// name in its resource path.
    async fn list_alerts(&self, name: &str) -> Reply {
        let arn = format!("arn:aws:mediatailor:{REGION}:{ACCOUNT}:playbackConfiguration/{name}");
        self.request("GET", &format!("/alerts?resourceArn={}", encode(&arn)), None)
            .await
    }
}

/// Percent-encode a value bound to a URI path segment or query parameter, the
/// way an AWS SDK does: everything outside the RFC 3986 unreserved set is
/// escaped, so an ARN's `:` and `/` travel as one value. The escaping is the
/// crate's rule, not a second copy of it.
fn encode(value: &str) -> String {
    percent_encoding::utf8_percent_encode(value, percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// The name a configuration is STORED under while this suite runs, so the
/// missing names below are checked against a store that is not empty: a miss is
/// a miss because the account holds no configuration under THAT name, not
/// because it holds none at all.
const STORED: &str = "stored-configuration";

/// The names the account holds no configuration under, each a different form of
/// a miss. `created_then_deleted` says whether the name must be stored and
/// removed again before it is addressed.
struct MissingName {
    case: &'static str,
    name: String,
    created_then_deleted: bool,
}

fn missing_names() -> Vec<MissingName> {
    let row = |case: &'static str, name: String| MissingName {
        case,
        name,
        created_then_deleted: false,
    };
    vec![
        row("never created", "never-created".to_string()),
        MissingName {
            case: "created and then deleted",
            name: "removed-configuration".to_string(),
            created_then_deleted: true,
        },
        row("a stored name in another case", STORED.to_uppercase()),
        row("a prefix of a stored name", "stored".to_string()),
        row("a stored name with a suffix", format!("{STORED}-2")),
        row("a one-character name", "x".to_string()),
        row("digits and underscores", "pc_2026_01".to_string()),
        row("a name with a dot", "pc.west.1".to_string()),
        row("a long name", "c".repeat(120)),
    ]
}

/// Every route that addresses a playback configuration by name words a miss as
/// AWS does: the fixed sentence with the request's name and the account the
/// lookup was made in substituted, under HTTP 404 / `NotFoundException`.
#[tokio::test]
async fn a_missing_playback_configuration_is_refused_in_the_documented_words() {
    for row in missing_names() {
        let emulator = Emulator::new();
        let stored = emulator.put(STORED).await;
        assert_eq!(
            stored.status,
            200,
            "case {:?}: setup must store {STORED:?}, got {} {:?}",
            row.case,
            stored.status,
            stored.body
        );
        if row.created_then_deleted {
            let created = emulator.put(&row.name).await;
            assert_eq!(
                created.status,
                200,
                "case {:?}: setup must store {:?}, got {} {:?}",
                row.case,
                row.name,
                created.status,
                created.body
            );
            let removed = emulator.delete(&row.name).await;
            assert_eq!(
                removed.status,
                204,
                "case {:?}: setup must delete {:?}, got {} {:?}",
                row.case,
                row.name,
                removed.status,
                removed.body
            );
        }

        let routes: Vec<(&str, String, Reply)> = vec![
            (
                "GetPlaybackConfiguration",
                expected_read_message(&row.name),
                emulator.get(&row.name).await,
            ),
            (
                "ConfigureLogsForPlaybackConfiguration",
                expected_write_message(&row.name),
                emulator.configure_logs(&row.name).await,
            ),
            (
                "ListAlerts",
                expected_write_message(&row.name),
                emulator.list_alerts(&row.name).await,
            ),
        ];
        for (route, expected, refused) in routes {
            assert_eq!(
                refused.status,
                NOT_FOUND_STATUS,
                "case {:?} on {route}: expected status {NOT_FOUND_STATUS}, got {} {:?}",
                row.case,
                refused.status,
                refused.body
            );
            assert_eq!(
                refused.error_code,
                NOT_FOUND_CODE,
                "case {:?} on {route}: expected {NOT_FOUND_CODE}, got {:?}",
                row.case,
                refused.error_code
            );
            assert_eq!(
                refused.message(),
                expected,
                "case {:?} on {route}: expected {expected:?}, got {:?}",
                row.case,
                refused.message()
            );
        }

        // The miss is about the name the request sent: the configuration the
        // account DOES hold still reads back.
        let held = emulator.get(STORED).await;
        assert_eq!(
            held.status,
            200,
            "case {:?}: expected {STORED:?} to still be held, got {} {:?}",
            row.case,
            held.status,
            held.body
        );
    }
}

/// The only parts of the read's sentence that vary are the name and the account:
/// two different missing names get sentences that differ in exactly the name, and
/// the account clause names the account this emulator's resources belong to.
#[tokio::test]
async fn only_the_name_and_the_account_vary_in_the_refusal() {
    let emulator = Emulator::new();
    let first = emulator.get("absent-one").await.message();
    let second = emulator.get("absent-two").await.message();
    assert_eq!(
        first.replace("absent-one", "absent-two"),
        second,
        "expected two misses to differ in exactly the name, got {first:?} and {second:?}"
    );
    assert_eq!(
        first,
        expected_read_message("absent-one"),
        "expected the read's fixed text, got {first:?}"
    );
    assert!(
        first.ends_with(&format!(
            " not found for awsAccountId: {}",
            engine::EMULATOR_ACCOUNT_ID
        )),
        "expected the account clause to name the account this emulator's resources belong to, \
         got {first:?}"
    );
}
