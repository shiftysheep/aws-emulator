// SPDX-License-Identifier: CC0-1.0

//! HOW A LICENCE TYPE THIS SERVICE DOES NOT OFFER IS REFUSED, end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing, the path
//! bindings, the refusal this endpoint words and serialization — the same path a client
//! takes.
//!
//! THE RULE UNDER TEST: `AssociateLicense$licenseType` and `DisassociateLicense$licenseType`
//! are both `@httpLabel` members targeting `LicenseType`, whose value set is
//! `[ENTERPRISE, ENTERPRISE_FREE_TRIAL]`
//! (`smithy_query(query="shape",shape="LicenseType")`), and both operations model
//! `ValidationException` (`@httpError` 400). A value outside that set is refused with that
//! shape, stated ABOUT THE LICENCE rather than in the generic member-constraint sentence:
//! the fixed text `License type requested is invalid. Requested license type:` followed by
//! the value the request's own path segment carried, which is the only variable part. The
//! refusal carries the `reason` the model marks `@required` and a `fieldList` naming
//! `licenseType`, like every other member refusal of this service, and the call reads and
//! writes nothing — the refusal is about the request, so an id naming no workspace draws it
//! too.
//!
//! The tables span what the rule generalises over: WHICH operation carries the member (both
//! of them), the value the path segment carried (a licence tier of another product, an
//! admitted value in the wrong case, a value whose prefix is an admitted one, an empty-ish
//! one-character value, a long one), and whether the workspace the path names exists — plus
//! the control that each admitted value is NOT refused this way.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_grafana_awsgrafanacontrolplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service: it is what routes a request here.
const SIGNED_FOR_EU_WEST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/grafana/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The modelled refusal of a member value, and the status its `@httpError` publishes.
const VALIDATION_EXCEPTION: &str = "ValidationException";
const VALIDATION_STATUS: u16 = 400;

/// The `reason` a `ValidationException` about one member's value carries, from
/// `ValidationExceptionReason`'s own value set.
const FIELD_VALIDATION_FAILED: &str = "FIELD_VALIDATION_FAILED";

/// The member under test, as the wire spells it.
const MEMBER: &str = "licenseType";

/// The FIXED part of the sentence this service states for such a value; the value the
/// request carried follows it. Spelled out here rather than imported, so a wrong wording in
/// the implementation fails.
const INVALID_LICENSE_TYPE: &str = "License type requested is invalid. Requested license type:";

/// `LicenseType`'s whole value set, which a refused value is outside of. Source:
/// `smithy_query(query="shape",shape="LicenseType")`.
const ADMITTED_LICENSE_TYPES: [&str; 2] = ["ENTERPRISE", "ENTERPRISE_FREE_TRIAL"];

/// The IAM role a `CUSTOMER_MANAGED` create names.
const ROLE: &str = "arn:aws:iam::000000000000:role/GrafanaFixture";

/// A well-formed `WorkspaceId` nothing ever minted (`^g-[0-9a-f]{10}$`).
const UNMINTED_WORKSPACE_ID: &str = "g-0123456789";

