// SPDX-License-Identifier: CC0-1.0

//! Probes how this service WORDS a request one of its constraints refuses.
//!
//! The rule under test: a constraint refusal quotes the value it rejected. AWS words every
//! one of them as `N validation error(s) detected: Value '<value>' at '<member path>' failed
//! to satisfy constraint: <requirement>`, where `<value>` is the value the request carried at
//! that member rendered as the service renders it (a string as its own text, a number as its
//! digits, a list as `[<element>, …]`), `<member path>` is the dotted path of the member that
//! failed and `<requirement>` is the requirement clause. The value is the only place a refusal
//! reports the request's own input back, so a client cannot tell WHICH value was rejected
//! unless the clause carries it — and a clause that quotes nothing is not that sentence.
//!
//! Three things follow, and each has a table below:
//!
//! * every clause quotes its value, whichever member, operation, binding or depth carried it,
//!   and however long the value is — a member the model declares longer than the framework's
//!   own echo ceiling included;
//! * a constraint the model declares on a UNION member is enforced like any other, so
//!   `SourceData$x509CertificateData`'s `@length(1, 204800)`
//!   (`smithy_query(query="shape", shape="SourceData")`) is checked at both its published
//!   bounds;
//! * a refusal names the values the SERVICE admits: `TrustAnchorType` declares three values
//!   and the model ties a `SourceData` member to two of them, so a source of the third names
//!   no certificate authority and is refused rather than stored.
//!
//! The harness below is local to this suite: each sibling suite's client is private to its
//! own module, and the targets are compiled into one test binary only as separate modules.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// A PEM bundle holding one real certificate authority, kept beside the suites that need
/// one: a trust anchor's certificate data has to read as PEM X.509 certificates, so a row
/// that is not about the certificate data presents an authority a trust anchor can hold.
const CERTIFICATE_BUNDLE_PEM: &str = include_str!("../data/certificate_authority_a.pem");

/// The Region the suite signs for.
const REGION: &str = "us-east-2";

/// The account every ARN this emulator mints carries.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The published bounds of `SourceData$x509CertificateData`: `@length(min: 1, max: 204800)`
/// (`smithy_query(query="shape", shape="SourceData")`).
const CERTIFICATE_DATA_MIN: usize = 1;
const CERTIFICATE_DATA_MAX: usize = 204_800;

/// The `sourceType` the model declares that it ties no `SourceData` member to, and which
/// this service therefore admits no source of
/// (`smithy_query(query="shape", shape="TrustAnchorType,SourceData")`).
const UNADMITTED_SOURCE_TYPE: &str = "SELF_SIGNED_REPOSITORY";

/// The values a refusal names for `TrustAnchorType`: the two this service admits, in the
/// order every value set of this service is listed in.
const ADMITTED_SOURCE_TYPE_SET: &str = "[CERTIFICATE_BUNDLE, AWS_ACM_PCA]";

/// A client over one emulator: one engine, one mounted service, so every request in a test
/// observes the state the previous one wrote.
struct Client {
    router: MultiServiceRouter,
}

/// One HTTP answer: the status, the parsed JSON body (`Value::Null` for an empty body) and
/// the wire error code when the answer is a failure.
#[derive(Debug)]
struct Answer {
    status: u16,
    body: Value,
    error_code: String,
}

impl Answer {
    /// The `message` the answer carries, or the empty string when it carries none.
    fn message(&self) -> &str {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
    }
}

impl Client {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_rolesanywhere_rolesanywhere::EmulatedService::new(engine),
        );
        Self { router }
    }

    async fn send(&self, method: &str, uri: &str, body: Option<Value>) -> Answer {
        let payload = body
            .map(|value| bytes::Bytes::from(serde_json::to_vec(&value).expect("serialize body")))
            .unwrap_or_default();
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            // The SigV4 credential scope is how the router resolves the service and how the
            // handler learns the request's Region.
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/{REGION}/rolesanywhere/aws4_request, \
                     SignedHeaders=host, Signature=deadbeef"
                ),
            )
            .body(payload)
            .expect("build request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let header_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .rsplit(['#', '/'])
            .next()
            .unwrap_or_default()
            .to_string();
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        let error_code = if header_code.is_empty() {
            body.get("__type")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .rsplit(['#', '/'])
                .next()
                .unwrap_or_default()
                .to_string()
        } else {
            header_code
        };
        Answer {
            status,
            body,
            error_code,
        }
    }

    async fn create_trust_anchor(&self, body: Value) -> Answer {
        self.send("POST", "/trustanchors", Some(body)).await
    }

    async fn update_trust_anchor(&self, id: &str, body: Value) -> Answer {
        self.send("PATCH", &format!("/trustanchor/{id}"), Some(body))
            .await
    }

    async fn list_trust_anchors(&self) -> Answer {
        self.send("GET", "/trustanchors", None).await
    }
}

