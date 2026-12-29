// SPDX-License-Identifier: CC0-1.0

//! WHAT the artifact-store credentials a job worker is handed may do: the artifacts of the
//! job it was handed them for, and nothing else in the bucket those artifacts live in.
//!
//! RULE: the temporary credentials CodePipeline serves a job worker
//! (`JobData$artifactCredentials`, "temporary credentials that are issued by Amazon Web
//! Services Secure Token Service" which "can be used to access input and output artifacts in
//! the S3 bucket used to store artifact for the pipeline") are a session SCOPED to exactly
//! those artifact objects: the reads and writes of the job's own artifacts are served with
//! them, and every other call they sign in that bucket — a read of the pipeline's own source
//! object, of another object, of another pipeline's artifact, a delete, a listing — is
//! refused HTTP 403 `AccessDenied` in the sentence IAM words for a request no session policy
//! allows.
//!
//! The rows differ along what that rule generalises over: which object the call addresses
//! (the job's own input artifact, the object it is to write, the pipeline's source object,
//! an unrelated object of the same bucket, another pipeline's artifact, the bucket itself)
//! and which action it performs (a read, a write, a delete, a listing). The recorded case —
//! a read of the pipeline's own source object with the job's credentials — is one row of it.
//!
//! CodePipeline, Amazon S3 and the token service are mounted on one engine the way the
//! router mounts every service, so the job really is dispatched by the execution plane, the
//! artifact really is in the object store, and the principal a refusal names is the one
//! `sts:GetCallerIdentity` reports for the credential the call was signed with.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_codepipeline_codepipeline_20150709::ops::types::ActionTypeId;
use service_com_amazonaws_codepipeline_codepipeline_20150709::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix OPERATIONS.md records for this service.
const TARGET_PREFIX: &str = "CodePipeline_20150709";

/// The Region every call of this suite is signed for.
const REGION: &str = "us-east-1";

/// The version of the token service's API an awsQuery request names
/// (`com.amazonaws.sts#AWSSecurityTokenServiceV20110615`).
const STS_API_VERSION: &str = "2011-06-15";

/// A `roleArn` satisfying `RoleArn`'s modelled pattern. IAM is not mounted here, so
/// `CreatePipeline`'s role check has no answer and the declaration is accepted.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/service-role/cp";

/// The access key id the account's OWN calls of this suite sign with: a key no store holds,
/// which the emulator resolves to the account's own published credential.
const ACCOUNT_KEY_ID: &str = "AKIDEXAMPLE";

/// The code Amazon S3 answers an authorization refusal with, and the status it carries
/// (Amazon S3 "Error responses": `AccessDenied`, HTTP 403).
const ACCESS_DENIED: &str = "AccessDenied";
/// See [`ACCESS_DENIED`].
const ACCESS_DENIED_STATUS: u16 = 403;

/// The bucket that is both the pipeline's source bucket and its artifact store — one store
/// holding the objects a client put there and the artifacts the pipeline produces, which is
/// what makes the scope of a job's credentials observable at all.
const STORE: &str = "pipeline-artifact-store";

/// The key of the object the pipeline's source action reads: a client's own object, which is
/// NOT the artifact the source action copies it into.
const SOURCE_KEY: &str = "drop/payload.zip";

/// The key of an object of the same bucket that has nothing to do with the pipeline.
const UNRELATED_KEY: &str = "other/unrelated.txt";

/// How long a wait for a condition the clock owes gives up after — a generous ceiling at
/// which the test reports what it last saw, not a schedule anything is timed against.
const WAIT: Duration = Duration::from_secs(60);

/// How often such a wait looks again.
const LOOK: Duration = Duration::from_millis(50);

