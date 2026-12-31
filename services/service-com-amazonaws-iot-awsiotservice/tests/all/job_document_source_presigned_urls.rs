// SPDX-License-Identifier: CC0-1.0

//! The JOB DOCUMENT behind `CreateJob`, end to end over the wire, with AWS IoT, Amazon S3
//! and IAM mounted on ONE engine — the shape `core/router/src/lib.rs` mounts them in — so
//! the object a `documentSource` names is an object staged with `PutObject` and the role a
//! `presignedUrlConfig` names is a role `CreateRole` created.
//!
//! The rules asserted here:
//!
//! * a job document is READ before any of it is deployed: a placeholder the document opens
//!   and never closes is refused (HTTP 400 `InvalidRequestException`, "One or more
//!   parameters or placeholders are not terminated."), and so is a pre-signed-URL
//!   placeholder naming an S3 object the job's `presignedUrlConfig.roleArn` may not read
//!   ("Permission denied when attempting to use role … to access s3 url ….") — and a
//!   refused create leaves NO job behind, so `DescribeJob` then answers 404;
//! * "an S3 link, or S3 object URL, to the job document" is FETCHED: a job created from a
//!   `documentSource` holds the content of that object, which `GetJobDocument` reports and
//!   which the device-facing execution of every targeted thing carries;
//! * the copy a DEVICE is handed resolves every pre-signed-URL placeholder into a URL for
//!   the object it names — signed, addressed at this emulator — so no `${` is left in it.
//!
//! The tables span what the rules generalise over rather than one recorded request: how
//! the document is supplied (inline and through a link), the spelling of the placeholder
//! (`s3-presigned-url` and `s3-presigned-url-v2`), the spelling of the S3 URL inside it
//! (path-style, virtual-hosted and `s3://`), which object the placeholder names (one the
//! role may read and one it may not), and where in the document the malformed placeholder
//! sits.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::state::job_document::{
    presigned_url_permission_denied_message, UNTERMINATED_PLACEHOLDER_MESSAGE,
};
use service_com_amazonaws_iot_awsiotservice::state::{job_execution_store, missing_job_message};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

// The `awsQuery` form encoding and the XML element reader the IAM setup below needs already
// exist in this one test binary, so they are called rather than copied.
use crate::topic_rule_kinesis_action::{form_encode, xml_text};

/// The Region every call below is signed for. Amazon S3 places a bucket created with no
/// `LocationConstraint` in us-east-1, which is also the Region IoT serves a request in, so
/// one Region label serves every call here.
const REGION: &str = "us-east-1";

/// The bucket the staged job documents and artifacts live in.
const BUCKET: &str = "iot-job-artifacts";

/// The artifact key the job role is granted `s3:GetObject` on.
const GRANTED_KEY: &str = "firmware/granted.bin";

/// The artifact key the job role is NOT granted `s3:GetObject` on — the same bucket, so
/// the grant is known to be in effect and only this key is withheld.
const WITHHELD_KEY: &str = "firmware/withheld.bin";

/// The thing every job below targets.
const THING_NAME: &str = "flash-target";

/// The IAM query-protocol API version every setup call below carries.
const IAM_API_VERSION: &str = "2010-05-08";

/// The role name the jobs below name in `presignedUrlConfig`.
const JOB_ROLE: &str = "iot-job-url-reader";

/// The service principal AWS IoT assumes a job's pre-signed URL role as.
const SERVICE_PRINCIPAL: &str = "iot.amazonaws.com";

/// The modelled error a refused create carries (`@httpError 400`).
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";

/// The modelled error a read of a job nothing created carries (`@httpError 404`).
const RESOURCE_NOT_FOUND_EXCEPTION: &str = "ResourceNotFoundException";