/// A `Source` carrying certificate data in the member the model ties `CERTIFICATE_BUNDLE`
/// to.
fn bundle_source(data: &str) -> Value {
    json!({
        "sourceType": "CERTIFICATE_BUNDLE",
        "sourceData": {"x509CertificateData": data},
    })
}

/// An IAM role ARN of the form a profile's `roleArns` entry has to carry.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{name}")
}

/// AWS's one-error envelope over one clause: the value the request carried, the member path
/// and the requirement that value failed.
fn one_error_clause(value: &str, member_path: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member_path}' failed to satisfy \
         constraint: {requirement}"
    )
}

/// The requirement clause a `@length` ceiling states.
fn at_most(max: usize) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// The requirement clause a `@length` floor states.
fn at_least(min: usize) -> String {
    format!("Member must have length greater than or equal to {min}")
}

/// One refused request: where it goes, what it carries, and the clause its refusal must
/// state.
struct RefusalCase {
    label: String,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    value: String,
    member_path: &'static str,
    requirement: String,
}

/// Assert `case` is refused 400 `ValidationException` with the clause it states.
async fn assert_refused(client: &Client, case: &RefusalCase) {
    let label = case.label.as_str();
    let answer = client
        .send(case.method, &case.uri, case.body.clone())
        .await;
    assert_eq!(
        (answer.status, answer.error_code.as_str()),
        (400, "ValidationException"),
        "case {label:?}: expected the modelled 400 ValidationException, got {answer:?}"
    );
    let expected = one_error_clause(&case.value, case.member_path, &case.requirement);
    assert_eq!(
        answer.message(),
        expected,
        "case {label:?}: expected message {expected:?}, got {:?}",
        answer.message()
    );
}

