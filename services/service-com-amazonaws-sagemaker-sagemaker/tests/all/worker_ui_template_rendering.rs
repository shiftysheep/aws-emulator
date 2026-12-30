// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for RENDERING a worker UI template — SageMaker, Amazon S3, IAM and
//! KMS mounted on ONE shared engine, the way `core/router` assembles every service, so every
//! bucket, object, role and key here is made through the owning service's own operations and
//! what is asserted is what a client sees.
//!
//! THE RULE UNDER TEST: `RenderUiTemplate` renders the request's LIQUID template over the
//! task it carries — the task's `Input` reaches the template as `task.input` — and every
//! Amazon S3 object the template grants a worker read access to renders as an address that
//! serves THAT object's bytes. The objects are reached AS the request's `RoleArn` ("the Amazon
//! Resource Name (ARN) that has access to the S3 objects that are used by the template"), so a
//! role SageMaker cannot assume refuses the render outright, while the role's access to an
//! object decides what its ADDRESS serves: a fetch the authorities in force withhold from the
//! role — the bucket's policy or the role's own grant for the object, and the KMS key the
//! object is sealed under for its `kms:Decrypt` — is refused there and serves no bytes. A
//! template the engine cannot render claims no content and reports what the engine said.
//!
//! The tables span what the rule generalises over: how many objects one template grants access
//! to and none at all, both spellings the template reaches the filter by, the shape of the
//! task's own input (a scalar, a nested object, a list a template loops over), WHICH authority
//! withholds the read (the role's own grant, the bucket's policy, the key's), and the role
//! value's form (a role nothing holds, a role whose trust document admits another service, a
//! role that admits SageMaker).
//!
//! The bytes behind every rendered address are asserted rather than assumed: each address is
//! followed the way a worker's browser follows it, so an address that serves nothing — or one
//! that serves an object the role may not read — fails the case.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::inference_deployment_lifecycle::{error_code, message};

/// The Region every call below is signed for, and so the Region whose endpoint holds the
/// buckets and keys those calls name.
const REGION: &str = "us-east-1";

/// The account id the emulator mints its ARNs under.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The service principal a SageMaker execution role's trust document admits.
const SERVICE_PRINCIPAL: &str =
    service_com_amazonaws_sagemaker_sagemaker::state::SERVICE_PRINCIPAL;

/// The error class SageMaker refuses a request it understood and will not accept with, the one
/// error `RenderUiTemplate` models, the rendering-error code a role the preview cannot be
/// performed as is reported under, and the session name a read of a referenced object is made
/// under.
const VALIDATION_EXCEPTION: &str = "ValidationException";
const RESOURCE_NOT_FOUND: &str = "ResourceNotFound";
const ASSUME_ROLE_ERROR_CODE: &str =
    service_com_amazonaws_sagemaker_sagemaker::state::ASSUME_ROLE_ERROR_CODE;
const TEMPLATE_PREVIEW_SESSION: &str =
    service_com_amazonaws_sagemaker_sagemaker::state::TEMPLATE_PREVIEW_SESSION;
const RENDER_BOUND_CODE: &str = service_com_amazonaws_sagemaker_sagemaker::state::RENDER_BOUND_CODE;

/// The headers a write asks for server-side encryption under a KMS key with — the
/// `@httpHeader` members `PutObject` binds.
const SSE_HEADER: &str = "x-amz-server-side-encryption";
const SSE_KEY_HEADER: &str = "x-amz-server-side-encryption-aws-kms-key-id";

/// The `ServerSideEncryption` value that is SSE-KMS.
const SSE_KMS: &str = "aws:kms";

/// The markers each table's template wraps a granted address in, so a case can cut the
/// addresses out of the rendered content wherever the template places them.
const ADDRESS_OPEN: &str = "[[";
const ADDRESS_CLOSE: &str = "]]";

