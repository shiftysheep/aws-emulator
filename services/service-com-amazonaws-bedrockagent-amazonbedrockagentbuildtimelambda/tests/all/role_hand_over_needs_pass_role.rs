// SPDX-License-Identifier: CC0-1.0

//! The `iam:PassRole` decision a request that HANDS THIS SERVICE a role is settled by, end to
//! end over HTTP.
//!
//! RULE: a request that supplies an IAM role this service will then act as performs the IAM
//! action `iam:PassRole` on that ROLE — which AWS keeps separate from the permission to make
//! the call itself — so a caller whose identity-based documents allow the operation but do
//! not allow `iam:PassRole` for the role its request names is refused `AccessDeniedException`
//! (HTTP 403) in IAM's own sentence, and NOTHING of the request is stored; the identical call
//! is served once a readable document grants that pass.
//!
//! The rows span what the rule generalises over:
//!
//! * [`handing_over_a_knowledge_base_role_needs_the_callers_pass_role`] varies what the
//!   caller's own documents say about the pass — nothing at all, every resource, exactly the
//!   role handed over, this account's roles by a wildcard, every IAM action on that role,
//!   another role only, a pass scoped by the condition key AWS publishes for this action (to
//!   this service, and to another), and a wildcard allow an explicit deny sits over;
//! * [`every_operation_that_hands_this_service_a_role_needs_pass_role_on_it`] varies the
//!   OPERATION that hands the role over — the two knowledge-base writes and the two flow
//!   writes, which are every implemented operation of this service whose input carries a role
//!   ARN — and asserts each is refused without the grant and served with it.
//!
//! Three crates have to agree for the decision to hold, so all three are mounted on one
//! engine: IAM holds the caller's role and its documents, the token service mints the session
//! credential and names the principal it speaks for, and this service takes the decision.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request of this suite is signed for.
const REGION: &str = "us-east-1";

/// The account this emulator serves, which every ARN it mints carries.
const ACCOUNT: &str = ::engine::EMULATOR_ACCOUNT_ID;

/// The long-term key every emulator publishes: the account's own credential, which the setup
/// calls are made as.
const ACCOUNT_KEY: &str = "AKIDEXAMPLE";

/// The session name every caller of this suite assumes its role under.
const SESSION: &str = "pass-role-probe";

/// The IAM action a caller performs by handing a service a role ("Granting a user permissions
/// to pass a role to an AWS service", IAM User Guide).
const PASS_ROLE_ACTION: &str = "iam:PassRole";

/// The embedding model the knowledge-base rows name: a published model whose output modality
/// is an embedding, so no row is refused on the model.
const EMBEDDING_MODEL: &str =
    "arn:aws:bedrock:us-east-1::foundation-model/amazon.titan-embed-text-v2:0";

/// One HTTP answer from the emulator, parsed.
#[derive(Debug)]
struct Answer {
    status: u16,
    /// The restJson1 error shape name, from `x-amzn-errortype` or the body's `__type`.
    error_type: Option<String>,
    body: Value,
}

impl Answer {
    fn member(&self, path: &[&str]) -> &Value {
        let mut at = &self.body;
        for key in path {
            at = &at[*key];
        }
        at
    }

    fn text(&self, path: &[&str]) -> String {
        self.member(path).as_str().unwrap_or_default().to_string()
    }
}