/// One emulator: the shared engine with CodePipeline, S3 and the token service on it, and
/// the router that dispatches to all three.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        router.register_service(
            service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        // The key an artifact store declares is a key of the KMS service, and the objects
        // the store holds are encrypted under it, so without KMS mounted there is no key
        // for an artifact's encryption — or for the decision about opening it — to come
        // from.
        router.register_service(
            service_com_amazonaws_kms_trentservice::EmulatedService::new(Arc::clone(&engine)),
        );
        Self { router }
    }

    /// One CodePipeline operation, as its status and parsed body.
    async fn cp(&self, operation: &str, body: &Value) -> (u16, Value) {
        let authorization = format!(
            "AWS4-HMAC-SHA256 \
             Credential={ACCOUNT_KEY_ID}/20260101/{REGION}/codepipeline/aws4_request, \
             SignedHeaders=host, Signature=00"
        );
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://codepipeline.{REGION}.amazonaws.com/"))
            .header("host", format!("codepipeline.{REGION}.amazonaws.com"))
            .header("authorization", authorization)
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
            .body(bytes::Bytes::from(body.to_string()))
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = response.into_body();
        let parsed = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&body).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One CodePipeline operation that must succeed.
    async fn ok(&self, operation: &str, body: &Value) -> Value {
        let (status, response) = self.cp(operation, body).await;
        assert_eq!(
            status, 200,
            "{operation}: expected HTTP 200, got {status} with {response}"
        );
        response
    }

    /// One Amazon S3 request, path style, signed with `access_key_id`: which principal a
    /// request speaks for is read off the credential it presents, so this is how the suite
    /// makes an object call as the holder of the credentials a job was served.
    async fn s3_as(
        &self,
        access_key_id: &str,
        method: &str,
        path: &str,
        body: &[u8],
    ) -> (u16, Vec<u8>) {
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/s3/aws4_request, \
             SignedHeaders=host, Signature=00"
        );
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://s3.{REGION}.amazonaws.com{path}"))
            .header("host", format!("s3.{REGION}.amazonaws.com"))
            .header("authorization", authorization)
            .body(bytes::Bytes::copy_from_slice(body))
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let (parts, body) = response.into_parts();
        (parts.status.as_u16(), body.to_vec())
    }

    /// One Amazon S3 request as `access_key_id`, answering the status and the response
    /// HEADERS — which is where S3 reports the server-side encryption an object carries.
    async fn head_as(&self, access_key_id: &str, path: &str) -> (u16, http::HeaderMap) {
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/s3/aws4_request, \
             SignedHeaders=host, Signature=00"
        );
        let request = http::Request::builder()
            .method("HEAD")
            .uri(format!("https://s3.{REGION}.amazonaws.com{path}"))
            .header("host", format!("s3.{REGION}.amazonaws.com"))
            .header("authorization", authorization)
            .body(bytes::Bytes::new())
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let (parts, _) = response.into_parts();
        (parts.status.as_u16(), parts.headers)
    }

    /// Call one KMS operation that must succeed.
    ///
    /// KMS speaks `awsJson1_1` under the `TrentService` target prefix
    /// (`smithy_query query="service_info"` of the KMS model -> `service: TrentService`,
    /// `protocols: [awsJson1_1]`).
    async fn kms(&self, operation: &str, body: &Value) -> Value {
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential={ACCOUNT_KEY_ID}/20260101/{REGION}/kms/aws4_request, \
             SignedHeaders=host, Signature=00"
        );
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://kms.{REGION}.amazonaws.com/"))
            .header("host", format!("kms.{REGION}.amazonaws.com"))
            .header("authorization", authorization)
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("TrentService.{operation}"))
            .body(bytes::Bytes::from(body.to_string()))
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = response.into_body();
        let parsed: Value = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&body).unwrap_or(Value::Null)
        };
        assert_eq!(
            status, 200,
            "{operation}: expected HTTP 200, got {status} with {parsed}"
        );
        parsed
    }

    /// Create a versioned bucket — what a CodePipeline source and artifact bucket is.
    async fn bucket(&self, name: &str) {
        let (status, body) = self
            .s3_as(ACCOUNT_KEY_ID, "PUT", &format!("/{name}"), b"")
            .await;
        assert_eq!(
            status,
            200,
            "the bucket {name:?} must be created, got {status} with {}",
            String::from_utf8_lossy(&body)
        );
        let (status, body) = self
            .s3_as(
                ACCOUNT_KEY_ID,
                "PUT",
                &format!("/{name}?versioning"),
                b"<VersioningConfiguration><Status>Enabled</Status></VersioningConfiguration>",
            )
            .await;
        assert_eq!(
            status,
            200,
            "versioning must be enabled on {name:?}, got {status} with {}",
            String::from_utf8_lossy(&body)
        );
    }

    /// Write one object with the account's own credential.
    async fn put_object(&self, bucket: &str, key: &str, body: &[u8]) {
        let (status, answered) = self
            .s3_as(ACCOUNT_KEY_ID, "PUT", &format!("/{bucket}/{key}"), body)
            .await;
        assert_eq!(
            status,
            200,
            "writing s3://{bucket}/{key} must succeed, got {status} with {}",
            String::from_utf8_lossy(&answered)
        );
    }

    /// Register a custom action type and answer the `ActionTypeId` it is identified by.
    async fn register(&self, provider: &str) -> ActionTypeId {
        self.ok(
            "CreateCustomActionType",
            &json!({
                "category": "Build",
                "provider": provider,
                "version": "1",
                "inputArtifactDetails": {"minimumCount": 0, "maximumCount": 5},
                "outputArtifactDetails": {"minimumCount": 0, "maximumCount": 5},
            }),
        )
        .await;
        ActionTypeId {
            category: "Build".to_string(),
            owner: "Custom".to_string(),
            provider: provider.to_string(),
            version: "1".to_string(),
        }
    }

    /// Poll until a job of `action_type` is handed out, or give up after [`WAIT`].
    async fn poll_until_job(&self, action_type: &ActionTypeId) -> Value {
        let body = json!({"actionTypeId": action_type_json(action_type)});
        let deadline = Instant::now() + WAIT;
        loop {
            let response = self.ok("PollForJobs", &body).await;
            let job = response["jobs"].as_array().and_then(|jobs| jobs.first());
            if let Some(job) = job {
                return job.clone();
            }
            assert!(
                Instant::now() < deadline,
                "no job was handed out within {WAIT:?}; last answer {response}"
            );
            tokio::time::sleep(LOOK).await;
        }
    }

    /// The ARN `sts:GetCallerIdentity` reports for the credentials `access_key_id` belongs
    /// to: the principal the emulator says they speak for, and the one a refusal of a
    /// request they signed has to name.
    async fn principal_of(&self, access_key_id: &str) -> String {
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/sts/aws4_request, \
             SignedHeaders=host, Signature=00"
        );
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://sts.{REGION}.amazonaws.com/"))
            .header("host", format!("sts.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-www-form-urlencoded")
            .header("authorization", authorization)
            .body(bytes::Bytes::from(format!(
                "Action=GetCallerIdentity&Version={STS_API_VERSION}"
            )))
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let document = String::from_utf8_lossy(response.body().as_ref()).to_string();
        assert_eq!(
            status, 200,
            "the vended credentials must resolve a caller identity, got {status} with \
             {document}"
        );
        let arn = element(&document, "Arn");
        assert!(
            !arn.is_empty(),
            "the caller identity must carry an Arn, got {document}"
        );
        arn
    }
}