/// SageMaker, Amazon S3, IAM and KMS on ONE shared engine, the way the router mounts every
/// service.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_sagemaker_sagemaker::EmulatedService::new(Arc::clone(&engine)),
        );
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
            engine,
        ));
        Self { router }
    }

    /// A SigV4 credential scope naming `service`: it is what routes a request to that service.
    /// The key id and signature are not credentials — this harness turns request
    /// authentication off, so nothing is verified.
    fn authorization(service: &str) -> String {
        format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{service}/aws4_request, \
             SignedHeaders=host, Signature=not-verified"
        )
    }

    /// One awsJson1_1 call, as a client makes it.
    async fn json(&self, signing: &str, target: &str, operation: &str, body: &Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{signing}.{REGION}.amazonaws.com/"))
            .header("host", format!("{signing}.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("{target}.{operation}"))
            .header("authorization", Self::authorization(signing))
            .body(bytes::Bytes::from(body.to_string()))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One `RenderUiTemplate` call.
    async fn render(&self, template: &str, task_input: &Value, role_arn: &str) -> (u16, Value) {
        self.json(
            "sagemaker",
            "SageMaker",
            "RenderUiTemplate",
            &json!({
                "UiTemplate": { "Content": template },
                "Task": { "Input": task_input.to_string() },
                "RoleArn": role_arn,
            }),
        )
        .await
    }

    /// One path-style Amazon S3 request carrying `headers`: its status and its body.
    async fn s3(&self, method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> (u16, Vec<u8>) {
        let mut request = http::Request::builder()
            .method(method)
            .uri(format!("https://s3.{REGION}.amazonaws.com{path}"))
            .header("host", format!("s3.{REGION}.amazonaws.com"))
            .header("authorization", Self::authorization("s3"));
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let request = request
            .body(bytes::Bytes::copy_from_slice(body))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        (response.status().as_u16(), response.body().to_vec())
    }

    /// `PUT /<bucket>` — `CreateBucket`.
    async fn given_bucket(&self, case: &str, bucket: &str) {
        let (status, body) = self.s3("PUT", &format!("/{bucket}"), &[], &[]).await;
        assert_eq!(
            status,
            200,
            "case {case:?}: the bucket {bucket} must be created, got {status} {}",
            String::from_utf8_lossy(&body)
        );
    }

    /// `PUT /<bucket>/<key>` — `PutObject`, under the KMS key `sealed_under` names when it
    /// names one.
    async fn given_object(
        &self,
        case: &str,
        bucket: &str,
        key: &str,
        body: &str,
        sealed_under: Option<&str>,
    ) {
        let headers: Vec<(&str, &str)> = match sealed_under {
            Some(key_arn) => vec![(SSE_HEADER, SSE_KMS), (SSE_KEY_HEADER, key_arn)],
            None => Vec::new(),
        };
        let (status, answered) = self
            .s3("PUT", &format!("/{bucket}/{key}"), &headers, body.as_bytes())
            .await;
        assert_eq!(
            status,
            200,
            "case {case:?}: the object {key} must be stored, got {status} {}",
            String::from_utf8_lossy(&answered)
        );
    }

    /// One IAM call (`awsQuery`), as a client makes it.
    async fn iam(&self, action: &str, params: &[(&str, &str)]) -> (u16, String) {
        let mut body = format!("Action={action}&Version=2010-05-08");
        for (name, value) in params {
            body.push('&');
            body.push_str(name);
            body.push('=');
            body.push_str(
                &percent_encoding::utf8_percent_encode(value, percent_encoding::NON_ALPHANUMERIC)
                    .to_string(),
            );
        }
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", "iam.amazonaws.com")
            .header("content-type", "application/x-www-form-urlencoded")
            .header("authorization", Self::authorization("iam"))
            .body(bytes::Bytes::from(body))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        (
            response.status().as_u16(),
            String::from_utf8_lossy(response.body()).to_string(),
        )
    }

    /// Hold `role_name` in IAM, trusting `trusted_principal`, carrying `statements` as its one
    /// identity-based policy. Answers the role's ARN.
    async fn given_role(
        &self,
        case: &str,
        role_name: &str,
        trusted_principal: &str,
        statements: Vec<Value>,
    ) -> String {
        let trust = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": { "Service": trusted_principal },
                "Action": "sts:AssumeRole",
            }],
        })
        .to_string();
        let (status, body) = self
            .iam(
                "CreateRole",
                &[
                    ("RoleName", role_name),
                    ("AssumeRolePolicyDocument", &trust),
                ],
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the role {role_name} must be created, got {status} {body}"
        );
        if !statements.is_empty() {
            let grant = json!({ "Version": "2012-10-17", "Statement": statements }).to_string();
            let (status, body) = self
                .iam(
                    "PutRolePolicy",
                    &[
                        ("RoleName", role_name),
                        ("PolicyName", "template-object-access"),
                        ("PolicyDocument", &grant),
                    ],
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the role {role_name} must carry its grant, got {status} {body}"
            );
        }
        format!("arn:aws:iam::{ACCOUNT}:role/{role_name}")
    }

    /// A customer managed KMS key, made with KMS's own `CreateKey`, as its ARN.
    async fn given_key(&self, case: &str) -> String {
        let (status, answered) = self
            .json(
                "kms",
                "TrentService",
                "CreateKey",
                &json!({ "Description": "a worker UI object key" }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the key must be created, got {status} with {answered}"
        );
        answered["KeyMetadata"]["Arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a created key carries an ARN, got {answered}"))
            .to_string()
    }

    /// The answer this emulator serves at the address `url` — the address a rendered template
    /// handed the worker, followed the way a worker's browser follows it: the URL as it stands,
    /// with no credential of the caller's own.
    async fn fetched(&self, case: &str, url: &str) -> (u16, Vec<u8>) {
        let authority = url
            .split_once("://")
            .and_then(|(_, rest)| rest.split('/').next())
            .unwrap_or_else(|| panic!("case {case:?}: a granted address names a host, got {url}"))
            .to_string();
        let request = http::Request::builder()
            .method("GET")
            .uri(url)
            .header("host", authority)
            .body(bytes::Bytes::new())
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        (response.status().as_u16(), response.body().to_vec())
    }

    /// The bytes this emulator serves at the address `url`, which must be served.
    async fn served_bytes(&self, case: &str, url: &str) -> String {
        let (status, body) = self.fetched(case, url).await;
        assert_eq!(
            status,
            200,
            "case {case:?}: the granted address must serve the object, got {status} {} for {url}",
            String::from_utf8_lossy(&body)
        );
        String::from_utf8_lossy(&body).to_string()
    }
}