/// AWS IoT, Amazon S3 and IAM on ONE shared engine, behind the real router.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These tests exercise handler behaviour, not request signing.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router, engine }
    }

    /// One request through the real router, claimed by the service its credential scope
    /// names.
    async fn send(
        &self,
        method: &str,
        path: &str,
        signing_name: &str,
        content_type: &str,
        body: Vec<u8>,
    ) -> Reply {
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://{signing_name}.{REGION}.amazonaws.com{path}"))
            .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDTESTIOT/20260101/{REGION}/{signing_name}/aws4_request, \
                     SignedHeaders=host, Signature=0000"
                ),
            )
            .header("content-type", content_type)
            .body(bytes::Bytes::from(body))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        Reply {
            status,
            raw: response.into_body(),
        }
    }

    /// One IoT control-plane call: restJson1, the body carrying the operation's members.
    async fn iot(&self, method: &str, path: &str, body: Option<&Value>) -> Reply {
        let payload = body.map_or_else(Vec::new, |value| {
            serde_json::to_vec(value).expect("a request body serializes")
        });
        self.send(method, path, "iot", "application/json", payload)
            .await
    }

    /// One IAM call over the awsQuery protocol, answered with its XML body.
    async fn iam(&self, action: &str, parameters: &[(&str, &str)]) -> String {
        let mut body = format!("Action={action}&Version={IAM_API_VERSION}");
        for (name, value) in parameters {
            body.push('&');
            body.push_str(&form_encode(name));
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let reply = self
            .send(
                "POST",
                "/",
                "iam",
                "application/x-www-form-urlencoded",
                body.into_bytes(),
            )
            .await;
        assert_eq!(
            reply.status,
            200,
            "setup: IAM {action} answered {} with {}",
            reply.status,
            reply.text()
        );
        reply.text()
    }

    /// `PUT /<bucket>` — `CreateBucket`.
    async fn given_bucket(&self) {
        let reply = self
            .send("PUT", &format!("/{BUCKET}"), "s3", "application/xml", Vec::new())
            .await;
        assert_eq!(
            reply.status,
            200,
            "setup: the artifact bucket must be created, got {} {}",
            reply.status,
            reply.text()
        );
    }

    /// `PUT /<bucket>/<key>` — `PutObject` — staging `contents` at `key`.
    async fn given_object(&self, key: &str, contents: &str) {
        let reply = self
            .send(
                "PUT",
                &format!("/{BUCKET}/{key}"),
                "s3",
                "application/octet-stream",
                contents.as_bytes().to_vec(),
            )
            .await;
        assert_eq!(
            reply.status,
            200,
            "setup: the object {key} must be staged, got {} {}",
            reply.status,
            reply.text()
        );
    }

    /// The role every job below names: trusted by AWS IoT, granted `s3:GetObject` on
    /// [`GRANTED_KEY`] and on nothing else. Answered with the ARN IAM persisted.
    async fn given_job_role(&self) -> String {
        let trust = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": { "Service": SERVICE_PRINCIPAL },
                "Action": "sts:AssumeRole",
            }],
        })
        .to_string();
        let created = self
            .iam(
                "CreateRole",
                &[("RoleName", JOB_ROLE), ("AssumeRolePolicyDocument", &trust)],
            )
            .await;
        let arn = xml_text(&created, "Arn")
            .unwrap_or_else(|| panic!("setup: CreateRole reported no Arn: {created}"));
        let document = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Action": "s3:GetObject",
                "Resource": format!("arn:aws:s3:::{BUCKET}/{GRANTED_KEY}"),
            }],
        })
        .to_string();
        self.iam(
            "PutRolePolicy",
            &[
                ("RoleName", JOB_ROLE),
                ("PolicyName", "job-artifacts"),
                ("PolicyDocument", &document),
            ],
        )
        .await;
        arn
    }

    /// `POST /things/{thingName}` — `CreateThing` — answered with the thing's ARN, which is
    /// what a job targets.
    async fn given_thing(&self) -> String {
        let created = self
            .iot("POST", &format!("/things/{THING_NAME}"), Some(&json!({})))
            .await;
        assert_eq!(
            created.status,
            200,
            "setup: CreateThing answered {} with {}",
            created.status,
            created.text()
        );
        created
            .member("thingArn")
            .unwrap_or_else(|| panic!("setup: CreateThing reported no thingArn: {}", created.text()))
    }

    /// `PUT /jobs/{jobId}` — `CreateJob`.
    async fn create_job(&self, job_id: &str, body: &Value) -> Reply {
        self.iot("PUT", &format!("/jobs/{job_id}"), Some(body)).await
    }

    /// `GET /jobs/{jobId}` — `DescribeJob`, the reader that proves a refused create left no
    /// job behind.
    async fn describe_job(&self, job_id: &str) -> Reply {
        self.iot("GET", &format!("/jobs/{job_id}"), None).await
    }

    /// `GET /jobs/{jobId}/job-document?beforeSubstitution=true` — `GetJobDocument`, the
    /// reader that proves the document a link named was fetched.
    async fn job_document(&self, job_id: &str) -> Reply {
        self.iot(
            "GET",
            &format!("/jobs/{job_id}/job-document?beforeSubstitution=true"),
            None,
        )
        .await
    }

    /// The document the DEVICE-facing execution of `THING_NAME` carries for `job_id`: the
    /// copy the IoT Jobs data plane serves, read out of the store both planes share.
    fn device_document(&self, job_id: &str) -> Option<String> {
        let store = job_execution_store(&*self.engine).expect("the shared job-execution store");
        let store = store.lock();
        store
            .executions_for(THING_NAME)
            .iter()
            .find(|record| record.job_id == job_id)
            .and_then(|record| record.job_document.clone())
    }
}