/// This service, IAM and the token service on ONE engine — the shape `core/router/src/lib.rs`
/// mounts them in.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The signature is never checked here: the credential scope is what routes a request
        // and the access key id is what names the caller.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_bedrockagent_amazonbedrockagentbuildtimelambda::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
                engine,
            ),
        );
        Self { router }
    }

    /// One restJson1 call to this service, signed as `access_key_id`.
    async fn call(
        &self,
        access_key_id: &str,
        method: &str,
        uri: &str,
        body: Option<Value>,
    ) -> Answer {
        let bytes = body
            .map(|value| Bytes::from(serde_json::to_vec(&value).expect("serialize request body")))
            .unwrap_or_default();
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", format!("bedrock-agent.{REGION}.amazonaws.com"))
            .header("authorization", authorization(access_key_id, "bedrock"))
            .header("content-type", "application/json")
            .body(bytes)
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let header_error = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(ToString::to_string);
        let raw = response.into_body();
        let body: Value = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or_else(|error| {
                panic!(
                    "{method} {uri} -> {status} body is not JSON ({error}): {}",
                    String::from_utf8_lossy(&raw)
                )
            })
        };
        let error_type = header_error.or_else(|| {
            body.get("__type")
                .and_then(Value::as_str)
                .map(ToString::to_string)
        });
        Answer {
            status,
            error_type,
            body,
        }
    }

    /// One awsQuery call of `service`, made as the account's own credential.
    async fn query(
        &self,
        service: &str,
        version: &str,
        action: &str,
        members: &[(&str, &str)],
    ) -> (u16, String) {
        let mut body = format!("Action={action}&Version={version}");
        for (name, value) in members {
            body.push('&');
            body.push_str(&form_encode(name));
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("{service}.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-www-form-urlencoded")
            .header("authorization", authorization(ACCOUNT_KEY, service))
            .body(Bytes::from(body))
            .expect("build the awsQuery request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        (
            status,
            String::from_utf8_lossy(&response.into_body()).to_string(),
        )
    }

    /// Create an IAM role carrying `trust` as its assume-role policy, answering the ARN IAM
    /// persisted.
    async fn given_role(&self, name: &str, trust: &str) -> String {
        let (status, created) = self
            .query(
                "iam",
                "2010-05-08",
                "CreateRole",
                &[("RoleName", name), ("AssumeRolePolicyDocument", trust)],
            )
            .await;
        assert_eq!(
            status, 200,
            "setup CreateRole({name}): expected 200, got {status} {created}"
        );
        let arn = xml_text(&created, "Arn");
        assert!(
            !arn.is_empty(),
            "setup CreateRole({name}): expected an ARN, got {created}"
        );
        arn
    }

    /// A CALLER: an IAM role carrying `document` as its inline policy, assumed through the
    /// token service. Answers the access key id of the session and the principal ARN that
    /// session speaks for, which is what a refusal names.
    async fn given_caller(&self, name: &str, document: &Value) -> (String, String) {
        self.given_role(name, &caller_trust()).await;
        let (status, embedded) = self
            .query(
                "iam",
                "2010-05-08",
                "PutRolePolicy",
                &[
                    ("RoleName", name),
                    ("PolicyName", "pass-role-probe-grants"),
                    ("PolicyDocument", &document.to_string()),
                ],
            )
            .await;
        assert_eq!(
            status, 200,
            "setup PutRolePolicy({name}): expected 200, got {status} {embedded}"
        );
        let (status, assumed) = self
            .query(
                "sts",
                "2011-06-15",
                "AssumeRole",
                &[
                    ("RoleArn", &format!("arn:aws:iam::{ACCOUNT}:role/{name}")),
                    ("RoleSessionName", SESSION),
                ],
            )
            .await;
        assert_eq!(
            status, 200,
            "setup AssumeRole({name}): expected 200, got {status} {assumed}"
        );
        let access_key_id = xml_text(&assumed, "AccessKeyId");
        let principal = xml_text(&assumed, "Arn");
        assert!(
            !access_key_id.is_empty() && !principal.is_empty(),
            "setup AssumeRole({name}): expected a session credential and its principal, got \
             {assumed}"
        );
        (access_key_id, principal)
    }

    /// The names `ListKnowledgeBases` reports, read as the account's own credential.
    async fn knowledge_base_names(&self) -> Vec<String> {
        let listed = self
            .call(ACCOUNT_KEY, "POST", "/knowledgebases/", Some(json!({})))
            .await;
        assert_eq!(
            listed.status, 200,
            "setup: expected ListKnowledgeBases -> 200, got {listed:?}"
        );
        listed
            .member(&["knowledgeBaseSummaries"])
            .as_array()
            .unwrap_or(&Vec::new())
            .iter()
            .map(|summary| summary["name"].as_str().unwrap_or_default().to_string())
            .collect()
    }

    /// The names `ListFlows` reports, read as the account's own credential.
    async fn flow_names(&self) -> Vec<String> {
        let listed = self.call(ACCOUNT_KEY, "GET", "/flows/", None).await;
        assert_eq!(
            listed.status, 200,
            "setup: expected ListFlows -> 200, got {listed:?}"
        );
        listed
            .member(&["flowSummaries"])
            .as_array()
            .unwrap_or(&Vec::new())
            .iter()
            .map(|summary| summary["name"].as_str().unwrap_or_default().to_string())
            .collect()
    }
}

