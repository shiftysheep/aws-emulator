// SPDX-License-Identifier: CC0-1.0

//! WHO may tag a resource of this service, and what a tag write persists — driven end to
//! end over the real wire path (a restJson1 request through the multi-service router into
//! the mounted service), so what is asserted is what a client holding those credentials
//! sees.
//!
//! RULES under test:
//!
//! * every tagging operation evaluates the identity-based IAM policies in force on the
//!   principal its credentials name against `scn:<OperationName>`, on the resource the
//!   request ADDRESSED, BEFORE it reads or writes anything — so a request no statement
//!   allows (IAM's default deny), or one an explicit `Deny` covers, is answered HTTP 403
//!   `AccessDeniedException`, no tag is written, and nothing about the resource is
//!   disclosed; a request a matching `Allow` covers reaches the operation's own answer;
//! * a tag write persists onto the STORED record of the resource the ARN names, whatever
//!   kind of resource that is, and a later read reports exactly what was written: the keys
//!   a write carried are added or replaced and the ones it did not name are left alone;
//! * a tag removal takes off the stored record exactly the keys it NAMES, whatever their
//!   values were, and leaves every other tag of that resource alone; a key the resource
//!   does not carry takes nothing off and is still a success;
//! * a well-formed `AscResourceArn` naming a resource the store does not hold is a
//!   `ResourceNotFoundException` (404) rather than a tag held against nothing;
//! * a call addressed to a resource INSIDE an instance is answered about the instance first:
//!   an ARN naming a resource within an instance that is no instance of the calling account
//!   is `AccessDeniedException` (403) carrying the gateway's authorization-failure sentence,
//!   the same refusal a read of that very resource answers with.
//!
//! The role, its policies and the session live in the IAM and STS stores of the SAME
//! shared engine — the stores those services' own handlers write — so the documents under
//! test are the ones `iam:PutRolePolicy` stores and the principal a refusal blames is the
//! one `sts:GetCallerIdentity` answers for the key the request signed with.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::SystemTime;

use bytes::Bytes;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde_json::{json, Value};
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
use service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts;
use service_com_amazonaws_supplychain_galaxypublicapigateway::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The canonical account id every ARN this emulator mints carries
/// (`engine::emulator_account_id`).
const ACCOUNT: &str = "000000000000";

/// The Region every call below is signed for.
const REGION: &str = "us-east-1";

/// The access key id of the account's own published credential: a key neither STS nor IAM
/// holds a record for, which is the position AWS account root credentials are in.
const ACCOUNT_KEY_ID: &str = "AKIDEXAMPLE";

/// The access key id of the assumed-role session the authorization cases sign with.
const SESSION_KEY_ID: &str = "ASIAEXAMPLESESSION01";

/// The role that session is assumed from, and the session's own name.
const CALLER_ROLE: &str = "scn-tagger";
const CALLER_SESSION: &str = "scn-session";

/// The name of the inline policy a case puts in force on that role.
const POLICY_NAME: &str = "inline";

/// How long a seeded session lasts: an hour, STS's own default.
const SESSION_SECONDS: i32 = 3_600;

/// The IAM action namespace this service publishes its operations under: its `arnNamespace`
/// and SigV4 signing name
/// (`smithy_query(query="service_info", model_path="services/service-com-amazonaws-supplychain-galaxypublicapigateway/smithy-model/com-amazonaws-supplychain-galaxypublicapigateway.json")`).
const ACTION_PREFIX: &str = "scn";

/// The not-found sentences this service answers a tag call addressing a resource it does
/// not hold with, written out HERE rather than read from the crate: the wording is the
/// requirement, so a drift in the constant the handler answers from fails this suite
/// instead of travelling with it.
const INSTANCE_NOT_FOUND_SENTENCE: &str = "Instance not found.";

/// The namespace half of that family names the namespace the request addressed: its SOURCE
/// is the recorded wire response of a namespace read, whose fixed text is "Namespace " /
/// " not exist" with the name from the request.
fn namespace_not_found_sentence(name: &str) -> String {
    format!("Namespace {name} not exist")
}

/// The dataset half of that family names the dataset AND the namespace it was looked for in.
fn dataset_not_found_sentence(name: &str, namespace: &str) -> String {
    format!("Dataset {name} not exist in namespace {namespace}")
}

/// The sentence the DATA LAKE API refuses a call addressed to an instance that is no
/// instance of the calling account with: the whole sentence is fixed, naming neither the
/// instance nor the account.
const DATA_LAKE_DENIAL_SENTENCE: &str = "Access denied, instance not belong to account";

/// The sentence this service's ARN-addressed TAGGING routes refuse a `resourceArn` naming no
/// resource of an instance of the calling account with, written out HERE rather than
/// read from the crate: its fixed text is "Authorization Failed (Public). The resourceArn "
/// and " does not exist, or does not belong to the account ", with the `resourceArn` exactly
/// as the request's path spelled it and the account the request was served for.
fn resource_authorization_failure_sentence(resource_arn: &str) -> String {
    format!(
        "Authorization Failed (Public). The resourceArn {resource_arn} does not exist, or does \
         not belong to the account {ACCOUNT}"
    )
}