/// A dispatched response, reduced to what the assertions read.
struct Reply {
    status: u16,
    raw: bytes::Bytes,
}

impl Reply {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.raw).to_string()
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.raw)
            .unwrap_or_else(|error| panic!("a response body is JSON ({error}): {}", self.text()))
    }

    /// One string member of the answer, or `None` when the answer carries none.
    fn member(&self, name: &str) -> Option<String> {
        self.json()[name].as_str().map(str::to_string)
    }

    fn error_code(&self) -> String {
        self.json()["__type"]
            .as_str()
            .unwrap_or_else(|| panic!("no __type in {}", self.text()))
            .to_string()
    }
}

/// A pre-signed-URL placeholder naming `s3_url`, written with `opener` — the two spellings
/// of the form AWS IoT's job-document substitution admits.
fn placeholder(opener: &str, s3_url: &str) -> String {
    format!("{opener}{s3_url}}}")
}

/// The path-style Amazon S3 object URL of `key`, the spelling
/// `CreateJobRequest$documentSource` documents.
fn path_style_url(key: &str) -> String {
    format!("https://s3.{REGION}.amazonaws.com/{BUCKET}/{key}")
}

/// The virtual-hosted Amazon S3 object URL of `key`.
fn virtual_hosted_url(key: &str) -> String {
    format!("https://{BUCKET}.s3.{REGION}.amazonaws.com/{key}")
}