/// A SigV4 `Authorization` header whose credential is `access_key_id` and whose scope names
/// `signing_name`, which is the routing key the addressed service claims on.
fn authorization(access_key_id: &str, signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// Percent-encode one form value the way an AWS SDK encodes an `awsQuery` body.
fn form_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(char::from(*byte));
            }
            other => encoded.push_str(&format!("%{other:02X}")),
        }
    }
    encoded
}

/// The text of the first `<tag>` of an XML body.
fn xml_text(xml: &str, tag: &str) -> String {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let Some(start) = xml.find(&open).map(|at| at + open.len()) else {
        return String::new();
    };
    let Some(end) = xml[start..].find(&close).map(|at| at + start) else {
        return String::new();
    };
    xml[start..end].to_string()
}

/// The trust policy the caller's own role carries, so the account may assume it.
fn caller_trust() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{ACCOUNT}:root") },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// The trust policy a role Amazon Bedrock acts as carries, so no row is refused on the trust
/// rather than on the pass.
fn service_trust() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "bedrock.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// One policy statement.
fn statement(effect: &str, action: Value, resource: Value) -> Value {
    json!({ "Effect": effect, "Action": action, "Resource": resource })
}

/// One policy statement held under `condition` — the shape AWS's own knowledge-base
/// permissions write a pass in, scoped by the service the role is handed to.
fn conditioned(effect: &str, action: Value, resource: Value, condition: Value) -> Value {
    json!({
        "Effect": effect,
        "Action": action,
        "Resource": resource,
        "Condition": condition,
    })
}

/// A `StringEquals` clause over the condition key AWS publishes for this action: the service
/// the role is being handed to.
fn passed_to_service(service: &str) -> Value {
    json!({ "StringEquals": { "iam:PassedToService": service } })
}

/// The document the caller carries: every action of this service on every resource — so the
/// operation itself is never what a row is refused on — plus whatever the row says about the
/// pass.
fn caller_document(pass_role: &[Value]) -> Value {
    let mut statements = vec![statement("Allow", json!("bedrock:*"), json!("*"))];
    statements.extend(pass_role.iter().cloned());
    json!({ "Version": "2012-10-17", "Statement": statements })
}

/// The sentence IAM refuses an unauthorized request with, built here from the request rather
/// than from the service's own helper so the wording has something to be wrong about: the
/// principal that signed, the action, the resource it addressed and which of IAM's rules
/// withheld the grant.
fn refusal_message(principal: &str, resource: &str, explicit_deny: bool) -> String {
    let reason = if explicit_deny {
        "with an explicit deny in an identity-based policy".to_string()
    } else {
        format!("because no identity-based policy allows the {PASS_ROLE_ACTION} action")
    };
    format!(
        "User: {principal} is not authorized to perform: {PASS_ROLE_ACTION} on resource: \
         {resource} {reason}"
    )
}