/// An `ActionTypeId`'s four identifying fields, every one `@required`.
fn action_type_json(id: &ActionTypeId) -> Value {
    json!({
        "category": id.category,
        "owner": id.owner,
        "provider": id.provider,
        "version": id.version,
    })
}

/// The text of the first `<name>` element of an XML document, or the empty string when it
/// carries none. The awsQuery and restXml documents here are flat enough for this to be the
/// whole reading, and the entities XML escapes a message's own punctuation with are decoded,
/// so what this answers is the text the service wrote.
fn element(document: &str, name: &str) -> String {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let Some(start) = document.find(&open) else {
        return String::new();
    };
    let rest = &document[start + open.len()..];
    let Some(end) = rest.find(&close) else {
        return String::new();
    };
    rest[..end]
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// The whole sentence S3 refuses a request no session policy allows with: who was refused,
/// which IAM action, on which resource, and the clause naming the document that withheld the
/// grant (Amazon S3 "Error responses", and IAM's own published reason clause).
fn no_session_policy_allows(principal: &str, action: &str, resource: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: {action} on resource: \"{resource}\" \
         because no session policy allows the {action} action"
    )
}

/// The ARN a policy — and a refusal — names the object `key` of [`STORE`] by.
fn object_arn(key: &str) -> String {
    format!("arn:aws:s3:::{STORE}/{key}")
}