/// This service beside the IAM and STS services on one shared engine, so the policies and
/// the session a case seeds are the ones those services hold.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These cases exercise operation behaviour, not request signing.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router, engine }
    }

    /// Send one request signed with `access_key_id` — what names the principal the request
    /// speaks for — and return its HTTP status and JSON body.
    async fn send_as(
        &self,
        access_key_id: &str,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> (u16, Value) {
        let body_bytes = match &body {
            Some(value) => Bytes::from(serde_json::to_vec(value).expect("serialize request body")),
            None => Bytes::new(),
        };
        let credential = format!(
            "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/{ACTION_PREFIX}/\
             aws4_request, SignedHeaders=host, Signature=00"
        );
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://scn.{REGION}.amazonaws.com{path}"))
            .header("host", format!("scn.{REGION}.amazonaws.com"))
            .header("authorization", credential)
            .header("content-type", "application/json")
            .body(body_bytes)
            .expect("build the request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                panic!(
                    "{method} {path}: body is not JSON ({error}): {}",
                    String::from_utf8_lossy(&bytes)
                )
            })
        };
        (status, parsed)
    }

    /// Send one request as the account's own published credential.
    async fn send(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        self.send_as(ACCOUNT_KEY_ID, method, path, body).await
    }

    /// A live instance of this account, created through `CreateInstance`.
    async fn given_instance(&self, name: &str) -> String {
        let (status, body) = self
            .send("POST", "/api/instance", Some(json!({ "instanceName": name })))
            .await;
        assert_eq!(
            status, 200,
            "CreateInstance expected 200, got {status} with {body}"
        );
        body["instance"]["instanceId"]
            .as_str()
            .unwrap_or_else(|| panic!("CreateInstance carried no instanceId: {body}"))
            .to_string()
    }

    /// A namespace of `instance_id`, created through `CreateDataLakeNamespace`.
    async fn given_namespace(&self, instance_id: &str, name: &str) {
        let (status, body) = self
            .send(
                "PUT",
                &format!("/api/datalake/instance/{instance_id}/namespaces/{name}"),
                Some(json!({})),
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateDataLakeNamespace expected 200, got {status} with {body}"
        );
    }

    /// A dataset of `instance_id`'s `namespace`, created through `CreateDataLakeDataset`.
    async fn given_dataset(&self, instance_id: &str, namespace: &str, name: &str) {
        let (status, body) = self
            .send(
                "PUT",
                &format!(
                    "/api/datalake/instance/{instance_id}/namespaces/{namespace}/datasets/{name}"
                ),
                Some(json!({
                    "schema": {
                        "name": "Shipment",
                        "fields": [{ "name": "id", "type": "STRING", "isRequired": true }],
                    },
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateDataLakeDataset expected 200, got {status} with {body}"
        );
    }

    /// `GetDataLakeDataset` for one dataset of `instance_id`'s `namespace` — the READ of the
    /// very resource a dataset ARN names, so a case can hold the tagging routes' refusal
    /// against the one the dataset's own route answers with.
    async fn get_dataset(&self, instance_id: &str, namespace: &str, name: &str) -> (u16, Value) {
        self.send(
            "GET",
            &format!(
                "/api/datalake/instance/{instance_id}/namespaces/{namespace}/datasets/{name}"
            ),
            None,
        )
        .await
    }

    /// A data-integration flow of `instance_id`, created through
    /// `CreateDataIntegrationFlow` with the smallest pipeline the model admits.
    async fn given_flow(&self, instance_id: &str, name: &str) {
        let (status, body) = self
            .send(
                "PUT",
                &format!(
                    "/api/data-integration/instance/{instance_id}/data-integration-flows/{name}"
                ),
                Some(json!({
                    "sources": [{
                        "sourceType": "S3",
                        "sourceName": "orders",
                        "s3Source": { "bucketName": "supply-landing", "prefix": "orders/" },
                    }],
                    "transformation": { "transformationType": "NONE" },
                    "target": {
                        "targetType": "S3",
                        "s3Target": { "bucketName": "supply-exports", "prefix": "orders/" },
                    },
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateDataIntegrationFlow expected 200, got {status} with {body}"
        );
    }

    /// `TagResource` for `resource_arn`, signed with `access_key_id`.
    async fn tag_as(
        &self,
        access_key_id: &str,
        resource_arn: &str,
        tags: Value,
    ) -> (u16, Value) {
        self.send_as(
            access_key_id,
            "POST",
            &format!("/api/tags/{}", encoded(resource_arn)),
            Some(json!({ "tags": tags })),
        )
        .await
    }

    /// `UntagResource` for `resource_arn`, signed with `access_key_id`.
    ///
    /// `tagKeys` is an `@httpQuery("tagKeys")` list
    /// (`smithy_query(query="operation", operation="UntagResource", model_path="services/service-com-amazonaws-supplychain-galaxypublicapigateway/smithy-model/com-amazonaws-supplychain-galaxypublicapigateway.json")`),
    /// so every key travels as its own `tagKeys=` parameter of the DELETE.
    async fn untag_as(
        &self,
        access_key_id: &str,
        resource_arn: &str,
        tag_keys: &[String],
    ) -> (u16, Value) {
        let query: Vec<String> = tag_keys
            .iter()
            .map(|key| format!("tagKeys={}", query_encoded(key)))
            .collect();
        let mut path = format!("/api/tags/{}", encoded(resource_arn));
        if !query.is_empty() {
            path.push('?');
            path.push_str(&query.join("&"));
        }
        self.send_as(access_key_id, "DELETE", &path, None).await
    }

    /// `ListTagsForResource` for `resource_arn`, signed with `access_key_id`.
    async fn list_tags_as(&self, access_key_id: &str, resource_arn: &str) -> (u16, Value) {
        self.send_as(
            access_key_id,
            "GET",
            &format!("/api/tags/{}", encoded(resource_arn)),
            None,
        )
        .await
    }

    /// The tags `ListTagsForResource` reports for `resource_arn`, asserting the 200.
    async fn tags_of(&self, case: &str, resource_arn: &str) -> BTreeMap<String, String> {
        let (status, body) = self.list_tags_as(ACCOUNT_KEY_ID, resource_arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListTagsForResource expected 200, got {status} with {body}"
        );
        let tags = body
            .get("tags")
            .and_then(Value::as_object)
            .unwrap_or_else(|| panic!("case {case:?}: the answer carries no `tags` map: {body}"));
        tags.iter()
            .map(|(key, value)| {
                (
                    key.clone(),
                    value
                        .as_str()
                        .unwrap_or_else(|| panic!("case {case:?}: a tag value is not a string"))
                        .to_string(),
                )
            })
            .collect()
    }
}

/// An ARN as ONE URI path segment: `{resourceArn}` is a non-greedy `@httpLabel`, so the
/// `:` and `/` of an ARN travel as `%3A` and `%2F` and the whole ARN stays one segment.
fn encoded(arn: &str) -> String {
    arn.replace('%', "%25")
        .replace(':', "%3A")
        .replace('/', "%2F")
}

/// One query-parameter VALUE. `tagKeys` is `@httpQuery`, so a tag key carrying a space or
/// one of the separators a query string gives meaning to (`&`, `=`, `/`, `:`) reaches the
/// server only percent-encoded; the encoding is the maintained `percent-encoding` crate's,
/// over everything outside the alphanumerics, which is what an SDK does to a query value.
fn query_encoded(value: &str) -> String {
    utf8_percent_encode(value, NON_ALPHANUMERIC).to_string()
}

/// The ARN of one instance, as this service mints it.
fn instance_arn(instance_id: &str) -> String {
    format!("arn:aws:{ACTION_PREFIX}:{REGION}:{ACCOUNT}:instance/{instance_id}")
}

/// The error code a refusal envelope carries.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The sentence a refusal envelope carries.
fn error_message(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string()
}

/// The principal ARN an assumed-role session of [`CALLER_ROLE`] speaks for — what an
/// authorization refusal names.
fn session_arn() -> String {
    format!("arn:aws:sts::{ACCOUNT}:assumed-role/{CALLER_ROLE}/{CALLER_SESSION}")
}

/// The ARN the account holds [`CALLER_ROLE`] under.
fn role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{CALLER_ROLE}")
}

/// Record [`CALLER_ROLE`] and the assumed-role session [`SESSION_KEY_ID`] speaks for, as
/// `iam:CreateRole` and `sts:AssumeRole` record them.
fn given_session(engine: &Arc<engine::InMemoryEngine>) {
    let store = iam::service_state(&**engine).expect("the IAM store");
    store.lock().roles.insert(
        iam::name_key(CALLER_ROLE),
        service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role {
            path: "/".to_string(),
            role_name: CALLER_ROLE.to_string(),
            role_id: format!("AROAEXAMPLE{}", CALLER_ROLE.to_uppercase()),
            arn: role_arn(),
            create_date: aws_smithy_types::DateTime::from_secs(0),
            assume_role_policy_document: None,
            description: None,
            max_session_duration: None,
            max_signin_session_duration: None,
            permissions_boundary: None,
            tags: None,
            role_last_used: None,
            source_role_template: None,
        },
    );
    let vend = sts::NewSession {
        role_arn: Some(role_arn()),
        ..sts::NewSession::new(
            sts::Identity {
                user_id: sts::role_id(&role_arn()),
                account: ACCOUNT.to_string(),
                arn: session_arn(),
            },
            sts::SessionKind::AssumedRole,
            SESSION_SECONDS,
        )
    };
    let sts_store = sts::service_state(&**engine).expect("the STS store");
    sts_store
        .lock()
        .insert(vend.into_session(SESSION_KEY_ID, SystemTime::now()))
        .expect("the session is recorded");
}

/// Put `document` in force on [`CALLER_ROLE`] as its inline policy, replacing whatever it
/// carried; `None` takes every policy off it, as `iam:DeleteRolePolicy` does.
fn given_role_policy(engine: &Arc<engine::InMemoryEngine>, document: Option<&Value>) {
    let store = iam::service_state(&**engine).expect("the IAM store");
    let mut store = store.lock();
    store
        .role_inline_policies
        .remove(&iam::name_key(CALLER_ROLE));
    if let Some(document) = document {
        store.role_inline_policies.insert(
            iam::name_key(CALLER_ROLE),
            BTreeMap::from([(
                iam::name_key(POLICY_NAME),
                iam::InlinePolicy {
                    policy_name: POLICY_NAME.to_string(),
                    policy_document: document.to_string(),
                },
            )]),
        );
    }
}

/// A policy allowing `actions` on `resource`.
fn allow(actions: Value, resource: Value) -> Value {
    json!({ "Statement": [{ "Effect": "Allow", "Action": actions, "Resource": resource }] })
}

/// Which of IAM's two refusals a row expects.
#[derive(Debug, Clone, Copy)]
enum Refusal {
    /// The default deny of a request no statement allows.
    DefaultDeny,
    /// The explicit deny of a request a `Deny` statement covers.
    ExplicitDeny,
}

impl Refusal {
    /// The clause IAM closes the refusal with.
    fn reason(self, action: &str) -> String {
        match self {
            Self::DefaultDeny => {
                format!("because no identity-based policy allows the {action} action")
            }
            Self::ExplicitDeny => "with an explicit deny in an identity-based policy".to_string(),
        }
    }
}

/// The sentence IAM refuses a request with: who, which action, on which resource, and
/// which of its two rules refused.
fn not_authorized(principal: &str, action: &str, resource: &str, refusal: Refusal) -> String {
    format!(
        "User: {principal} is not authorized to perform: {action} on resource: {resource} {}",
        refusal.reason(action)
    )
}

/// The documents a row puts in force on the calling role, and which of IAM's refusals the
/// request then meets — `None` for a request a matching `Allow` permits.
fn documents_in_force(action: &str, arn: &str) -> Vec<(&'static str, Option<Value>, Option<Refusal>)> {
    vec![
        ("no policy at all", None, Some(Refusal::DefaultDeny)),
        (
            "an allow of another action of this service, but not this one",
            Some(allow(json!("scn:CreateInstance"), json!("*"))),
            Some(Refusal::DefaultDeny),
        ),
        (
            "an allow of every action of another service",
            Some(allow(json!("s3:*"), json!("*"))),
            Some(Refusal::DefaultDeny),
        ),
        (
            "an allow of this action on ANOTHER resource",
            Some(allow(json!(action), json!(format!("{arn}-not-this-one")))),
            Some(Refusal::DefaultDeny),
        ),
        (
            "an explicit deny of this whole service beside an allow of exactly this action",
            Some(json!({
                "Statement": [
                    { "Effect": "Allow", "Action": action, "Resource": "*" },
                    { "Effect": "Deny", "Action": "scn:*", "Resource": "*" },
                ],
            })),
            Some(Refusal::ExplicitDeny),
        ),
        (
            "an allow of exactly this action on every resource",
            Some(allow(json!(action), json!("*"))),
            None,
        ),
        (
            // IAM compares action names case-insensitively, so the spelling of the allow
            // is not what decides the request.
            "an allow of this action spelled in lower case",
            Some(allow(json!(action.to_lowercase()), json!("*"))),
            None,
        ),
        (
            "an allow of this action on exactly this resource",
            Some(allow(json!(action), json!(arn))),
            None,
        ),
        (
            "an allow of every action of this service",
            Some(allow(json!("scn:*"), json!("*"))),
            None,
        ),
        ("an allow of every action", Some(allow(json!("*"), json!("*"))), None),
    ]
}

/// RULE: the tag write is decided against the calling principal's identity-based policies
/// before anything is written, so a principal no readable document grants
/// `scn:TagResource` to is answered 403 with IAM's own sentence and the resource keeps the
/// tags it had; a principal a matching `Allow` covers is served.
#[tokio::test]
async fn a_tag_write_is_decided_against_the_callers_identity_policies() {
    let action = format!("{ACTION_PREFIX}:TagResource");
    let rows = documents_in_force(&action, "arn:aws:scn:us-east-1:000000000000:instance/x").len();
    for row in 0..rows {
        let emulator = Emulator::new();
        given_session(&emulator.engine);
        let instance_id = emulator.given_instance("tag-authorization").await;
        let arn = instance_arn(&instance_id);

        let mut in_force = documents_in_force(&action, &arn);
        let (case, document, refusal) = in_force.remove(row);
        given_role_policy(&emulator.engine, document.as_ref());

        let (status, body) = emulator
            .tag_as(SESSION_KEY_ID, &arn, json!({ "team": "sim2real" }))
            .await;
        match refusal {
            Some(refusal) => {
                assert_eq!(
                    (status, error_code(&body).as_str()),
                    (403, "AccessDeniedException"),
                    "case {case:?}: expected 403 AccessDeniedException, got {status} with {body}"
                );
                assert_eq!(
                    error_message(&body),
                    not_authorized(&session_arn(), &action, &arn, refusal),
                    "case {case:?}: expected IAM's refusal wording, got {body}"
                );
                assert!(
                    emulator.tags_of(case, &arn).await.is_empty(),
                    "case {case:?}: a refused tag write must persist nothing"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: an authorized caller is served, got {status} with {body}"
                );
                assert_eq!(
                    emulator.tags_of(case, &arn).await,
                    BTreeMap::from([("team".to_string(), "sim2real".to_string())]),
                    "case {case:?}: an authorized tag write must persist"
                );
            }
        }
    }
}

/// RULE: the same gate decides the tag READ, under that operation's own action name — so a
/// principal allowed to write tags but not to read them is still refused the read, and is
/// told nothing about the resource.
#[tokio::test]
async fn a_tag_read_is_decided_under_its_own_action_name() {
    let emulator = Emulator::new();
    given_session(&emulator.engine);
    let instance_id = emulator.given_instance("tag-read-authorization").await;
    let arn = instance_arn(&instance_id);
    let read_action = format!("{ACTION_PREFIX}:ListTagsForResource");

    // Rows differ in WHICH action the one document in force allows.
    for (case, allowed, refused) in [
        ("an allow of the write alone", "scn:TagResource", true),
        ("an allow of the read alone", "scn:ListTagsForResource", false),
        ("an allow of every action of this service", "scn:*", false),
    ] {
        given_role_policy(&emulator.engine, Some(&allow(json!(allowed), json!("*"))));
        let (status, body) = emulator.list_tags_as(SESSION_KEY_ID, &arn).await;
        if refused {
            assert_eq!(
                (status, error_code(&body).as_str()),
                (403, "AccessDeniedException"),
                "case {case:?}: expected 403 AccessDeniedException, got {status} with {body}"
            );
            assert_eq!(
                error_message(&body),
                not_authorized(&session_arn(), &read_action, &arn, Refusal::DefaultDeny),
                "case {case:?}: expected IAM's refusal wording, got {body}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: an authorized read is served, got {status} with {body}"
            );
        }
    }
}

/// RULE: a tag write persists onto the stored record of the resource the ARN names —
/// whatever kind of resource it is — adding or replacing exactly the keys it carried and
/// leaving the others alone, and a later read reports what was written.
#[tokio::test]
async fn tags_persist_on_every_kind_of_resource_an_arn_names() {
    let emulator = Emulator::new();
    let instance_id = emulator.given_instance("tag-round-trip").await;
    emulator.given_namespace(&instance_id, "orders").await;
    emulator
        .given_dataset(&instance_id, "default", "shipments")
        .await;
    emulator.given_flow(&instance_id, "orders-flow").await;

    // Rows: one per kind of resource an `AscResourceArn` of this service names, as the
    // helpers that mint them spell the resource portion.
    let rows = [
        ("the instance itself", instance_arn(&instance_id)),
        (
            "a data lake namespace",
            format!("{}/namespaces/orders", instance_arn(&instance_id)),
        ),
        (
            "a data lake dataset",
            format!(
                "{}/namespaces/default/datasets/shipments",
                instance_arn(&instance_id)
            ),
        ),
        (
            "a data integration flow",
            format!(
                "{}/data-integration-flows/orders-flow",
                instance_arn(&instance_id)
            ),
        ),
    ];

    for (case, arn) in rows {
        assert!(
            emulator.tags_of(case, &arn).await.is_empty(),
            "case {case:?}: a resource created with no tags must report none"
        );

        let (status, body) = emulator
            .tag_as(
                ACCOUNT_KEY_ID,
                &arn,
                json!({ "team": "sim2real", "tier": "dev" }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: TagResource expected 200, got {status} with {body}"
        );
        assert_eq!(
            emulator.tags_of(case, &arn).await,
            BTreeMap::from([
                ("team".to_string(), "sim2real".to_string()),
                ("tier".to_string(), "dev".to_string()),
            ]),
            "case {case:?}: the read must report what the write persisted"
        );

        // A second write replaces the value of the key it names and adds the new one; the
        // key it does not name keeps the value it had.
        let (status, body) = emulator
            .tag_as(
                ACCOUNT_KEY_ID,
                &arn,
                json!({ "tier": "prod", "owner": "supply" }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the second TagResource expected 200, got {status} with {body}"
        );
        assert_eq!(
            emulator.tags_of(case, &arn).await,
            BTreeMap::from([
                ("team".to_string(), "sim2real".to_string()),
                ("tier".to_string(), "prod".to_string()),
                ("owner".to_string(), "supply".to_string()),
            ]),
            "case {case:?}: a write must merge into the tags the resource already carried"
        );

        // An empty tag map changes nothing: it names no key to add or replace.
        let (status, body) = emulator.tag_as(ACCOUNT_KEY_ID, &arn, json!({})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: an empty TagResource expected 200, got {status} with {body}"
        );
        assert_eq!(
            emulator.tags_of(case, &arn).await.len(),
            3,
            "case {case:?}: an empty write must leave every stored tag alone"
        );
    }

    // Each resource was tagged independently: no write reached another resource's record.
    let namespace_arn = format!("{}/namespaces/orders", instance_arn(&instance_id));
    let (status, body) = emulator
        .tag_as(ACCOUNT_KEY_ID, &namespace_arn, json!({ "only": "here" }))
        .await;
    assert_eq!(
        status, 200,
        "case \"independence\": TagResource expected 200, got {status} with {body}"
    );
    assert!(
        !emulator
            .tags_of("independence", &instance_arn(&instance_id))
            .await
            .contains_key("only"),
        "case \"independence\": a namespace's tag must not appear on the instance"
    );
}

/// RULE: a well-formed `AscResourceArn` is answered about the instance it names first: one
/// naming a resource of an instance this account HOLDS that the store does not hold is a
/// `ResourceNotFoundException` (404) — for the write and the read alike — while one naming
/// no resource of an instance of this account at all is the `AccessDeniedException` (403)
/// the ARN-addressed routes state about the `resourceArn`. Nothing is stored against either.
#[tokio::test]
async fn an_arn_naming_no_stored_resource_is_a_not_found() {
    let emulator = Emulator::new();
    let instance_id = emulator.given_instance("tag-not-found").await;
    let absent_instance = "00000000-0000-4000-8000-000000000000";

    // Rows differ along WHICH part of the ARN names nothing: the instance, the namespace
    // under a live instance, the dataset under a namespace it has, and an ARN of another
    // account. A resource of a live instance carries the sentence this service answers a
    // read of THAT resource with; an ARN of no instance of this account carries the denial.
    let absent_instance_arn = instance_arn(absent_instance);
    let other_account_arn =
        format!("arn:aws:{ACTION_PREFIX}:{REGION}:123456789012:instance/{instance_id}");
    let rows: Vec<(&str, String, u16, &'static str, String)> = vec![
        (
            "an instance no store holds",
            absent_instance_arn.clone(),
            403,
            "AccessDeniedException",
            resource_authorization_failure_sentence(&absent_instance_arn),
        ),
        (
            "a namespace that was never created",
            format!("{}/namespaces/never_created", instance_arn(&instance_id)),
            404,
            "ResourceNotFoundException",
            namespace_not_found_sentence("never_created"),
        ),
        (
            "a dataset that was never created",
            format!(
                "{}/namespaces/default/datasets/never_created",
                instance_arn(&instance_id)
            ),
            404,
            "ResourceNotFoundException",
            "Dataset never_created not exist in namespace default".to_string(),
        ),
        (
            "a flow that was never created",
            format!(
                "{}/data-integration-flows/never-created",
                instance_arn(&instance_id)
            ),
            404,
            "ResourceNotFoundException",
            format!("Flow never-created does not exist in instance {instance_id}"),
        ),
        (
            "an instance ARN of another account",
            other_account_arn.clone(),
            403,
            "AccessDeniedException",
            resource_authorization_failure_sentence(&other_account_arn),
        ),
    ];

    for (case, arn, expected_status, expected_code, sentence) in rows {
        for (what, status, body) in [
            (
                "TagResource",
                emulator
                    .tag_as(ACCOUNT_KEY_ID, &arn, json!({ "team": "sim2real" }))
                    .await,
            ),
            (
                "ListTagsForResource",
                emulator.list_tags_as(ACCOUNT_KEY_ID, &arn).await,
            ),
            (
                "UntagResource",
                emulator
                    .untag_as(ACCOUNT_KEY_ID, &arn, &["team".to_string()])
                    .await,
            ),
        ]
        .map(|(what, (status, body))| (what, status, body))
        {
            assert_eq!(
                (status, error_code(&body).as_str()),
                (expected_status, expected_code),
                "case {case:?}: {what} expected {expected_status} {expected_code}, got {status} \
                 with {body}"
            );
            assert_eq!(
                error_message(&body),
                sentence,
                "case {case:?}: {what} must carry this service's sentence for that answer, got \
                 {body}"
            );
        }
    }

    // The live instance is untouched by every refused call above.
    assert!(
        emulator
            .tags_of("the live instance", &instance_arn(&instance_id))
            .await
            .is_empty(),
        "case \"the live instance\": a refused tag call must persist nothing"
    );
}

/// RULE: a resource ARN is resolved the way a request addressed to that resource is, so one
/// naming a resource INSIDE a namespace the instance's data lake does not hold is refused
/// `ResourceNotFoundException` (404) with the single sentence every operation addressed to
/// that namespace answers — "Namespace <name> not exist" — and the resource family's own
/// not-found is reserved for a resource missing inside a namespace the data lake HOLDS. A
/// tagging call and the read of the very same resource therefore report ONE not-found, not
/// two.
#[tokio::test]
async fn a_resource_inside_an_absent_namespace_is_refused_about_the_namespace() {
    let emulator = Emulator::new();
    let instance_id = emulator.given_instance("tag-absent-namespace").await;
    // One namespace this data lake DOES hold, carrying one dataset: the rows below differ in
    // whether the namespace the ARN names is held, so one that is held must stay served.
    emulator.given_namespace(&instance_id, "orders").await;
    emulator.given_dataset(&instance_id, "orders", "lines").await;

    // Namespace names spanning the modelled `DataLakeNamespaceName` shape — `@length` 1..50
    // and `@pattern ^[a-z0-9_]+$`
    // (`smithy_query(query="shape", shape="DataLakeNamespaceName", model_path="services/service-com-amazonaws-supplychain-galaxypublicapigateway/smithy-model/com-amazonaws-supplychain-galaxypublicapigateway.json")`)
    // — none of which this data lake holds: a single character, a word, digits and
    // underscores, and the 50-character upper bound.
    let absent_namespaces: Vec<(&str, String)> = vec![
        ("single character", "n".to_string()),
        ("a word nobody created", "shipments".to_string()),
        ("digits and underscores", "zone_42_raw".to_string()),
        (
            "name at the modelled 50-character maximum",
            format!("z{}", "_9".repeat(24) + "0"),
        ),
    ];
    // Dataset names spanning `DataLakeDatasetName` (`@length` 1..75, `^[a-z0-9_]+$`): which
    // dataset the ARN names inside the namespace never changes this refusal.
    let dataset_names: Vec<(&str, String)> = vec![
        ("single character", "d".to_string()),
        ("underscored name", "order_line_items_2024".to_string()),
        (
            "name at the modelled 75-character maximum",
            format!("d{}", "_9".repeat(37)),
        ),
    ];

    for (namespace_case, namespace) in &absent_namespaces {
        let expected = namespace_not_found_sentence(namespace);
        for (dataset_case, dataset) in &dataset_names {
            let case = format!("namespace {namespace_case:?} / dataset {dataset_case:?}");
            let arn = format!(
                "{}/namespaces/{namespace}/datasets/{dataset}",
                instance_arn(&instance_id)
            );

            // What the READ of that very dataset answers: the sentence every tagging route
            // below has to report for the same condition.
            let (status, body) = emulator.get_dataset(&instance_id, namespace, dataset).await;
            assert_eq!(
                (status, error_message(&body)),
                (404, expected.clone()),
                "case {case:?}: GetDataLakeDataset must name the absent namespace, got \
                 {status} with {body}"
            );

            for (what, status, body) in [
                (
                    "TagResource",
                    emulator
                        .tag_as(ACCOUNT_KEY_ID, &arn, json!({ "team": "sim2real" }))
                        .await,
                ),
                (
                    "ListTagsForResource",
                    emulator.list_tags_as(ACCOUNT_KEY_ID, &arn).await,
                ),
                (
                    "UntagResource",
                    emulator
                        .untag_as(ACCOUNT_KEY_ID, &arn, &["team".to_string()])
                        .await,
                ),
            ]
            .map(|(what, (status, body))| (what, status, body))
            {
                assert_eq!(
                    (status, error_code(&body).as_str()),
                    (404, "ResourceNotFoundException"),
                    "case {case:?}: {what} expected 404 ResourceNotFoundException, got \
                     {status} with {body}"
                );
                assert_eq!(
                    error_message(&body),
                    expected,
                    "case {case:?}: {what} must report the one sentence the read of the same \
                     resource does, got {body}"
                );
            }
        }
    }

    // The other side of the rule: inside a namespace this data lake HOLDS, the dataset
    // family's own sentence is what an absent dataset is refused with — by the read and by
    // every tagging route alike — and a dataset the lake holds is still served.
    for (case, dataset, expected) in [
        (
            "a dataset missing from a namespace the lake holds",
            "never_created",
            Some(dataset_not_found_sentence("never_created", "orders")),
        ),
        ("a dataset the lake holds", "lines", None),
    ] {
        let arn = format!(
            "{}/namespaces/orders/datasets/{dataset}",
            instance_arn(&instance_id)
        );
        let (status, body) = emulator.get_dataset(&instance_id, "orders", dataset).await;
        match &expected {
            Some(sentence) => assert_eq!(
                (status, error_message(&body)),
                (404, sentence.clone()),
                "case {case:?}: GetDataLakeDataset must name the dataset, got {status} with \
                 {body}"
            ),
            None => assert_eq!(
                status, 200,
                "case {case:?}: GetDataLakeDataset must serve the stored dataset, got \
                 {status} with {body}"
            ),
        }
        let (status, body) = emulator
            .tag_as(ACCOUNT_KEY_ID, &arn, json!({ "team": "sim2real" }))
            .await;
        match &expected {
            Some(sentence) => {
                assert_eq!(
                    (status, error_code(&body).as_str()),
                    (404, "ResourceNotFoundException"),
                    "case {case:?}: TagResource expected 404 ResourceNotFoundException, got \
                     {status} with {body}"
                );
                assert_eq!(
                    error_message(&body),
                    *sentence,
                    "case {case:?}: TagResource must report the dataset's own not-found, got \
                     {body}"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: TagResource must write onto the stored dataset, got \
                     {status} with {body}"
                );
                assert_eq!(
                    emulator.tags_of(case, &arn).await,
                    BTreeMap::from([("team".to_string(), "sim2real".to_string())]),
                    "case {case:?}: the read must report what the write persisted"
                );
            }
        }
    }
}

/// The tags a removal starts from.
///
/// The keys differ in FORM — plain, carrying the separators a query string gives meaning
/// to, spaced, and at each published bound of `TagKey`'s length (`min: 1, max: 128`, from
/// `smithy_query(query="shape", shape="TagKey", model_path="services/service-com-amazonaws-supplychain-galaxypublicapigateway/smithy-model/com-amazonaws-supplychain-galaxypublicapigateway.json")`) —
/// because the keys to remove travel in the query string while the keys to write travel in
/// the body, and the removal is BY KEY.
fn seeded_tags() -> BTreeMap<String, String> {
    BTreeMap::from([
        ("team".to_string(), "sim2real".to_string()),
        ("tier".to_string(), "dev".to_string()),
        ("cost:center/sub&unit".to_string(), "17".to_string()),
        ("owner name".to_string(), "supply chain".to_string()),
        ("k".to_string(), String::new()),
        ("K".repeat(128), "the longest key the model admits".to_string()),
    ])
}

/// RULE: a tag removal takes off the stored record of the resource the ARN names exactly
/// the keys it NAMES, whatever their values were, and leaves every other tag of that
/// resource alone; a key the resource does not carry takes nothing off and is still a
/// success, so the operation can be replayed.
#[tokio::test]
async fn a_tag_removal_takes_off_only_the_keys_it_names() {
    let emulator = Emulator::new();
    let instance_id = emulator.given_instance("untag-round-trip").await;
    emulator.given_namespace(&instance_id, "orders").await;
    emulator
        .given_dataset(&instance_id, "default", "shipments")
        .await;
    emulator.given_flow(&instance_id, "orders-flow").await;

    // One per kind of resource an `AscResourceArn` of this service names.
    let resources = [
        ("the instance itself", instance_arn(&instance_id)),
        (
            "a data lake namespace",
            format!("{}/namespaces/orders", instance_arn(&instance_id)),
        ),
        (
            "a data lake dataset",
            format!(
                "{}/namespaces/default/datasets/shipments",
                instance_arn(&instance_id)
            ),
        ),
        (
            "a data integration flow",
            format!(
                "{}/data-integration-flows/orders-flow",
                instance_arn(&instance_id)
            ),
        ),
    ];

    for (resource, arn) in resources {
        let seeded = seeded_tags();
        let (status, body) = emulator
            .tag_as(ACCOUNT_KEY_ID, &arn, json!(seeded.clone()))
            .await;
        assert_eq!(
            status, 200,
            "case {resource:?}: TagResource expected 200, got {status} with {body}"
        );

        // Rows differ along WHICH keys one removal names, and how many: one of several, a
        // key the resource never carried, the same key twice, keys whose form the query
        // string must escape, the keys at the length bounds, and every key that is left —
        // applied in order to the same resource, so each row also asserts what the rows
        // before it left behind.
        let rows: Vec<(&str, Vec<String>)> = vec![
            ("one key of several", vec!["tier".to_string()]),
            (
                "a key the resource does not carry",
                vec!["never-written".to_string()],
            ),
            (
                "the same key named twice",
                vec!["team".to_string(), "team".to_string()],
            ),
            (
                "keys whose form the query string must escape",
                vec![
                    "cost:center/sub&unit".to_string(),
                    "owner name".to_string(),
                ],
            ),
            (
                "the shortest and the longest key the model admits",
                vec!["k".to_string(), "K".repeat(128)],
            ),
            (
                "every key, when the resource carries none",
                seeded.keys().cloned().collect(),
            ),
        ];

        let mut expected = seeded.clone();
        for (row, keys) in rows {
            let case = format!("{resource}, {row}");
            let (status, body) = emulator.untag_as(ACCOUNT_KEY_ID, &arn, &keys).await;
            assert_eq!(
                status, 200,
                "case {case:?}: UntagResource expected 200, got {status} with {body}"
            );
            for key in &keys {
                expected.remove(key);
            }
            let reported = emulator.tags_of(&case, &arn).await;
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the tags the removal did not name, got {reported:?}"
            );
        }
    }

    // A removal reaches only the resource its ARN names: the same key on another resource
    // of the same instance survives it.
    let namespace_arn = format!("{}/namespaces/orders", instance_arn(&instance_id));
    for arn in [&instance_arn(&instance_id), &namespace_arn] {
        let (status, body) = emulator
            .tag_as(ACCOUNT_KEY_ID, arn, json!({ "shared": "both" }))
            .await;
        assert_eq!(
            status, 200,
            "case \"independence\": TagResource expected 200, got {status} with {body}"
        );
    }
    let (status, body) = emulator
        .untag_as(ACCOUNT_KEY_ID, &namespace_arn, &["shared".to_string()])
        .await;
    assert_eq!(
        status, 200,
        "case \"independence\": UntagResource expected 200, got {status} with {body}"
    );
    assert_eq!(
        emulator
            .tags_of("independence", &instance_arn(&instance_id))
            .await,
        BTreeMap::from([("shared".to_string(), "both".to_string())]),
        "case \"independence\": a namespace's removal must not reach the instance's tags"
    );
    assert!(
        emulator
            .tags_of("independence", &namespace_arn)
            .await
            .is_empty(),
        "case \"independence\": the namespace's own key must be gone"
    );

    // A key one character past `TagKey`'s published maximum is outside what the model
    // admits, so the request is refused (400 `ValidationException`) and no tag is reached.
    let case = "a key one past the longest the model admits";
    let instance = instance_arn(&instance_id);
    let (status, body) = emulator
        .untag_as(ACCOUNT_KEY_ID, &instance, &["K".repeat(129)])
        .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "case {case:?}: expected 400 ValidationException, got {status} with {body}"
    );
    assert_eq!(
        emulator.tags_of(case, &instance).await,
        BTreeMap::from([("shared".to_string(), "both".to_string())]),
        "case {case:?}: a refused removal must take nothing off"
    );
}

/// RULE: the tag removal is decided against the calling principal's identity-based policies
/// under its OWN action name before anything is removed, so a principal no readable
/// document grants `scn:UntagResource` to is answered 403 with IAM's own sentence and the
/// resource keeps every tag it carried; a principal a matching `Allow` covers is served.
#[tokio::test]
async fn a_tag_removal_is_decided_against_the_callers_identity_policies() {
    let action = format!("{ACTION_PREFIX}:UntagResource");
    let rows = documents_in_force(&action, "arn:aws:scn:us-east-1:000000000000:instance/x").len();
    for row in 0..rows {
        let emulator = Emulator::new();
        given_session(&emulator.engine);
        let instance_id = emulator.given_instance("untag-authorization").await;
        let arn = instance_arn(&instance_id);
        let (status, body) = emulator
            .tag_as(ACCOUNT_KEY_ID, &arn, json!({ "team": "sim2real" }))
            .await;
        assert_eq!(
            status, 200,
            "row {row}: TagResource expected 200, got {status} with {body}"
        );

        let mut in_force = documents_in_force(&action, &arn);
        let (case, document, refusal) = in_force.remove(row);
        given_role_policy(&emulator.engine, document.as_ref());

        let (status, body) = emulator
            .untag_as(SESSION_KEY_ID, &arn, &["team".to_string()])
            .await;
        match refusal {
            Some(refusal) => {
                assert_eq!(
                    (status, error_code(&body).as_str()),
                    (403, "AccessDeniedException"),
                    "case {case:?}: expected 403 AccessDeniedException, got {status} with {body}"
                );
                assert_eq!(
                    error_message(&body),
                    not_authorized(&session_arn(), &action, &arn, refusal),
                    "case {case:?}: expected IAM's refusal wording, got {body}"
                );
                assert_eq!(
                    emulator.tags_of(case, &arn).await,
                    BTreeMap::from([("team".to_string(), "sim2real".to_string())]),
                    "case {case:?}: a refused removal must take nothing off"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: an authorized caller is served, got {status} with {body}"
                );
                assert!(
                    emulator.tags_of(case, &arn).await.is_empty(),
                    "case {case:?}: an authorized removal must persist"
                );
            }
        }
    }
}

/// What one call is expected to answer: the status, the modelled error code and the sentence.
struct Answer {
    status: u16,
    code: &'static str,
    sentence: String,
}

/// RULE: a tagging call is answered about the instance its `resourceArn` names FIRST — a
/// `resourceArn` that names no resource of an instance of the calling account is
/// `AccessDeniedException` (403) carrying the authorization-failure sentence for that
/// `resourceArn`, before anything is looked up — and because the ARN is the whole address of
/// such a call, that covers the instance ARN itself as well as an ARN naming a resource
/// within an instance. Existence is reported only INSIDE an instance this account holds:
/// there the tagging call and a read of the very same resource report ONE not-found.
///
/// Rows differ along which resource the ARN names (the instance itself, a namespace, a
/// dataset), which name it gives it (one the live instance holds, one nothing ever held),
/// which ARN form the modelled pattern admits carries it (the full `arn:aws:scn:<region>:
/// <account>:instance/<id>…` and the account-less `arn:aws:scn/<id>…`), and whether the
/// instance it names is one this account holds — which is what decides whether the answer is
/// the denial or the resource's own not-found.
#[tokio::test]
async fn an_arn_inside_an_instance_the_account_does_not_hold_is_the_instance_refusal() {
    let emulator = Emulator::new();
    let live = emulator.given_instance("tag-instance-authorization").await;
    emulator.given_namespace(&live, "orders").await;

    // Two values of the modelled `UUID` form that name no instance of this account, so the
    // refusal is about the instance and not about the shape of the id.
    let absent = "00000000-0000-4000-8000-000000000000";
    let also_absent = "ffffffff-ffff-4fff-bfff-ffffffffffff";

    /// The denial every tagging call addressed to an ARN of no instance of this account
    /// answers, which names the `resourceArn` exactly as the request's path spelled it.
    fn denied(resource_arn: &str) -> Answer {
        Answer {
            status: 403,
            code: "AccessDeniedException",
            sentence: resource_authorization_failure_sentence(resource_arn),
        }
    }

    /// A not-found answer carrying `sentence`.
    fn absent_resource(sentence: String) -> Answer {
        Answer {
            status: 404,
            code: "ResourceNotFoundException",
            sentence,
        }
    }

    /// The data lake's own denial, which is what a READ addressed to an instance this
    /// account does not hold answers.
    fn data_lake_denied() -> Answer {
        Answer {
            status: 403,
            code: "AccessDeniedException",
            sentence: DATA_LAKE_DENIAL_SENTENCE.to_string(),
        }
    }

    // (case, the ARN a tagging call addresses, the URI a READ of that same resource takes,
    //  what the tagging calls answer, what that read answers)
    let namespace_of_absent = format!("{}/namespaces/orders", instance_arn(absent));
    let never_created_of_absent = format!("{}/namespaces/never_created", instance_arn(absent));
    let dataset_of_absent = format!(
        "{}/namespaces/default/datasets/shipments",
        instance_arn(also_absent)
    );
    let account_less_of_absent = format!("arn:aws:{ACTION_PREFIX}/{absent}/namespaces/orders");
    let absent_instance_itself = instance_arn(absent);
    let rows: Vec<(&str, String, String, Answer, Answer)> = vec![
        (
            "a namespace of an instance no store holds",
            namespace_of_absent.clone(),
            format!("/api/datalake/instance/{absent}/namespaces/orders"),
            denied(&namespace_of_absent),
            data_lake_denied(),
        ),
        (
            "a namespace nothing ever held, of an instance no store holds",
            never_created_of_absent.clone(),
            format!("/api/datalake/instance/{absent}/namespaces/never_created"),
            denied(&never_created_of_absent),
            data_lake_denied(),
        ),
        (
            "a dataset of an instance no store holds",
            dataset_of_absent.clone(),
            format!("/api/datalake/instance/{also_absent}/namespaces/default/datasets/shipments"),
            denied(&dataset_of_absent),
            data_lake_denied(),
        ),
        (
            "a namespace of an absent instance, in the account-less ARN form",
            account_less_of_absent.clone(),
            format!("/api/datalake/instance/{absent}/namespaces/orders"),
            // The sentence echoes the ARN the REQUEST carried, so the account-less form is
            // the form it names.
            denied(&account_less_of_absent),
            data_lake_denied(),
        ),
        (
            // The instance IS the resource the tagging call addresses, and it is no instance
            // of this account: the tagging routes answer the denial, while the instance's own
            // route reports its not-found.
            "the absent instance itself, which IS the resource addressed",
            absent_instance_itself.clone(),
            format!("/api/instance/{absent}"),
            denied(&absent_instance_itself),
            absent_resource(INSTANCE_NOT_FOUND_SENTENCE.to_string()),
        ),
        (
            "a namespace the live instance does not hold",
            format!("{}/namespaces/never_created", instance_arn(&live)),
            format!("/api/datalake/instance/{live}/namespaces/never_created"),
            absent_resource(namespace_not_found_sentence("never_created")),
            absent_resource(namespace_not_found_sentence("never_created")),
        ),
        (
            "a dataset the live instance does not hold",
            format!(
                "{}/namespaces/default/datasets/never_created",
                instance_arn(&live)
            ),
            format!("/api/datalake/instance/{live}/namespaces/default/datasets/never_created"),
            absent_resource(dataset_not_found_sentence("never_created", "default")),
            absent_resource(dataset_not_found_sentence("never_created", "default")),
        ),
    ];

    for (case, arn, read_path, tagged, read) in rows {
        for (what, actual_status, body) in [
            (
                "TagResource",
                emulator
                    .tag_as(ACCOUNT_KEY_ID, &arn, json!({ "team": "sim2real" }))
                    .await,
            ),
            (
                "ListTagsForResource",
                emulator.list_tags_as(ACCOUNT_KEY_ID, &arn).await,
            ),
            (
                "UntagResource",
                emulator
                    .untag_as(ACCOUNT_KEY_ID, &arn, &["team".to_string()])
                    .await,
            ),
        ]
        .map(|(what, (actual_status, body))| (what, actual_status, body))
        {
            assert_eq!(
                (actual_status, error_code(&body).as_str()),
                (tagged.status, tagged.code),
                "case {case:?}: {what} expected {} {}, got {actual_status} with {body}",
                tagged.status,
                tagged.code
            );
            assert_eq!(
                error_message(&body),
                tagged.sentence,
                "case {case:?}: {what} must carry the sentence the ARN-addressed routes \
                 state, got {body}"
            );
        }

        // The READ of the same resource: inside an instance this account holds it is the
        // same not-found, and for an instance it does not hold it is that route's own
        // refusal about the instance.
        let (read_status, read_body) = emulator.send("GET", &read_path, None).await;
        assert_eq!(
            (read_status, error_code(&read_body).as_str(), error_message(&read_body)),
            (read.status, read.code, read.sentence.clone()),
            "case {case:?}: the read of the same resource must answer {} {} {:?}, got \
             {read_status} with {read_body}",
            read.status,
            read.code,
            read.sentence
        );
    }

    // Every refused call above left the live instance's own records alone.
    assert!(
        emulator
            .tags_of("the live instance", &instance_arn(&live))
            .await
            .is_empty(),
        "case \"the live instance\": a refused tag call must persist nothing"
    );
    assert!(
        emulator
            .tags_of(
                "the live namespace",
                &format!("{}/namespaces/orders", instance_arn(&live))
            )
            .await
            .is_empty(),
        "case \"the live namespace\": a refused tag call must persist nothing"
    );
}