/// How long a case waits for the clock to settle a workspace, and how often it looks again.
const CLOCK_DEADLINE: Duration = Duration::from_secs(30);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    fn error_code(&self) -> &str {
        self.body["__type"].as_str().unwrap_or_default()
    }

    fn message(&self) -> &str {
        self.body["message"].as_str().unwrap_or_default()
    }

    /// The `fieldList` entries the answer names, by member name.
    fn named_fields(&self) -> Vec<String> {
        self.body["fieldList"]
            .as_array()
            .map(|fields| {
                fields
                    .iter()
                    .map(|field| field["name"].as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default()
    }
}

fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "grafana.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_EU_WEST_1);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    Answer { status, body }
}

/// A settled workspace, so a case about the licence member is not answered as the conflict
/// an in-flight create is. The loop waits for the CONDITION a read reports.
async fn active_workspace(router: &MultiServiceRouter) -> String {
    let created = call(
        router,
        "POST",
        "/workspaces",
        Some(json!({
            "accountAccessType": "CURRENT_ACCOUNT",
            "permissionType": "CUSTOMER_MANAGED",
            "authenticationProviders": ["SAML"],
            "workspaceRoleArn": ROLE,
        })),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "the fixture create must be accepted, got {} with {:?}",
        created.status, created.body
    );
    let id = created.body["workspace"]["id"]
        .as_str()
        .expect("the create answers an id")
        .to_string();

    let deadline = std::time::Instant::now() + CLOCK_DEADLINE;
    loop {
        let described = call(router, "GET", &format!("/workspaces/{id}"), None).await;
        if described.body["workspace"]["status"].as_str() == Some("ACTIVE") {
            return id;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the fixture workspace never reached ACTIVE, last read {} with {:?}",
            described.status,
            described.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The two operations that carry the member, each at the method its own `@http` trait binds
/// its route to.
fn licence_operations() -> [(&'static str, &'static str); 2] {
    [
        ("AssociateLicense", "POST"),
        ("DisassociateLicense", "DELETE"),
    ]
}

/// THE RULE: a `licenseType` outside `LicenseType`'s value set is refused with the modelled
/// `ValidationException` stated about the LICENCE — the fixed text followed by the value the
/// request carried — whichever operation carried it and whether or not the workspace exists.
#[tokio::test]
async fn a_license_type_outside_the_value_set_is_refused_about_the_licence() {
    // The values a path segment can carry that `LicenseType` does not admit.
    let refused_values = [
        "STANDARD",
        "enterprise",
        "ENTERPRISE_TRIAL",
        "E",
        "ENTERPRISEFREETRIAL",
    ];

    let router = emulator();
    let held = active_workspace(&router).await;

    for (operation, method) in licence_operations() {
        for (which, workspace) in [
            ("a workspace the account holds", held.clone()),
            (
                "an id nothing ever minted",
                UNMINTED_WORKSPACE_ID.to_string(),
            ),
        ] {
            for value in refused_values {
                let case = format!("{operation} {value:?} against {which}");
                let answer = call(
                    &router,
                    method,
                    &format!("/workspaces/{workspace}/licenses/{value}"),
                    None,
                )
                .await;
                assert_eq!(
                    answer.status, VALIDATION_STATUS,
                    "case {case:?}: expected HTTP {VALIDATION_STATUS}, got {} with {:?}",
                    answer.status, answer.body
                );
                assert_eq!(
                    answer.error_code(),
                    VALIDATION_EXCEPTION,
                    "case {case:?}: expected {VALIDATION_EXCEPTION}, got {:?}",
                    answer.body
                );
                assert_eq!(
                    answer.message(),
                    format!("{INVALID_LICENSE_TYPE} {value}"),
                    "case {case:?}: expected the service's own sentence about the licence, \
                     got {:?}",
                    answer.message()
                );
                assert_eq!(
                    answer.body["reason"].as_str().unwrap_or_default(),
                    FIELD_VALIDATION_FAILED,
                    "case {case:?}: expected reason {FIELD_VALIDATION_FAILED}, got {:?}",
                    answer.body
                );
                assert!(
                    answer.named_fields().iter().any(|name| name == MEMBER),
                    "case {case:?}: the refusal must name {MEMBER} in its fieldList, got {:?}",
                    answer.named_fields()
                );
                // The generic member-constraint sentence of another error class is NOT what
                // this service states here: it would list the enum's own members back.
                assert!(
                    !answer.message().contains("failed to satisfy constraint"),
                    "case {case:?}: the refusal must not fall through to the generic \
                     constraint sentence, got {:?}",
                    answer.message()
                );
            }
        }
    }
}

/// THE CONTROL: each value `LicenseType` DOES admit is not refused this way — it reaches the
/// operation's own answer, which for `DisassociateLicense` against an id naming no workspace
/// is the modelled `ResourceNotFoundException`, and for `AssociateLicense` is whatever that
/// operation's own rules about the licence it was handed say.
#[tokio::test]
async fn an_admitted_license_type_reaches_the_operations_own_answer() {
    let router = emulator();
    for (operation, method) in licence_operations() {
        for value in ADMITTED_LICENSE_TYPES {
            let case = format!("{operation} {value:?}");
            let answer = call(
                &router,
                method,
                &format!("/workspaces/{UNMINTED_WORKSPACE_ID}/licenses/{value}"),
                None,
            )
            .await;
            assert_ne!(
                answer.message(),
                format!("{INVALID_LICENSE_TYPE} {value}"),
                "case {case:?}: an admitted value must not be refused as an invalid licence \
                 type, got {:?}",
                answer.body
            );
            // The REMOVAL carries nothing else to judge, so an admitted value there reaches
            // the operation's own not-found answer about the workspace.
            if operation != "DisassociateLicense" {
                continue;
            }
            assert_eq!(
                answer.status, 404,
                "case {case:?}: an admitted value on an id naming no workspace must reach the \
                 operation's own not-found answer, got {} with {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.error_code(),
                "ResourceNotFoundException",
                "case {case:?}: expected ResourceNotFoundException, got {:?}",
                answer.body
            );
        }
    }
}