/// A pipeline whose S3 source action reads [`SOURCE_KEY`] of [`STORE`] into the artifact
/// `<name>Source`, and whose second stage hands that artifact to a CUSTOM action's worker,
/// which is to produce `<name>Build`. The artifact store is that same bucket, so the
/// pipeline's artifacts and the client's own objects share it.
fn pipeline(name: &str, action_type: &ActionTypeId) -> Value {
    json!({"pipeline": {
        "name": name,
        "roleArn": ROLE_ARN,
        "artifactStore": {"type": "S3", "location": STORE},
        "stages": [
            {
                "name": "Source",
                "actions": [{
                    "name": "Src",
                    "actionTypeId": {
                        "category": "Source", "owner": "AWS", "provider": "S3", "version": "1"
                    },
                    "configuration": {
                        "S3Bucket": STORE,
                        "S3ObjectKey": SOURCE_KEY,
                        "PollForSourceChanges": "false",
                    },
                    "outputArtifacts": [{"name": format!("{name}Source")}],
                }],
            },
            {
                "name": "Work",
                "actions": [{
                    "name": "Worker",
                    "actionTypeId": action_type_json(action_type),
                    "configuration": {"Command": "build"},
                    "inputArtifacts": [{"name": format!("{name}Source")}],
                    "outputArtifacts": [{"name": format!("{name}Build")}],
                }],
            },
        ],
    }})
}

/// One job a worker was handed: the credentials it was served, the principal they speak for,
/// and where its artifacts are.
struct Handed {
    access_key_id: String,
    principal: String,
    input_key: String,
    output_key: String,
}

/// Create `name`'s pipeline, wait for its custom action's job to be handed out, and read the
/// credentials and artifact locations it carries off the job.
async fn handed(emulator: &Emulator, name: &str, provider: &str) -> Handed {
    let action_type = emulator.register(provider).await;
    emulator
        .ok("CreatePipeline", &pipeline(name, &action_type))
        .await;
    let job = emulator.poll_until_job(&action_type).await;
    let data = &job["data"];
    let credentials = &data["artifactCredentials"];
    for member in ["accessKeyId", "secretAccessKey", "sessionToken"] {
        assert!(
            credentials[member]
                .as_str()
                .is_some_and(|value| !value.is_empty()),
            "case {name:?}: the job must carry a non-empty artifactCredentials.{member}, got \
             {job}"
        );
    }
    let key_of = |artifacts: &Value, which: &str| -> String {
        artifacts[0]["location"]["s3Location"]["objectKey"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {name:?}: the job must name its {which} artifact's key, got {job}")
            })
            .to_string()
    };
    let access_key_id = credentials["accessKeyId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    Handed {
        principal: emulator.principal_of(&access_key_id).await,
        access_key_id,
        input_key: key_of(&data["inputArtifacts"], "input"),
        output_key: key_of(&data["outputArtifacts"], "output"),
    }
}

/// One call outside the scope: what it addresses, the IAM action it performs, and the
/// resource a refusal of it names.
struct Refused {
    case: String,
    method: &'static str,
    path: String,
    action: &'static str,
    resource: String,
}