/// Assert one refused hand-over: the modelled `AccessDeniedException` at its 403, carrying
/// IAM's own sentence about the pass.
fn assert_refused(case: &str, refused: &Answer, principal: &str, role_arn: &str, denied: bool) {
    assert_eq!(
        refused.status, 403,
        "case {case:?}: expected a refusal at 403, got {refused:?}"
    );
    assert_eq!(
        refused.error_type.as_deref(),
        Some("AccessDeniedException"),
        "case {case:?}: expected the modelled AccessDeniedException, got {refused:?}"
    );
    let message = refused.text(&["message"]);
    assert_eq!(
        message,
        refusal_message(principal, role_arn, denied),
        "case {case:?}: expected IAM's own refusal naming the caller, {PASS_ROLE_ACTION} and \
         the role the request named, got {message:?}"
    );
}

/// A `CreateKnowledgeBase`/`UpdateKnowledgeBase` body naming `role_arn`.
///
/// The storage configuration names a collection this emulator holds no record of, so nothing
/// about the vector store decides a row: the pass is what each row is about.
fn knowledge_base_body(name: &str, role_arn: &str) -> Value {
    json!({
        "name": name,
        "roleArn": role_arn,
        "knowledgeBaseConfiguration": {
            "type": "VECTOR",
            "vectorKnowledgeBaseConfiguration": { "embeddingModelArn": EMBEDDING_MODEL },
        },
        "storageConfiguration": {
            "type": "OPENSEARCH_SERVERLESS",
            "opensearchServerlessConfiguration": {
                "collectionArn":
                    format!("arn:aws:aoss:{REGION}:{ACCOUNT}:collection/pass-role-probe"),
                "vectorIndexName": "pass-role-probe-index",
                "fieldMapping": {
                    "vectorField": "vector",
                    "textField": "text",
                    "metadataField": "metadata",
                },
            },
        },
    })
}

/// A `CreateFlow`/`UpdateFlow` body naming `role_arn`.
fn flow_body(name: &str, role_arn: &str) -> Value {
    json!({ "name": name, "executionRoleArn": role_arn })
}

/// One row: what the caller's documents say about `iam:PassRole`, and whether the create is
/// served.
struct PolicyRow {
    case: &'static str,
    /// Whether the statements the row adds are written against the role being handed over
    /// (the ARN is only known once IAM minted it, so each row builds its own).
    pass_role: fn(handed: &str, other: &str) -> Vec<Value>,
    served: bool,
    /// Whether the refusal rests on an explicit deny rather than on IAM's default deny.
    explicit_deny: bool,
}

const POLICY_ROWS: &[PolicyRow] = &[
    PolicyRow {
        case: "a caller holding no iam:PassRole at all",
        pass_role: |_, _| Vec::new(),
        served: false,
        explicit_deny: false,
    },
    PolicyRow {
        case: "a caller allowed iam:PassRole on every resource",
        pass_role: |_, _| vec![statement("Allow", json!(PASS_ROLE_ACTION), json!("*"))],
        served: true,
        explicit_deny: false,
    },
    PolicyRow {
        case: "a caller allowed iam:PassRole on exactly the role it hands over",
        pass_role: |handed, _| {
            vec![statement("Allow", json!(PASS_ROLE_ACTION), json!(handed))]
        },
        served: true,
        explicit_deny: false,
    },
    PolicyRow {
        case: "a caller allowed iam:PassRole on this account's roles by a wildcard",
        pass_role: |_, _| {
            vec![statement(
                "Allow",
                json!(PASS_ROLE_ACTION),
                json!(format!("arn:aws:iam::{ACCOUNT}:role/*")),
            )]
        },
        served: true,
        explicit_deny: false,
    },
    PolicyRow {
        case: "a caller allowed every IAM action on the role it hands over",
        pass_role: |handed, _| vec![statement("Allow", json!("iam:*"), json!(handed))],
        served: true,
        explicit_deny: false,
    },
    PolicyRow {
        case: "a caller allowed iam:PassRole on another role only",
        pass_role: |_, other| vec![statement("Allow", json!(PASS_ROLE_ACTION), json!(other))],
        served: false,
        explicit_deny: false,
    },
    PolicyRow {
        case: "a caller allowed the pass only when the role goes to this service",
        pass_role: |handed, _| {
            vec![conditioned(
                "Allow",
                json!(PASS_ROLE_ACTION),
                json!(handed),
                passed_to_service("bedrock.amazonaws.com"),
            )]
        },
        served: true,
        explicit_deny: false,
    },
    PolicyRow {
        case: "a caller allowed the pass only when the role goes to another service",
        pass_role: |handed, _| {
            vec![conditioned(
                "Allow",
                json!(PASS_ROLE_ACTION),
                json!(handed),
                passed_to_service("lambda.amazonaws.com"),
            )]
        },
        served: false,
        explicit_deny: false,
    },
    PolicyRow {
        case: "a caller allowed iam:PassRole everywhere and denied it on that role",
        pass_role: |handed, _| {
            vec![
                statement("Allow", json!(PASS_ROLE_ACTION), json!("*")),
                statement("Deny", json!(PASS_ROLE_ACTION), json!(handed)),
            ]
        },
        served: false,
        explicit_deny: true,
    },
];