/// RULE: a job document naming an S3 object that the job's `presignedUrlConfig.roleArn` may
/// not read is refused, and nothing is written — so no job exists afterwards.
#[tokio::test]
async fn a_placeholder_outside_the_role_policy_is_refused_and_creates_no_job() {
    let emulator = Emulator::new();
    emulator.given_bucket().await;
    emulator.given_object(GRANTED_KEY, "granted-bytes").await;
    emulator.given_object(WITHHELD_KEY, "withheld-bytes").await;
    let role_arn = emulator.given_job_role().await;
    let thing_arn = emulator.given_thing().await;

    // The granted key alone IS accepted, so the grant is known to be in effect and only the
    // withheld key is what a refusal below is about.
    let granted_document = json!({
        "files": { "a": placeholder("${aws:iot:s3-presigned-url-v2:", &path_style_url(GRANTED_KEY)) },
    })
    .to_string();
    emulator
        .given_object("jobs/granted.json", &granted_document)
        .await;
    let accepted = emulator
        .create_job(
            "granted-only",
            &json!({
                "targets": [thing_arn],
                "targetSelection": "SNAPSHOT",
                "documentSource": virtual_hosted_url("jobs/granted.json"),
                "presignedUrlConfig": { "roleArn": role_arn, "expiresInSec": 600 },
            }),
        )
        .await;
    assert_eq!(
        accepted.status,
        200,
        "the document limited to the granted key must be accepted, got {} {}",
        accepted.status,
        accepted.text()
    );

    // The rows differ along the spelling of the placeholder, the spelling of the S3 URL
    // inside it, how the document reaches the create (a link and inline), and whether the
    // withheld object is the only one named or one of several.
    let rows: [(&str, &str, String, bool); 5] = [
        (
            "a v2 placeholder naming the withheld key path-style",
            "${aws:iot:s3-presigned-url-v2:",
            path_style_url(WITHHELD_KEY),
            true,
        ),
        (
            "the original spelling of the placeholder",
            "${aws:iot:s3-presigned-url:",
            path_style_url(WITHHELD_KEY),
            true,
        ),
        (
            "a virtual-hosted S3 URL",
            "${aws:iot:s3-presigned-url-v2:",
            virtual_hosted_url(WITHHELD_KEY),
            true,
        ),
        (
            "an s3:// URL",
            "${aws:iot:s3-presigned-url-v2:",
            format!("s3://{BUCKET}/{WITHHELD_KEY}"),
            true,
        ),
        (
            "a document handed to the create inline",
            "${aws:iot:s3-presigned-url-v2:",
            path_style_url(WITHHELD_KEY),
            false,
        ),
    ];

    for (index, (case, opener, s3_url, through_a_link)) in rows.iter().enumerate() {
        let job_id = format!("withheld-{index}");
        // Both objects are named, as a real fleet document names every file it deploys, so
        // the refusal has to pick out the one the role may not read.
        let document = json!({
            "files": {
                "granted": placeholder(opener, &path_style_url(GRANTED_KEY)),
                "withheld": placeholder(opener, s3_url),
            },
        })
        .to_string();
        let mut body = json!({
            "targets": [thing_arn.clone()],
            "targetSelection": "SNAPSHOT",
            "presignedUrlConfig": { "roleArn": role_arn.clone(), "expiresInSec": 600 },
        });
        if *through_a_link {
            let key = format!("jobs/{job_id}.json");
            emulator.given_object(&key, &document).await;
            body["documentSource"] = json!(path_style_url(&key));
        } else {
            body["document"] = json!(document);
        }

        let refused = emulator.create_job(&job_id, &body).await;
        assert_eq!(
            refused.status,
            400,
            "case {case:?}: expected the create to be refused 400, got {} body {}",
            refused.status,
            refused.text()
        );
        assert_eq!(
            refused.error_code(),
            INVALID_REQUEST_EXCEPTION,
            "case {case:?}: got {}",
            refused.text()
        );
        assert_eq!(
            refused.member("message"),
            Some(presigned_url_permission_denied_message(&role_arn, s3_url)),
            "case {case:?}: got {}",
            refused.text()
        );

        // Nothing was written, so the job does not exist.
        let read = emulator.describe_job(&job_id).await;
        assert_eq!(
            read.status,
            404,
            "case {case:?}: a refused create leaves no job, got {} body {}",
            read.status,
            read.text()
        );
        assert_eq!(
            read.error_code(),
            RESOURCE_NOT_FOUND_EXCEPTION,
            "case {case:?}: got {}",
            read.text()
        );
        assert_eq!(
            read.member("message"),
            Some(missing_job_message(&job_id)),
            "case {case:?}: got {}",
            read.text()
        );
        assert_eq!(
            emulator.device_document(&job_id),
            None,
            "case {case:?}: a refused create queues no execution for the targeted thing"
        );
    }
}