/// The statements a role carrying the read of every object under `bucket` holds, plus the
/// `kms:Decrypt` on `decrypt_on` where it names a key.
fn read_statements(bucket: &str, decrypt_on: Option<&str>) -> Vec<Value> {
    let mut statements = vec![json!({
        "Effect": "Allow",
        "Action": "s3:GetObject",
        "Resource": format!("arn:aws:s3:::{bucket}/*"),
    })];
    if let Some(key_arn) = decrypt_on {
        statements.push(json!({
            "Effect": "Allow",
            "Action": ["kms:Decrypt", "kms:GenerateDataKey"],
            "Resource": key_arn,
        }));
    }
    statements
}

/// Every address the rendered content carries between the markers the template wrapped them
/// in, in the order the template placed them.
fn granted_addresses(content: &str) -> Vec<String> {
    content
        .split(ADDRESS_OPEN)
        .skip(1)
        .filter_map(|tail| {
            tail.split_once(ADDRESS_CLOSE)
                .map(|(address, _)| address.to_string())
        })
        .collect()
}

/// One row of the rendering table: the case, the template, the task it is rendered for, the
/// content fragments it must render, and the bytes each granted address it carries must serve.
struct RenderRow {
    case: &'static str,
    template: String,
    task_input: Value,
    fragments: Vec<&'static str>,
    served: Vec<&'static str>,
}