/// RULE: the artifact-store credentials a job worker is handed reach the artifacts of that
/// job and nothing else in the bucket holding them — every other call they sign is refused
/// 403 `AccessDenied` naming the session policy as the document that withheld the grant.
#[tokio::test]
async fn a_job_workers_credentials_reach_its_artifacts_and_nothing_else_of_the_store() {
    let emulator = Emulator::new();
    emulator.bucket(STORE).await;
    emulator
        .put_object(STORE, SOURCE_KEY, b"the bytes a client dropped")
        .await;
    emulator
        .put_object(STORE, UNRELATED_KEY, b"somebody else's object")
        .await;

    let first = handed(&emulator, "first", "FirstWorker").await;
    let second = handed(&emulator, "second", "SecondWorker").await;
    assert_ne!(
        first.access_key_id, second.access_key_id,
        "each execution is served a session of its own, got {:?} twice",
        first.access_key_id
    );
    assert!(
        first
            .principal
            .starts_with(&format!("arn:aws:sts::{}:", engine::emulator_account_id())),
        "the credentials must speak for a session of this account, got {:?}",
        first.principal
    );

    // What the credentials WERE vended for is served: the job's own input artifact reads
    // back, carrying the bytes the source action produced it from, and the object the job is
    // to write is written.
    let (status, served) = emulator
        .s3_as(
            &first.access_key_id,
            "GET",
            &format!("/{STORE}/{}", first.input_key),
            b"",
        )
        .await;
    assert_eq!(
        status,
        200,
        "case \"the job's own input artifact\": the credentials must be allowed the read they \
         were vended for, got {status} with {}",
        String::from_utf8_lossy(&served)
    );
    assert!(
        !served.is_empty(),
        "case \"the job's own input artifact\": expected the artifact's bytes, got none"
    );
    let (status, answered) = emulator
        .s3_as(
            &first.access_key_id,
            "PUT",
            &format!("/{STORE}/{}", first.output_key),
            b"what the worker produced",
        )
        .await;
    assert_eq!(
        status,
        200,
        "case \"the artifact the job is to produce\": the credentials must be allowed the \
         write they were vended for, got {status} with {}",
        String::from_utf8_lossy(&answered)
    );

    // Everything else in that same bucket is outside the session's scope.
    let rows = vec![
        Refused {
            // THE RECORDED CASE: the pipeline's own source object, which is not the artifact
            // the source action copied it into.
            case: "the pipeline's own source object".to_string(),
            method: "GET",
            path: format!("/{STORE}/{SOURCE_KEY}"),
            action: "s3:GetObject",
            resource: object_arn(SOURCE_KEY),
        },
        Refused {
            case: "an unrelated object of the same bucket".to_string(),
            method: "GET",
            path: format!("/{STORE}/{UNRELATED_KEY}"),
            action: "s3:GetObject",
            resource: object_arn(UNRELATED_KEY),
        },
        Refused {
            case: "a write of an unrelated object of the same bucket".to_string(),
            method: "PUT",
            path: format!("/{STORE}/{UNRELATED_KEY}"),
            action: "s3:PutObject",
            resource: object_arn(UNRELATED_KEY),
        },
        Refused {
            case: "another pipeline's input artifact".to_string(),
            method: "GET",
            path: format!("/{STORE}/{}", second.input_key),
            action: "s3:GetObject",
            resource: object_arn(&second.input_key),
        },
        Refused {
            case: "a delete of the job's own artifact".to_string(),
            method: "DELETE",
            path: format!("/{STORE}/{}", first.input_key),
            action: "s3:DeleteObject",
            resource: object_arn(&first.input_key),
        },
        Refused {
            case: "a listing of the artifact store".to_string(),
            method: "GET",
            path: format!("/{STORE}?list-type=2"),
            action: "s3:ListBucket",
            resource: format!("arn:aws:s3:::{STORE}"),
        },
    ];
    for row in rows {
        let (status, body) = emulator
            .s3_as(&first.access_key_id, row.method, &row.path, b"")
            .await;
        let document = String::from_utf8_lossy(&body).to_string();
        let case = &row.case;
        assert_eq!(
            (status, element(&document, "Code").as_str()),
            (ACCESS_DENIED_STATUS, ACCESS_DENIED),
            "case {case:?}: expected {ACCESS_DENIED_STATUS} {ACCESS_DENIED}, got {status} with \
             {document}"
        );
        assert_eq!(
            element(&document, "Message"),
            no_session_policy_allows(&first.principal, row.action, &row.resource),
            "case {case:?}: expected the session-policy refusal, got {document}"
        );
    }

    // Each job's own artifacts are still reachable with ITS own credentials, so what the
    // rows above prove is the scope and not a credential that can do nothing.
    let (status, served) = emulator
        .s3_as(
            &second.access_key_id,
            "GET",
            &format!("/{STORE}/{}", second.input_key),
            b"",
        )
        .await;
    assert_eq!(
        status,
        200,
        "case \"the other job's own input artifact\": its own credentials must read it, got \
         {status} with {}",
        String::from_utf8_lossy(&served)
    );

    // And the refusals are about the CREDENTIAL and not about the objects: the account's own
    // credential still reads every one of them.
    for key in [SOURCE_KEY, UNRELATED_KEY, first.input_key.as_str()] {
        let (status, served) = emulator
            .s3_as(ACCOUNT_KEY_ID, "GET", &format!("/{STORE}/{key}"), b"")
            .await;
        assert_eq!(
            status,
            200,
            "case {key:?}: the object must be there for a credential the scope does not \
             bound, got {status} with {}",
            String::from_utf8_lossy(&served)
        );
    }
}