/// RULE: a job document that opens a substitution placeholder it never closes is malformed,
/// so the create is refused and nothing is written.
#[tokio::test]
async fn an_unterminated_placeholder_is_refused_and_creates_no_job() {
    let emulator = Emulator::new();
    emulator.given_bucket().await;
    emulator.given_object(GRANTED_KEY, "granted-bytes").await;
    let role_arn = emulator.given_job_role().await;
    let thing_arn = emulator.given_thing().await;

    let granted = path_style_url(GRANTED_KEY);
    // The rows differ along which placeholder form is left open, where in the document it
    // sits, and how the document reaches the create.
    let rows: [(&str, String, bool); 5] = [
        (
            "an unterminated v2 pre-signed URL placeholder, through a link",
            format!(r#"{{"bundleUrl":"${{aws:iot:s3-presigned-url-v2:{granted}"}}"#),
            true,
        ),
        (
            "an unterminated v2 pre-signed URL placeholder, inline",
            format!(r#"{{"bundleUrl":"${{aws:iot:s3-presigned-url-v2:{granted}"}}"#),
            false,
        ),
        (
            "an unterminated placeholder in the original spelling",
            format!(r#"{{"bundleUrl":"${{aws:iot:s3-presigned-url:{granted}"}}"#),
            true,
        ),
        (
            "an unterminated documentParameters placeholder",
            r#"{"version":"${aws:iot:parameter:release"}"#.to_string(),
            true,
        ),
        (
            "a closed placeholder followed by an unterminated one",
            format!(
                r#"{{"a":"${{aws:iot:s3-presigned-url-v2:{granted}}}","b":"${{aws:iot:parameter:release"}}"#
            ),
            true,
        ),
    ];

    for (index, (case, document, through_a_link)) in rows.iter().enumerate() {
        let job_id = format!("unterminated-{index}");
        let mut body = json!({
            "targets": [thing_arn.clone()],
            "targetSelection": "SNAPSHOT",
            "presignedUrlConfig": { "roleArn": role_arn.clone(), "expiresInSec": 300 },
        });
        if *through_a_link {
            let key = format!("jobs/{job_id}.json");
            emulator.given_object(&key, document).await;
            body["documentSource"] = json!(path_style_url(&key));
        } else {
            body["document"] = json!(document);
        }

        let refused = emulator.create_job(&job_id, &body).await;
        assert_eq!(
            refused.status,
            400,
            "case {case:?}: expected the create to be refused 400, got {} body {}",
            refused.status,
            refused.text()
        );
        assert_eq!(
            refused.error_code(),
            INVALID_REQUEST_EXCEPTION,
            "case {case:?}: got {}",
            refused.text()
        );
        assert_eq!(
            refused.member("message").as_deref(),
            Some(UNTERMINATED_PLACEHOLDER_MESSAGE),
            "case {case:?}: got {}",
            refused.text()
        );
        assert_eq!(
            emulator.describe_job(&job_id).await.status,
            404,
            "case {case:?}: a refused create leaves no job behind"
        );
        assert_eq!(
            emulator.device_document(&job_id),
            None,
            "case {case:?}: a refused create queues no execution for the targeted thing"
        );
    }

    // The same document with the closing brace ADDED is accepted, so what the rows above
    // refuse is the missing terminator and nothing else.
    let closed = format!(r#"{{"bundleUrl":"${{aws:iot:s3-presigned-url-v2:{granted}}}"}}"#);
    emulator.given_object("jobs/closed.json", &closed).await;
    let accepted = emulator
        .create_job(
            "terminated",
            &json!({
                "targets": [thing_arn],
                "targetSelection": "SNAPSHOT",
                "documentSource": path_style_url("jobs/closed.json"),
                "presignedUrlConfig": { "roleArn": role_arn, "expiresInSec": 300 },
            }),
        )
        .await;
    assert_eq!(
        accepted.status,
        200,
        "the same document with its placeholder closed must be accepted, got {} {}",
        accepted.status,
        accepted.text()
    );
}

/// RULE: a job created from a `documentSource` holds the content of the object that link
/// names, and the copy its devices are handed carries a pre-signed download URL for every
/// object a placeholder names — so nothing of the placeholder syntax is left in it.
#[tokio::test]
async fn a_document_source_is_fetched_and_reaches_the_targeted_device() {
    let emulator = Emulator::new();
    emulator.given_bucket().await;
    emulator.given_object(GRANTED_KEY, "granted-bytes").await;
    let role_arn = emulator.given_job_role().await;
    let thing_arn = emulator.given_thing().await;

    let granted = path_style_url(GRANTED_KEY);
    // The rows differ along the shape of the document (plain JSON and one carrying a
    // placeholder), the spelling of the placeholder, the spelling of the link that names
    // the document, and how many placeholders the document carries.
    let rows: [(&str, String, &str, usize); 4] = [
        (
            "a plain document, no placeholder at all",
            json!({ "operation": "reboot", "batch": BUCKET }).to_string(),
            "path-style",
            0,
        ),
        (
            "one v2 pre-signed URL placeholder",
            format!(r#"{{"files":{{"a":"${{aws:iot:s3-presigned-url-v2:{granted}}}"}}}}"#),
            "path-style",
            1,
        ),
        (
            "one placeholder in the original spelling, named virtual-hosted",
            format!(r#"{{"files":{{"a":"${{aws:iot:s3-presigned-url:{granted}}}"}}}}"#),
            "virtual-hosted",
            1,
        ),
        (
            "two placeholders naming the same object",
            format!(
                r#"{{"files":{{"a":"${{aws:iot:s3-presigned-url-v2:{granted}}}","b":"${{aws:iot:s3-presigned-url-v2:{granted}}}"}}}}"#
            ),
            "path-style",
            2,
        ),
    ];

    for (index, (case, document, spelling, placeholders)) in rows.iter().enumerate() {
        let job_id = format!("source-{index}");
        let key = format!("jobs/{job_id}.json");
        emulator.given_object(&key, document).await;
        let link = match *spelling {
            "virtual-hosted" => virtual_hosted_url(&key),
            _ => path_style_url(&key),
        };
        let created = emulator
            .create_job(
                &job_id,
                &json!({
                    "targets": [thing_arn.clone()],
                    "targetSelection": "SNAPSHOT",
                    "documentSource": link,
                    "presignedUrlConfig": { "roleArn": role_arn.clone(), "expiresInSec": 600 },
                }),
            )
            .await;
        assert_eq!(
            created.status,
            200,
            "case {case:?}: the create must be accepted, got {} body {}",
            created.status,
            created.text()
        );

        // The job HOLDS the object's content: the document as authored, placeholders and
        // all, which is the pre-substitution view a reader asks for.
        let read = emulator.job_document(&job_id).await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: GetJobDocument answered {} with {}",
            read.status,
            read.text()
        );
        assert_eq!(
            read.member("document").as_deref(),
            Some(document.as_str()),
            "case {case:?}: expected the fetched object's content, got {}",
            read.text()
        );

        // The DEVICE's copy is the resolved one: every placeholder is now a signed URL
        // addressed at this emulator, so nothing of the syntax is left for the device to
        // interpret.
        let handed = emulator.device_document(&job_id).unwrap_or_else(|| {
            panic!("case {case:?}: the targeted thing's execution carries no job document")
        });
        assert!(
            !handed.contains("${"),
            "case {case:?}: the device's copy must carry no unresolved placeholder, got {handed:?}"
        );
        let signed = handed.matches("X-Amz-Signature=").count();
        assert_eq!(
            signed, *placeholders,
            "case {case:?}: expected {placeholders} signed download URL(s) in the device's \
             copy, got {signed} in {handed:?}"
        );
        if *placeholders == 0 {
            assert_eq!(
                handed,
                document.as_str(),
                "case {case:?}: a document with no placeholder reaches the device as written"
            );
        } else {
            assert!(
                handed.contains(&format!("/{BUCKET}/{GRANTED_KEY}")),
                "case {case:?}: the minted URL must address the object the placeholder \
                 named, got {handed:?}"
            );
        }
    }
}