/// RULE: the rendered content is what the template's own engine computes over the task's
/// `Input`, and every Amazon S3 object it grants read access to renders as an address that
/// serves that object's bytes.
///
/// The rows span the shape of the task input the template reads (a scalar, a nested object, a
/// list it loops over), how many objects one template grants access to (one, two, none) and
/// the content around them.
#[tokio::test]
async fn a_template_renders_its_task_and_grants_an_address_per_object() {
    let emulator = Emulator::new();
    let bucket = "worker-ui-objects";
    emulator.given_bucket("setup", bucket).await;
    emulator
        .given_object("setup", bucket, "images/first.png", "FIRST-BYTES", None)
        .await;
    emulator
        .given_object("setup", bucket, "images/second.png", "SECOND-BYTES", None)
        .await;
    let role = emulator
        .given_role(
            "setup",
            "worker-ui-reader",
            SERVICE_PRINCIPAL,
            read_statements(bucket, None),
        )
        .await;

    // (case, template, task input, the content fragments it must render, the bytes each
    // granted address must serve)
    let rows: Vec<RenderRow> = vec![
        RenderRow {
            case: "one object beside a scalar the task carries",
            template: format!(
                "<p>{{{{ task.input.label }}}}</p><img src=\"{ADDRESS_OPEN}\
                 {{{{ task.input.source | grant_read_access }}}}{ADDRESS_CLOSE}\">"
            ),
            task_input: json!({
                "label": "a cat",
                "source": format!("s3://{bucket}/images/first.png"),
            }),
            fragments: vec!["<p>a cat</p>"],
            served: vec!["FIRST-BYTES"],
        },
        RenderRow {
            case: "two objects in one template",
            template: format!(
                "{ADDRESS_OPEN}{{{{ task.input.one | grant_read_access }}}}{ADDRESS_CLOSE}|\
                 {ADDRESS_OPEN}{{{{ task.input.two | grant_read_access }}}}{ADDRESS_CLOSE}"
            ),
            task_input: json!({
                "one": format!("s3://{bucket}/images/first.png"),
                "two": format!("s3://{bucket}/images/second.png"),
            }),
            fragments: Vec::new(),
            served: vec!["FIRST-BYTES", "SECOND-BYTES"],
        },
        RenderRow {
            case: "a nested field and a list the template loops over",
            template: format!(
                "<h1>{{{{ task.input.meta.title }}}}</h1>\
                 {{% for choice in task.input.choices %}}<li>{{{{ choice }}}}</li>\
                 {{% endfor %}}<img src=\"{ADDRESS_OPEN}\
                 {{{{ task.input.meta.source | grant_read_access }}}}{ADDRESS_CLOSE}\">"
            ),
            task_input: json!({
                "meta": {
                    "title": "pick one",
                    "source": format!("s3://{bucket}/images/second.png"),
                },
                "choices": ["cat", "dog"],
            }),
            fragments: vec!["<h1>pick one</h1>", "<li>cat</li><li>dog</li>"],
            served: vec!["SECOND-BYTES"],
        },
        RenderRow {
            case: "the other spelling of the filter the template reaches it by",
            template: format!(
                "<img src=\"{ADDRESS_OPEN}{{{{ task.input.source | s3_presign }}}}\
                 {ADDRESS_CLOSE}\">"
            ),
            task_input: json!({ "source": format!("s3://{bucket}/images/first.png") }),
            fragments: Vec::new(),
            served: vec!["FIRST-BYTES"],
        },
        RenderRow {
            case: "a template that grants access to nothing",
            template: "<p>{{ task.input.label }}</p>".to_string(),
            task_input: json!({ "label": "no objects here" }),
            fragments: vec!["<p>no objects here</p>"],
            served: Vec::new(),
        },
    ];

    for row in rows {
        let RenderRow {
            case,
            template,
            task_input,
            fragments,
            served,
        } = row;
        let (status, answered) = emulator.render(&template, &task_input, &role).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the render must be served, got {status} with {answered}"
        );
        let errors = answered
            .get("Errors")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: Errors is always reported, got {answered}"));
        assert!(
            errors.is_empty(),
            "case {case:?}: a template that rendered reports no errors, got {errors:?}"
        );
        let content = answered
            .get("RenderedContent")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: expected RenderedContent in {answered}"))
            .to_string();
        for fragment in &fragments {
            assert!(
                content.contains(fragment),
                "case {case:?}: expected the content to carry {fragment:?}, got {content:?}"
            );
        }
        // The template text itself never reaches the answer: what is rendered is what the
        // engine computed, so no unsubstituted tag is left behind.
        assert!(
            !content.contains("{{") && !content.contains("{%"),
            "case {case:?}: the content must carry no unrendered template text, got {content:?}"
        );
        let addresses = granted_addresses(&content);
        assert_eq!(
            addresses.len(),
            served.len(),
            "case {case:?}: expected {} granted addresses, got {addresses:?}",
            served.len()
        );
        for (address, bytes) in addresses.iter().zip(served) {
            assert!(
                address.contains("X-Amz-Signature="),
                "case {case:?}: a granted address is signed by this emulator, got {address:?}"
            );
            let answered = emulator.served_bytes(case, address).await;
            assert_eq!(
                answered, bytes,
                "case {case:?}: the address must serve the object's own bytes, got \
                 {answered:?} from {address:?}"
            );
        }
    }
}