/// RULE: a knowledge base is created only where the caller's own identity-based documents
/// allow it to hand Amazon Bedrock the role the request names; a caller those documents
/// withhold that pass from is refused `AccessDeniedException` and no knowledge base is
/// created.
#[tokio::test]
async fn handing_over_a_knowledge_base_role_needs_the_callers_pass_role() {
    for (index, row) in POLICY_ROWS.iter().enumerate() {
        let emulator = Emulator::new();
        let handed = emulator
            .given_role(&format!("kb-handed-role-{index}"), &service_trust())
            .await;
        let other = emulator
            .given_role(&format!("kb-other-role-{index}"), &service_trust())
            .await;
        let (access_key_id, principal) = emulator
            .given_caller(
                &format!("kb-pass-caller-{index}"),
                &caller_document(&(row.pass_role)(&handed, &other)),
            )
            .await;

        let name = format!("pass-role-kb-{index}");
        let created = emulator
            .call(
                &access_key_id,
                "PUT",
                "/knowledgebases/",
                Some(knowledge_base_body(&name, &handed)),
            )
            .await;
        if row.served {
            assert_eq!(
                created.status, 202,
                "case {:?}: expected CreateKnowledgeBase -> 202, got {created:?}",
                row.case
            );
            assert_eq!(
                created.text(&["knowledgeBase", "roleArn"]),
                handed,
                "case {:?}: expected the knowledge base to carry the role it was handed, got \
                 {created:?}",
                row.case
            );
        } else {
            assert_refused(row.case, &created, &principal, &handed, row.explicit_deny);
        }

        // A refused hand-over stores nothing: the name it asked for is held by no knowledge
        // base of the account.
        let held = emulator.knowledge_base_names().await;
        assert_eq!(
            held.contains(&name),
            row.served,
            "case {:?}: expected the knowledge base {}, got {held:?}",
            row.case,
            if row.served { "listed" } else { "absent" }
        );
    }
}

/// WHICH write hands the role over.
#[derive(Debug, Clone, Copy)]
enum Write {
    CreateKnowledgeBase,
    UpdateKnowledgeBase,
    CreateFlow,
    UpdateFlow,
}

impl Write {
    /// The status this write answers once IAM permits the pass.
    fn served_status(self) -> u16 {
        match self {
            Self::CreateKnowledgeBase | Self::UpdateKnowledgeBase => 202,
            Self::CreateFlow => 201,
            Self::UpdateFlow => 200,
        }
    }
}