/// Every refusal of this service quotes the value the request carried at the member it names
/// — whichever member, operation and depth carried it, and however long the value is.
///
/// The rows differ along what the rule generalises over: the operation (two creates and an
/// update), the depth the member sits at (a request member, a member nested in a structure,
/// a member nested in a union behind one, and an element of a list), the kind of value (a
/// string, a list, a number), the constraint class (a length floor, a length ceiling, an
/// expression, a value set, a range, and a requirement the handler states), and the LENGTH of
/// the value — one row carries a value far past the 256-byte ceiling the framework's own walk
/// elides a clause's value at, which an elided clause could not state.
#[tokio::test]
async fn a_constraint_clause_quotes_the_value_the_request_carried() {
    let client = Client::new();

    // A list one element past `RoleArnList`'s `@length(0, 250)`
    // (`smithy_query(query="shape", shape="RoleArnList")`), which AWS quotes as its bracketed
    // elements.
    let over_long_role_arns: Vec<String> = (1..=251).map(|n| role_arn(&format!("R{n}"))).collect();
    let quoted_role_arns = format!("[{}]", over_long_role_arns.join(", "));
    // And a list one element past `ManagedPolicyList`'s `@length(0, 50)`, the other bounded
    // list of scalars this model declares — the issue cited neither of these two members
    // together, so both are rows.
    let over_long_policies: Vec<String> = (1..=51)
        .map(|n| format!("arn:aws:iam::{ACCOUNT}:policy/P{n}"))
        .collect();
    let quoted_policies = format!("[{}]", over_long_policies.join(", "));
    // A certificate bundle whose length breaks nothing but whose CONTENT does: 1024
    // characters, four times the framework's own echo ceiling, so a clause that elided it
    // would not state it.
    let long_name = "n".repeat(300);

    let cases = vec![
        RefusalCase {
            label: "a string one character past its ceiling, nested in a union".to_string(),
            method: "POST",
            uri: "/trustanchors".to_string(),
            body: Some(json!({
                "name": "quoted anchor",
                "source": bundle_source(&"A".repeat(CERTIFICATE_DATA_MAX + 1)),
            })),
            value: "A".repeat(CERTIFICATE_DATA_MAX + 1),
            member_path: "source.sourceData.x509CertificateData",
            requirement: at_most(CERTIFICATE_DATA_MAX),
        },
        RefusalCase {
            label: "an empty string under its floor, nested in a union".to_string(),
            method: "POST",
            uri: "/trustanchors".to_string(),
            body: Some(json!({"name": "quoted anchor", "source": bundle_source("")})),
            value: String::new(),
            member_path: "source.sourceData.x509CertificateData",
            requirement: at_least(CERTIFICATE_DATA_MIN),
        },
        RefusalCase {
            label: "a value outside an enumerated type, nested in a structure".to_string(),
            method: "POST",
            uri: "/trustanchors".to_string(),
            body: Some(json!({
                "name": "quoted anchor",
                "source": {
                    "sourceType": "CERTIFICATE_CHAIN",
                    "sourceData": {"x509CertificateData": CERTIFICATE_BUNDLE_PEM},
                },
            })),
            value: "CERTIFICATE_CHAIN".to_string(),
            member_path: "source.sourceType",
            requirement: format!("Member must satisfy enum value set: {ADMITTED_SOURCE_TYPE_SET}"),
        },
        RefusalCase {
            label: "a string past the framework's own echo ceiling".to_string(),
            method: "POST",
            uri: "/trustanchors".to_string(),
            body: Some(json!({
                "name": long_name.clone(),
                "source": bundle_source(CERTIFICATE_BUNDLE_PEM),
            })),
            value: long_name.clone(),
            member_path: "name",
            requirement: at_most(255),
        },
        RefusalCase {
            label: "a list one element past its ceiling".to_string(),
            method: "POST",
            uri: "/profiles".to_string(),
            body: Some(json!({"name": "quoted profile", "roleArns": over_long_role_arns})),
            value: quoted_role_arns,
            member_path: "roleArns",
            requirement: at_most(250),
        },
        RefusalCase {
            label: "the other bounded list of scalars, one element past its ceiling"
                .to_string(),
            method: "POST",
            uri: "/profiles".to_string(),
            body: Some(json!({
                "name": "quoted profile",
                "roleArns": [role_arn("Fine")],
                "managedPolicyArns": over_long_policies,
            })),
            value: quoted_policies,
            member_path: "managedPolicyArns",
            requirement: at_most(50),
        },
        RefusalCase {
            label: "a list ELEMENT the handler judges".to_string(),
            method: "POST",
            uri: "/profiles".to_string(),
            body: Some(json!({
                "name": "quoted profile",
                "roleArns": [role_arn("Fine"), "arn:aws:iam::ACCOUNT:role/Second"],
            })),
            value: "arn:aws:iam::ACCOUNT:role/Second".to_string(),
            member_path: "roleArns.2.member",
            requirement: "Member must be an IAM role ARN of the form \
                          arn:<partition>:iam::<account>:role/<name>"
                .to_string(),
        },
        RefusalCase {
            label: "a value outside the expression its shape publishes".to_string(),
            method: "POST",
            uri: "/trustanchors".to_string(),
            body: Some(json!({
                "name": "not a name!",
                "source": bundle_source(CERTIFICATE_BUNDLE_PEM),
            })),
            value: "not a name!".to_string(),
            member_path: "name",
            requirement: "Member must satisfy regular expression pattern: [ a-zA-Z0-9-_]*"
                .to_string(),
        },
        RefusalCase {
            label: "a number outside the range its shape publishes".to_string(),
            method: "PATCH",
            uri: "/put-notifications-settings".to_string(),
            body: Some(json!({
                "trustAnchorId": "00000000-0000-0000-0000-000000000000",
                "notificationSettings": [
                    {"enabled": true, "event": "CA_CERTIFICATE_EXPIRY", "threshold": 0},
                ],
            })),
            value: "0".to_string(),
            member_path: "notificationSettings.1.member.threshold",
            requirement: "Member must have value greater than or equal to 1".to_string(),
        },
    ];

    for case in &cases {
        assert_refused(&client, case).await;
    }
}

/// A constraint the model declares on a UNION member is enforced like any other: the
/// certificate data a trust-anchor write carries is held to the published `@length` of
/// `SourceData$x509CertificateData` at both ends, before any handler reads it.
///
/// The rows are the bound's own neighbourhood: one character under the floor (the empty
/// value), the floor itself, the ceiling itself, and one character past the ceiling. A value
/// INSIDE the bounds is not refused for its length — it reaches the handler's own rule about
/// what certificate data is, which states a different sentence — so the two inner rows pin
/// that the bound admits them.
#[tokio::test]
async fn certificate_data_is_held_to_its_published_length_bounds() {
    let client = Client::new();
    let refused_for_length: [(&str, usize, String); 2] = [
        ("under-the-floor", CERTIFICATE_DATA_MIN - 1, at_least(CERTIFICATE_DATA_MIN)),
        ("past-the-ceiling", CERTIFICATE_DATA_MAX + 1, at_most(CERTIFICATE_DATA_MAX)),
    ];
    for (case, length, requirement) in refused_for_length {
        let data = "A".repeat(length);
        for (path, answer) in [
            (
                "CreateTrustAnchor",
                client
                    .create_trust_anchor(json!({
                        "name": "bounded bundle",
                        "source": bundle_source(&data),
                    }))
                    .await,
            ),
            (
                "UpdateTrustAnchor",
                client
                    .update_trust_anchor(
                        "00000000-0000-0000-0000-000000000000",
                        json!({"source": bundle_source(&data)}),
                    )
                    .await,
            ),
        ] {
            let case = format!("{case}/{path}");
            assert_eq!(
                (answer.status, answer.error_code.as_str()),
                (400, "ValidationException"),
                "case {case:?}: a bundle outside the published length must be refused with \
                 the modelled error, got {answer:?}"
            );
            let expected = one_error_clause(
                &data,
                "source.sourceData.x509CertificateData",
                &requirement,
            );
            assert_eq!(
                answer.message(),
                expected,
                "case {case:?}: expected the published bound's clause, got {:?}",
                answer.message()
            );
        }
    }

    // And a value INSIDE the bounds is not refused for its length: both ends of the admitted
    // range reach the rule about what certificate data IS, which words itself differently.
    for (case, length) in [
        ("at-the-floor", CERTIFICATE_DATA_MIN),
        ("at-the-ceiling", CERTIFICATE_DATA_MAX),
    ] {
        let answer = client
            .create_trust_anchor(json!({
                "name": "bounded bundle",
                "source": bundle_source(&"A".repeat(length)),
            }))
            .await;
        assert_eq!(
            answer.message(),
            "Error creating TrustAnchor. Bad certificate data",
            "case {case:?}: a bundle inside the published length must not be refused for its \
             length, got {answer:?}"
        );
    }
}