/// RULE: a fetch of the address a template granted for an object is a read made AS the
/// request's role, so a read the authorities in force withhold from that role serves no bytes —
/// `403 AccessDenied`, the answer the object store itself gives such a read — while the render
/// that minted the address is served either way, because rendering reads no object.
///
/// The rows span WHICH authority withholds it — the role's own identity grant, the bucket's own
/// policy, and the KMS key the object is sealed under — beside the positive control each is the
/// negative of, and an object the store holds nothing at.
#[tokio::test]
async fn an_object_the_role_may_not_read_is_refused_at_its_granted_address() {
    let emulator = Emulator::new();
    let open_bucket = "open-ui-objects";
    let closed_bucket = "closed-ui-objects";
    emulator.given_bucket("setup", open_bucket).await;
    emulator.given_bucket("setup", closed_bucket).await;
    let key = emulator.given_key("setup").await;
    emulator
        .given_object("setup", open_bucket, "plain.png", "PLAIN-BYTES", None)
        .await;
    emulator
        .given_object("setup", open_bucket, "sealed.png", "SEALED-BYTES", Some(&key))
        .await;
    emulator
        .given_object("setup", closed_bucket, "plain.png", "CLOSED-BYTES", None)
        .await;

    let reader = emulator
        .given_role(
            "setup",
            "ui-object-reader",
            SERVICE_PRINCIPAL,
            read_statements(open_bucket, Some(&key)),
        )
        .await;
    let without_get_object = emulator
        .given_role("setup", "ui-object-no-read", SERVICE_PRINCIPAL, Vec::new())
        .await;
    let without_decrypt = emulator
        .given_role(
            "setup",
            "ui-object-no-decrypt",
            SERVICE_PRINCIPAL,
            read_statements(open_bucket, None),
        )
        .await;
    // The bucket's own policy explicitly denies the read to every principal, which IAM's
    // evaluation order gives precedence over the role's identity grant.
    let deny_all = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Deny",
            "Principal": "*",
            "Action": "s3:GetObject",
            "Resource": format!("arn:aws:s3:::{closed_bucket}/*"),
        }],
    });
    let (status, body) = emulator
        .s3(
            "PUT",
            &format!("/{closed_bucket}?policy"),
            &[],
            deny_all.to_string().as_bytes(),
        )
        .await;
    assert!(
        (200..300).contains(&status),
        "setup: the bucket policy must be stored, got {status} {}",
        String::from_utf8_lossy(&body)
    );

    // (case, the role the render is made as, the object the template grants access to, what the
    // address serves — the bytes, or the status a refused fetch answers with)
    let rows: Vec<(&str, &String, String, Result<&str, u16>)> = vec![
        (
            "a role granted the object's read",
            &reader,
            format!("s3://{open_bucket}/plain.png"),
            Ok("PLAIN-BYTES"),
        ),
        (
            "a role holding no grant on the object",
            &without_get_object,
            format!("s3://{open_bucket}/plain.png"),
            Err(403),
        ),
        (
            "a bucket policy that denies the read outright",
            &reader,
            format!("s3://{closed_bucket}/plain.png"),
            Err(403),
        ),
        (
            "a sealed object and a role the key admits",
            &reader,
            format!("s3://{open_bucket}/sealed.png"),
            Ok("SEALED-BYTES"),
        ),
        (
            "a sealed object and a role without the key's decrypt",
            &without_decrypt,
            format!("s3://{open_bucket}/sealed.png"),
            Err(403),
        ),
        (
            "a key the store holds no object at",
            &reader,
            format!("s3://{open_bucket}/never-uploaded.png"),
            Err(404),
        ),
    ];

    let template = format!(
        "<img src=\"{ADDRESS_OPEN}{{{{ task.input.source | grant_read_access }}}}{ADDRESS_CLOSE}\">"
    );
    for (case, role, uri, expected) in rows {
        let (status, answered) = emulator
            .render(&template, &json!({ "source": uri }), role)
            .await;
        // Rendering reads no object, so it is served whatever the role may read.
        assert_eq!(
            status, 200,
            "case {case:?}: the render must be served, got {status} with {answered}"
        );
        let content = answered
            .get("RenderedContent")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let addresses = granted_addresses(content);
        let [address] = addresses.as_slice() else {
            panic!("case {case:?}: expected one granted address, got {addresses:?}");
        };
        let (status, body) = emulator.fetched(case, address).await;
        match expected {
            Ok(bytes) => {
                assert_eq!(
                    (status, String::from_utf8_lossy(&body).as_ref()),
                    (200, bytes),
                    "case {case:?}: the address must serve the object's own bytes"
                );
            }
            Err(refused) => {
                let answered = String::from_utf8_lossy(&body).to_string();
                assert_eq!(
                    status, refused,
                    "case {case:?}: the fetch must be refused, got {status} {answered:?}"
                );
                assert!(
                    !answered.contains("BYTES"),
                    "case {case:?}: a refused fetch serves no object bytes, got {answered:?}"
                );
                // A read the authorities withhold names the SESSION it was made under — the
                // role is never acted as directly — and the action it asked for, whichever
                // authority withheld it.
                if refused == 403 {
                    assert!(
                        answered.contains(&format!(
                            "assumed-role/{}/{}",
                            role.rsplit('/').next().unwrap_or_default(),
                            TEMPLATE_PREVIEW_SESSION
                        )) && answered.contains("is not authorized to perform:"),
                        "case {case:?}: the refusal must name the session the read was made \
                         under, got {answered:?}"
                    );
                }
            }
        }
    }

    // A token no grant of this account holds serves nothing, whatever else the address carries:
    // the grant, not the shape of the URL, is what says which object is served and as whom.
    let forged = format!(
        "https://example.invalid{}?{}=not-a-granted-token",
        service_com_amazonaws_sagemaker_sagemaker::state::granted_object_path(
            &service_com_amazonaws_sagemaker_sagemaker::state::S3Location {
                bucket: open_bucket.to_string(),
                key: "plain.png".to_string(),
            }
        ),
        service_com_amazonaws_sagemaker_sagemaker::state::PRESIGNED_SESSION_TOKEN_FIELD,
    );
    let (status, body) = emulator.fetched("a token no grant holds", &forged).await;
    assert_eq!(
        status,
        403,
        "case \"a token no grant holds\": the fetch must be refused, got {status} {}",
        String::from_utf8_lossy(&body)
    );
}