/// RULE: every operation of this service whose request carries a role ARN is refused when the
/// caller may not pass that role, and serves the IDENTICAL call once it may.
#[tokio::test]
async fn every_operation_that_hands_this_service_a_role_needs_pass_role_on_it() {
    let writes = [
        ("CreateKnowledgeBase", Write::CreateKnowledgeBase),
        ("UpdateKnowledgeBase", Write::UpdateKnowledgeBase),
        ("CreateFlow", Write::CreateFlow),
        ("UpdateFlow", Write::UpdateFlow),
    ];
    for (index, (case, write)) in writes.iter().enumerate() {
        let emulator = Emulator::new();
        let handed = emulator
            .given_role(&format!("write-handed-role-{index}"), &service_trust())
            .await;
        // The caller holds every action of this service and nothing about the pass.
        let (withheld_key, principal) = emulator
            .given_caller(&format!("write-withheld-{index}"), &caller_document(&[]))
            .await;
        // The same, plus the pass of exactly the role the request names.
        let (granted_key, _) = emulator
            .given_caller(
                &format!("write-granted-{index}"),
                &caller_document(&[statement(
                    "Allow",
                    json!(PASS_ROLE_ACTION),
                    json!(&handed),
                )]),
            )
            .await;

        // What the write addresses: an existing resource for the two updates, created by the
        // account's own credential so the row is only about the pass.
        let name = format!("pass-role-write-{index}");
        let (method, uri, body) = match write {
            Write::CreateKnowledgeBase => (
                "PUT",
                "/knowledgebases/".to_string(),
                knowledge_base_body(&name, &handed),
            ),
            Write::UpdateKnowledgeBase => {
                let created = emulator
                    .call(
                        ACCOUNT_KEY,
                        "PUT",
                        "/knowledgebases/",
                        Some(knowledge_base_body(&name, &handed)),
                    )
                    .await;
                assert_eq!(
                    created.status, 202,
                    "case {case:?}: setup CreateKnowledgeBase must succeed, got {created:?}"
                );
                let id = created.text(&["knowledgeBase", "knowledgeBaseId"]);
                (
                    "PUT",
                    format!("/knowledgebases/{id}"),
                    knowledge_base_body(&name, &handed),
                )
            }
            Write::CreateFlow => ("POST", "/flows/".to_string(), flow_body(&name, &handed)),
            Write::UpdateFlow => {
                let created = emulator
                    .call(ACCOUNT_KEY, "POST", "/flows/", Some(flow_body(&name, &handed)))
                    .await;
                assert_eq!(
                    created.status, 201,
                    "case {case:?}: setup CreateFlow must succeed, got {created:?}"
                );
                let id = created.text(&["id"]);
                ("PUT", format!("/flows/{id}/"), flow_body(&name, &handed))
            }
        };

        let refused = emulator
            .call(&withheld_key, method, &uri, Some(body.clone()))
            .await;
        assert_refused(case, &refused, &principal, &handed, false);

        let served = emulator.call(&granted_key, method, &uri, Some(body)).await;
        assert_eq!(
            served.status,
            write.served_status(),
            "case {case:?}: expected the identical call to be served once iam:PassRole is \
             granted, got {served:?}"
        );

        // The refused create left nothing behind, and the served one is there.
        match write {
            Write::CreateKnowledgeBase | Write::UpdateKnowledgeBase => {
                let held = emulator.knowledge_base_names().await;
                assert!(
                    held.contains(&name),
                    "case {case:?}: expected exactly the served knowledge base, got {held:?}"
                );
                assert_eq!(
                    held.iter().filter(|held| *held == &name).count(),
                    1,
                    "case {case:?}: expected the refused call to have written nothing, got \
                     {held:?}"
                );
            }
            Write::CreateFlow | Write::UpdateFlow => {
                let held = emulator.flow_names().await;
                assert_eq!(
                    held.iter().filter(|held| *held == &name).count(),
                    1,
                    "case {case:?}: expected exactly the served flow, got {held:?}"
                );
            }
        }
    }
}