/// The header S3 reports an object's server-side encryption algorithm in.
const SSE_HEADER: &str = "x-amz-server-side-encryption";

/// The header S3 reports the KMS key an object is encrypted under in.
const SSE_KEY_HEADER: &str = "x-amz-server-side-encryption-aws-kms-key-id";

/// The `ServerSideEncryption` value an object encrypted under a KMS key carries
/// (`smithy_query query="shape" shape="ServerSideEncryption"` of the S3 model ->
/// `AES256`, `aws:kms`, `aws:kms:dsse`, `AES256-HMAC-SHA256`).
const SSE_KMS: &str = "aws:kms";

/// The bytes the client's source object carries in the suite below, which are the bytes the
/// artifact the source action produces from it carries.
const PAYLOAD: &[u8] = b"the bytes the worker must be able to open";

/// Which FORM of key reference a declaration names the artifact store's key by.
///
/// The catalog is `EncryptionKey$id`'s own: "the ID used to identify the key. For an Amazon
/// Web Services KMS key, you can use the key ID, the key ARN, or the alias ARN"
/// (`smithy_query query="shape" shape="EncryptionKey"`). Every one of them names the SAME
/// key, which is the point of the rule under test.
#[derive(Debug, Clone, Copy)]
enum KeyReference {
    /// `arn:aws:kms:<region>:<account>:key/<key-id>` — the key itself.
    KeyArn,
    /// The bare key id.
    KeyId,
    /// `arn:aws:kms:<region>:<account>:alias/<name>` — THE RECORDED CASE.
    AliasArn,
}

/// One KMS key with an alias on it, in every spelling a declaration may name it by.
struct Key {
    key_arn: String,
    key_id: String,
    alias_arn: String,
}

impl Key {
    /// How a declaration naming this key by `reference` spells it.
    fn spelled(&self, reference: KeyReference) -> &str {
        match reference {
            KeyReference::KeyArn => &self.key_arn,
            KeyReference::KeyId => &self.key_id,
            KeyReference::AliasArn => &self.alias_arn,
        }
    }
}