/// RULE: the preview is performed AS the request's role, so a `RoleArn` this account's IAM
/// answers SageMaker cannot assume previews nothing: the call is served with no content and the
/// output's own `Errors` list naming the refused assume and the role — and a role whose trust
/// document admits SageMaker renders.
///
/// The rows span the role value's form: a name this account holds nothing under, a role whose
/// trust document admits another service, and one that admits SageMaker.
#[tokio::test]
async fn a_role_sagemaker_cannot_assume_previews_nothing() {
    let emulator = Emulator::new();
    let trusting = emulator
        .given_role("setup", "ui-trusting", SERVICE_PRINCIPAL, Vec::new())
        .await;
    let other_service = emulator
        .given_role(
            "setup",
            "ui-other-service",
            "lambda.amazonaws.com",
            Vec::new(),
        )
        .await;

    // (case, the role value, whether the template renders)
    let rows: [(&str, String, bool); 4] = [
        ("a role admitting SageMaker", trusting, true),
        (
            "a role whose trust document admits another service",
            other_service,
            false,
        ),
        (
            "a name this account holds no role under",
            format!("arn:aws:iam::{ACCOUNT}:role/never-created"),
            false,
        ),
        (
            "a name under a path this account holds nothing under",
            format!("arn:aws:iam::{ACCOUNT}:role/service-role/never-created"),
            false,
        ),
    ];

    for (case, role, renders) in rows {
        let (status, answered) = emulator
            .render(
                "<p>{{ task.input.label }}</p>",
                &json!({ "label": "x" }),
                &role,
            )
            .await;
        // The call itself is served either way: an unassumable role is reported as a rendering
        // error, which is what that member of the output is for.
        assert_eq!(
            status, 200,
            "case {case:?}: the call must be served, got {status} with {answered}"
        );
        let errors = answered
            .get("Errors")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: Errors is always reported, got {answered}"))
            .clone();
        if renders {
            assert!(
                errors.is_empty(),
                "case {case:?}: a role SageMaker can assume previews the template, got {errors:?}"
            );
            assert_eq!(
                answered.get("RenderedContent").and_then(Value::as_str),
                Some("<p>x</p>"),
                "case {case:?}: expected the rendered content, got {answered}"
            );
            continue;
        }
        let reported = errors
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: expected a rendering error, got {answered}"));
        assert_eq!(
            (
                reported.get("Code").and_then(Value::as_str),
                reported.get("Message").and_then(Value::as_str),
            ),
            (
                Some(ASSUME_ROLE_ERROR_CODE),
                Some(
                    service_com_amazonaws_sagemaker_sagemaker::state::not_authorized_to_assume(
                        &role
                    )
                    .as_str()
                ),
            ),
            "case {case:?}: expected the refused assume naming the role, got {reported}"
        );
        assert_eq!(
            answered.get("RenderedContent").and_then(Value::as_str),
            Some(""),
            "case {case:?}: a preview that was not performed claims no content, got {answered}"
        );
    }
}