/// A `sourceType` this service does not admit is refused as a value outside the member's
/// value set, naming the values it does admit, and no trust anchor is created for it.
///
/// The rows differ along the write that carried it (the create and the update judge a source
/// the same way) and the certificate data beside it (the data member the model ties to each
/// admitted type), because the refusal is about the type and not about the data.
#[tokio::test]
async fn a_source_type_the_service_does_not_admit_is_refused_and_stores_nothing() {
    let client = Client::new();
    let expected = one_error_clause(
        UNADMITTED_SOURCE_TYPE,
        "source.sourceType",
        &format!("Member must satisfy enum value set: {ADMITTED_SOURCE_TYPE_SET}"),
    );

    // A stored anchor of an admitted type, so the update rows address a real record and a
    // refused update can be shown to have written nothing.
    let created = client
        .create_trust_anchor(json!({
            "name": "admitted anchor",
            "source": bundle_source(CERTIFICATE_BUNDLE_PEM),
        }))
        .await;
    assert_eq!(
        created.status, 201,
        "setup: a source of an admitted type must be accepted, got {created:?}"
    );
    let anchor = created
        .body
        .get("trustAnchor")
        .cloned()
        .unwrap_or_else(|| panic!("setup: no trustAnchor in {created:?}"));
    let id = anchor
        .get("trustAnchorId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("setup: no trustAnchorId in {anchor:?}"))
        .to_string();
    let stored_source = anchor
        .get("source")
        .cloned()
        .unwrap_or_else(|| panic!("setup: no source in {anchor:?}"));

    let unadmitted_sources = [
        (
            "with-certificate-data",
            json!({
                "sourceType": UNADMITTED_SOURCE_TYPE,
                "sourceData": {"x509CertificateData": CERTIFICATE_BUNDLE_PEM},
            }),
        ),
        (
            "with-a-private-ca-arn",
            json!({
                "sourceType": UNADMITTED_SOURCE_TYPE,
                "sourceData": {
                    "acmPcaArn": format!(
                        "arn:aws:acm-pca:{REGION}:{ACCOUNT}:certificate-authority/\
                         11111111-2222-3333-4444-555555555555"
                    ),
                },
            }),
        ),
    ];

    for (case, source) in unadmitted_sources {
        let name = format!("refused-{case}");
        let created = client
            .create_trust_anchor(json!({"name": name, "source": source.clone()}))
            .await;
        assert_eq!(
            (created.status, created.error_code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: a create carrying a source type the service does not admit must \
             be refused, got {created:?}"
        );
        assert_eq!(
            created.message(),
            expected,
            "case {case:?}: the refusal must name the admitted value set, got {created:?}"
        );
        assert!(
            created.body.get("trustAnchor").is_none(),
            "case {case:?}: a refused create must report no trust anchor, got {created:?}"
        );

        let updated = client
            .update_trust_anchor(&id, json!({"source": source}))
            .await;
        assert_eq!(
            (updated.status, updated.error_code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: an update carrying one must be refused the same way, got \
             {updated:?}"
        );
        assert_eq!(
            updated.message(),
            expected,
            "case {case:?}: the update's refusal must name the admitted value set, got \
             {updated:?}"
        );
    }

    // Nothing was created for a refused type, and the stored anchor keeps the source it had.
    let listed = client.list_trust_anchors().await;
    let anchors = listed
        .body
        .get("trustAnchors")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        anchors.len(),
        1,
        "a refused source type must mint no trust anchor, got {listed:?}"
    );
    assert_eq!(
        anchors[0].get("source"),
        Some(&stored_source),
        "a refused update must leave the stored source alone, got {listed:?}"
    );
}