/// Create a customer managed key with the alias `alias_name` on it, and answer every
/// spelling of it, each read back from KMS rather than built here.
async fn customer_managed_key(emulator: &Emulator, alias_name: &str) -> Key {
    let created = emulator
        .kms("CreateKey", &json!({"Description": "a pipeline artifact store"}))
        .await;
    let metadata = &created["KeyMetadata"];
    let key_arn = metadata["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("a created key reports its ARN, got {created}"))
        .to_string();
    let key_id = metadata["KeyId"]
        .as_str()
        .unwrap_or_else(|| panic!("a created key reports its id, got {created}"))
        .to_string();
    emulator
        .kms(
            "CreateAlias",
            &json!({"AliasName": alias_name, "TargetKeyId": key_id}),
        )
        .await;
    let listed = emulator.kms("ListAliases", &json!({"KeyId": key_id})).await;
    let alias_arn = listed["Aliases"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|alias| alias["AliasName"] == json!(alias_name))
        .and_then(|alias| alias["AliasArn"].as_str())
        .unwrap_or_else(|| panic!("the alias {alias_name} reports its ARN, got {listed}"))
        .to_string();
    Key {
        key_arn,
        key_id,
        alias_arn,
    }
}

/// RULE: the KMS grant on the artifact-store session CodePipeline hands a job worker names
/// the KEY the store's artifacts are encrypted under — the key the declaration's reference
/// resolves to — so the worker opens its input artifact whichever form
/// (`EncryptionKey$id`: key id, key ARN, alias ARN) that declaration named the key by.
///
/// The rows differ along that form, which is what the rule generalises over; the alias ARN is
/// the recorded case and the other two are the remaining forms the member documents.
#[tokio::test]
async fn a_job_workers_credentials_open_an_artifact_however_the_store_names_its_key() {
    let rows = [
        ("the key ARN", KeyReference::KeyArn),
        ("the key id", KeyReference::KeyId),
        ("the alias ARN", KeyReference::AliasArn),
    ];
    for (case, reference) in rows {
        let emulator = Emulator::new();
        emulator.bucket(STORE).await;
        emulator.put_object(STORE, SOURCE_KEY, PAYLOAD).await;
        let key = customer_managed_key(&emulator, "alias/pipeline-artifacts").await;

        let action_type = emulator.register("KeyFormWorker").await;
        let mut body = pipeline("keyed", &action_type);
        body["pipeline"]["artifactStore"]["encryptionKey"] =
            json!({"id": key.spelled(reference), "type": "KMS"});
        emulator.ok("CreatePipeline", &body).await;
        let job = emulator.poll_until_job(&action_type).await;
        let data = &job["data"];
        let access_key_id = data["artifactCredentials"]["accessKeyId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the job carries credentials, got {job}"))
            .to_string();
        let input_key = data["inputArtifacts"][0]["location"]["s3Location"]["objectKey"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the job names its input artifact, got {job}"))
            .to_string();

        // The artifact really is encrypted under the one key all three forms name, so the
        // read below is a read THROUGH that key and not of an unencrypted object.
        let (status, headers) = emulator
            .head_as(ACCOUNT_KEY_ID, &format!("/{STORE}/{input_key}"))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the input artifact must be in the store, got {status}"
        );
        let header = |name: &str| {
            headers
                .get(name)
                .and_then(|value| value.to_str().ok())
                .map(str::to_string)
        };
        assert_eq!(
            (header(SSE_HEADER), header(SSE_KEY_HEADER)),
            (Some(SSE_KMS.to_string()), Some(key.key_arn.clone())),
            "case {case:?}: the artifact is encrypted under the key the reference resolves \
             to, got {headers:?}"
        );

        // And the credentials the job was handed open it: the worker's own read of its input
        // artifact is served, with the bytes the source action produced it from.
        let (status, served) = emulator
            .s3_as(&access_key_id, "GET", &format!("/{STORE}/{input_key}"), b"")
            .await;
        assert_eq!(
            status,
            200,
            "case {case:?}: the job's credentials must open the artifact they were vended \
             for, got {status} with {}",
            String::from_utf8_lossy(&served)
        );
        assert_eq!(
            served,
            PAYLOAD,
            "case {case:?}: expected the artifact's bytes, got {:?}",
            String::from_utf8_lossy(&served)
        );

        // The scope is still a scope: the same credentials reach no other object of the
        // store, whatever the key the artifacts are encrypted under.
        let principal = emulator.principal_of(&access_key_id).await;
        let (status, body) = emulator
            .s3_as(&access_key_id, "GET", &format!("/{STORE}/{SOURCE_KEY}"), b"")
            .await;
        let document = String::from_utf8_lossy(&body).to_string();
        assert_eq!(
            (status, element(&document, "Code").as_str()),
            (ACCESS_DENIED_STATUS, ACCESS_DENIED),
            "case {case:?}: the client's own source object stays outside the scope, got \
             {status} with {document}"
        );
        assert_eq!(
            element(&document, "Message"),
            no_session_policy_allows(&principal, "s3:GetObject", &object_arn(SOURCE_KEY)),
            "case {case:?}: expected the session-policy refusal, got {document}"
        );
    }
}