/// RULE: a template the engine could not render claims NO content and reports what the engine
/// said in `Errors`; a request that names no template to render, or two, is refused.
///
/// The rows span the condition: a tag that is never closed, a filter the worker UI dialect does
/// not have, a task input that is not JSON at all, and the two references a request may carry.
#[tokio::test]
async fn a_template_that_does_not_render_claims_no_content() {
    let emulator = Emulator::new();
    let role = emulator
        .given_role("setup", "ui-render-errors", SERVICE_PRINCIPAL, Vec::new())
        .await;

    // (case, template, task input)
    let rows: [(&str, &str, Value); 4] = [
        (
            "a block tag that is never closed",
            "{% for choice in task.input.choices %}<li>{{ choice }}</li>",
            json!({ "choices": ["cat"] }),
        ),
        (
            "a filter the engine is not given",
            "<p>{{ task.input.label | no_such_filter }}</p>",
            json!({ "label": "x" }),
        ),
        // The engine is given NO builtin filters or functions at all, so the only callables a
        // template has are this service's own worker-UI filters: anything else is a rendering
        // error rather than a value computed by something the template reached.
        (
            "a builtin of the engine's own, which it is not given",
            "<p>{{ range(10) }}</p>",
            json!({ "label": "x" }),
        ),
        // No loader and no second template: a template that asks to include one reaches no file
        // of the host, because the engine has no such statement at all.
        (
            "a template that asks to include a file",
            "{% include 'etc/passwd' %}",
            json!({ "label": "x" }),
        ),
    ];
    for (case, template, task_input) in rows {
        let (status, answered) = emulator.render(template, &task_input, &role).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a rendering error is reported on a served call, got {status} with \
             {answered}"
        );
        let errors = answered
            .get("Errors")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: expected Errors in {answered}"));
        assert_eq!(
            errors.len(),
            1,
            "case {case:?}: expected the one error the engine reported, got {errors:?}"
        );
        assert!(
            !errors[0]
                .get("Message")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .is_empty(),
            "case {case:?}: a reported error carries what the engine said, got {errors:?}"
        );
        assert_eq!(
            answered.get("RenderedContent").and_then(Value::as_str),
            Some(""),
            "case {case:?}: a template that did not render claims no content, got {answered}"
        );
    }

    // A task input that is not JSON names no variables to substitute.
    let (status, answered) = emulator
        .json(
            "sagemaker",
            "SageMaker",
            "RenderUiTemplate",
            &json!({
                "UiTemplate": { "Content": "<p>{{ task.input.label }}</p>" },
                "Task": { "Input": "not json at all" },
                "RoleArn": role,
            }),
        )
        .await;
    assert_eq!(
        (status, error_code(&answered).as_str()),
        (400, VALIDATION_EXCEPTION),
        "case \"a task input that is not JSON\": expected a refusal, got {status} with {answered}"
    );

    // Neither reference: there is no template to render.
    let (status, answered) = emulator
        .json(
            "sagemaker",
            "SageMaker",
            "RenderUiTemplate",
            &json!({ "Task": { "Input": "{}" }, "RoleArn": role }),
        )
        .await;
    assert_eq!(
        (status, error_code(&answered).as_str()),
        (400, VALIDATION_EXCEPTION),
        "case \"no template to render\": expected a refusal, got {status} with {answered}"
    );

    // Both references at once, which the input's own documentation forbids.
    let (status, answered) = emulator
        .json(
            "sagemaker",
            "SageMaker",
            "RenderUiTemplate",
            &json!({
                "UiTemplate": { "Content": "<p>x</p>" },
                "HumanTaskUiArn": format!(
                    "arn:aws:sagemaker:{REGION}:{ACCOUNT}:human-task-ui/reviewers"
                ),
                "Task": { "Input": "{}" },
                "RoleArn": role,
            }),
        )
        .await;
    assert_eq!(
        (status, error_code(&answered).as_str()),
        (400, VALIDATION_EXCEPTION),
        "case \"both template references\": expected a refusal, got {status} with {answered}"
    );
}

/// RULE: the content one render may produce, and the steps it may take, are capped in host code
/// no template can reach — so a template whose loops fill more than a render may produce, AND one
/// whose loops emit NOTHING at all, are both stopped and the call reports the bound it breached
/// rather than content.
///
/// The rows span the two ways a template can outrun a render: filling the output, which the sink
/// it fills stops, and iterating while emitting nothing, which only the step budget the engine
/// charges per instruction can stop.
#[tokio::test]
async fn a_template_that_outruns_a_render_is_stopped() {
    let emulator = Emulator::new();
    let role = emulator
        .given_role("setup", "ui-render-bounds", SERVICE_PRINCIPAL, Vec::new())
        .await;
    // A worker UI template loops over the task's own data, so the task carries the list the
    // rows below iterate.
    let task = json!({ "items": (0..200).collect::<Vec<u32>>() });

    for (case, template) in [
        (
            "loops that fill the output",
            "{% for a in task.input.items %}{% for b in task.input.items %}\
             01234567890123456789012345678901234567890123456789\
             {% endfor %}{% endfor %}",
        ),
        (
            "loops that emit nothing at all",
            "{% for a in task.input.items %}{% for b in task.input.items %}\
             {% for c in task.input.items %}{% endfor %}{% endfor %}{% endfor %}",
        ),
    ] {
        let (status, answered) = emulator.render(template, &task, &role).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the call must be served, got {status} with {answered}"
        );
        let reported = answered
            .get("Errors")
            .and_then(Value::as_array)
            .and_then(|errors| errors.first())
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: expected the breached bound, got {answered}"));
        assert_eq!(
            reported.get("Code").and_then(Value::as_str),
            Some(RENDER_BOUND_CODE),
            "case {case:?}: expected the render bound's own code, got {reported}"
        );
        let content = answered
            .get("RenderedContent")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert!(
            content.is_empty(),
            "case {case:?}: a stopped render claims no content, got {} characters",
            content.len()
        );
    }
}

/// RULE: what a render may ALLOCATE is the data it was handed, so a template that would BUILD a
/// value — an assignment, or the concatenation, repetition and arithmetic operators of the
/// engine's own dialect, which a worker UI template spells as filters this renderer does not
/// offer — is refused before the engine is stood up at all, and the call reports that bound.
///
/// The rows span every construct that can grow a value, including the doubling an assignment and
/// the concatenation operator make possible, which no cap on the OUTPUT or on the step count
/// could bound; and the positive control is the worker-UI surface itself (substitution, a loop
/// and a filter), which is untouched by the rule.
#[tokio::test]
async fn a_template_that_would_build_a_value_is_refused() {
    let emulator = Emulator::new();
    let role = emulator
        .given_role("setup", "ui-no-building", SERVICE_PRINCIPAL, Vec::new())
        .await;
    let task = json!({ "pad": "p", "items": ["a", "b"] });

    // (case, template, whether the render is performed)
    let rows: [(&str, &str, bool); 11] = [
        ("an assignment", "{% set a = task.input.pad %}[{{ a }}]", false),
        (
            "a scoped assignment",
            "{% with a = task.input.pad %}[{{ a }}]{% endwith %}",
            false,
        ),
        // A block whose rendered output is CAPTURED fills a value instead of the sink, so
        // neither the content cap nor the wall clock would see it.
        (
            "a block whose output is captured and re-filtered",
            "{% filter to_json %}{% for i in task.input.items %}x{% endfor %}{% endfilter %}",
            false,
        ),
        (
            "a block whose output is captured and re-escaped",
            "{% autoescape \"html\" %}{{ task.input.pad }}{% endautoescape %}",
            false,
        ),
        (
            // Any statement the worker-UI dialect does not have is refused by default, so a
            // construct this engine gains later cannot slip past the rule.
            "a statement the worker-UI dialect does not have",
            "{% do task.input.pad %}",
            false,
        ),
        ("the concatenation operator", "[{{ \"a\" ~ \"b\" }}]", false),
        ("the addition operator", "[{{ \"a\" + \"b\" }}]", false),
        ("the repetition operator", "[{{ task.input.pad * 3 }}]", false),
        ("the power operator", "[{{ 2 ** 3 }}]", false),
        (
            // The payload a value-size cap would have to stop: an assignment doubling a value
            // under the concatenation operator, which allocates without emitting a byte.
            "a doubling chain",
            "{% set a = task.input.pad %}{% set a = a ~ a %}{% set a = a ~ a %}\
             {% set a = a ~ a %}{% set a = a ~ a %}[{{ a }}]",
            false,
        ),
        (
            "the worker-UI surface itself",
            "<p>{{ task.input.pad }}</p>{% for i in task.input.items %}<li>{{ i }}</li>\
             {% endfor %}[{{ task.input.pad | skip_autoescape }}]",
            true,
        ),
    ];

    for (case, template, performed) in rows {
        let (status, answered) = emulator.render(template, &task, &role).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the call must be served, got {status} with {answered}"
        );
        let errors = answered
            .get("Errors")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: Errors is always reported, got {answered}"))
            .clone();
        if performed {
            assert!(
                errors.is_empty(),
                "case {case:?}: the worker-UI surface must render, got {errors:?}"
            );
            assert_eq!(
                answered.get("RenderedContent").and_then(Value::as_str),
                Some("<p>p</p><li>a</li><li>b</li>[p]"),
                "case {case:?}: expected the rendered content, got {answered}"
            );
            continue;
        }
        let reported = errors
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: expected the refused construct, got {answered}"));
        assert_eq!(
            reported.get("Code").and_then(Value::as_str),
            Some(RENDER_BOUND_CODE),
            "case {case:?}: expected the render bound's own code, got {reported}"
        );
        assert_eq!(
            answered.get("RenderedContent").and_then(Value::as_str),
            Some(""),
            "case {case:?}: a template that was not performed claims no content, got {answered}"
        );
    }
}

/// RULE: a `HumanTaskUiArn` names a worker UI this account holds, so an ARN nothing answers to
/// is the modelled `ResourceNotFound` naming it — never content rendered from a template the
/// service invented.
///
/// The rows span the ARN's form: the two Regions a worker UI ARN may name, and a name nothing
/// holds in either.
#[tokio::test]
async fn a_named_worker_ui_this_account_does_not_hold_is_not_found() {
    let emulator = Emulator::new();
    let role = emulator
        .given_role("setup", "ui-named", SERVICE_PRINCIPAL, Vec::new())
        .await;

    for (case, arn) in [
        (
            "a worker UI of the signed Region",
            format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:human-task-ui/reviewers"),
        ),
        (
            "a worker UI of another Region",
            format!("arn:aws:sagemaker:eu-west-1:{ACCOUNT}:human-task-ui/reviewers"),
        ),
    ] {
        let (status, answered) = emulator
            .json(
                "sagemaker",
                "SageMaker",
                "RenderUiTemplate",
                &json!({
                    "HumanTaskUiArn": arn,
                    "Task": { "Input": "{}" },
                    "RoleArn": role,
                }),
            )
            .await;
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, RESOURCE_NOT_FOUND),
            "case {case:?}: expected the modelled not-found, got {status} with {answered}"
        );
        let refusal = message(&answered);
        assert!(
            refusal.contains(&arn),
            "case {case:?}: the refusal must name the ARN the request sent, got {refusal:?}"
        );
    }
}
