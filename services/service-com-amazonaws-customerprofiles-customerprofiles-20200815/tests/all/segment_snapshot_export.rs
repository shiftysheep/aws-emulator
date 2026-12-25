// SPDX-License-Identifier: CC0-1.0

//! A Customer Profiles segment snapshot EXPORTS the segment's member profiles into this
//! emulator's own Amazon S3, and is refused when the role it names is one this account's IAM
//! answers that the service cannot assume.
//!
//! RULE: `CreateSegmentSnapshot` "triggers a job to export a segment to a specified
//! destination" (`smithy_query(query="doc", shape="CreateSegmentSnapshot")`), so a snapshot
//! that completes has WRITTEN the profiles the named segment definition's criteria hold of —
//! and only those — into the location its `DestinationUri` names, serialized in the
//! `DataFormat` it asked for: a `ListObjectsV2` over that destination reports the object and a
//! `GetObject` reads the records. A destination the object store holds nothing of reaches
//! `FAILED` with a `StatusMessage` and writes nothing, and so does a format no writer here can
//! produce.
//!
//! SECOND RULE: `RoleArn` is "the Amazon Resource Name (ARN) of the IAM role that allows
//! Customer Profiles service principal to assume the role for conducting KMS and S3
//! operations" (`smithy_query(query="doc", shape="CreateSegmentSnapshotRequest",
//! member="RoleArn")`), so a role whose own trust policy does not let this service assume it
//! is a role no export could be made under: the create is refused `BadRequestException`
//! (HTTP 400), nothing is written to the destination and no snapshot is stored. Only what IAM
//! ANSWERED refuses anything — a value naming no role this account's IAM holds establishes
//! nothing about that role, so such a create is SERVED.
//!
//! The export is a write into the account's object store and the role check a read of this
//! account's IAM, so this suite mounts Customer Profiles, IAM and Amazon S3 on ONE engine —
//! the same shape `tests/all/integration_appflow_flow.rs` mounts this service beside the one
//! whose resources it creates, and the shape `core/router/src/lib.rs` mounts them all in. It
//! lives in this crate rather than under `core/router/tests/` because that crate's one
//! integration-test target links every service crate and its compiled code has to stay inside
//! the link budget, which three services mounted here do not spend.
//!
//! The rows differ along what the rules generalise over: the format asked for, the shape of
//! the destination path, whether the destination exists at all, and — for the role — which
//! principal its trust policy names, whether it names the action through a wildcard, whether
//! an explicit `Deny` stands beside the grant, and whether IAM holds the role at all.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_customerprofiles_customerprofiles_20200815::state::{
    SEGMENT_SNAPSHOT_COMPLETED, SEGMENT_SNAPSHOT_FAILED, SEGMENT_SNAPSHOT_IN_PROGRESS,
    SNAPSHOT_EXPORT_SPAN,
};
use service_com_amazonaws_customerprofiles_customerprofiles_20200815::EmulatedService as Profiles;
use service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService as Iam;
use service_com_amazonaws_s3_amazons3::EmulatedService as S3;

/// The Region every call below is signed for, and so the Region every resource it makes
/// belongs to.
const REGION: &str = "us-east-1";

/// The account id every emulated ARN carries.
const ACCOUNT: &str = "000000000000";

/// The IAM API version an awsQuery call to IAM states.
const IAM_API_VERSION: &str = "2010-05-08";

/// The service principal a role has to trust for this service to export under it, as the
/// model's documentation names the "Customer Profiles service principal". Spelled out here
/// rather than imported, so a wrong constant in the handler cannot make this suite pass.
const PROFILES_PRINCIPAL: &str = "profile.amazonaws.com";

/// The bucket the exports are written into, and one no create ever makes.
const BUCKET: &str = "customer-profiles-exports";
const ABSENT_BUCKET: &str = "customer-profiles-exports-missing";

/// The domain, the segment definition and the profiles every row below is answered over.
const DOMAIN: &str = "snapshot-estate";
const SEGMENT: &str = "example-com-members";

/// The member profile's email address, which the segment's criteria hold of, and the
/// non-member's, which they do not.
const MEMBER_EMAIL: &str = "ada@example.com";
const OTHER_EMAIL: &str = "alan@example.net";

/// How long a case polls a snapshot before it concludes the lifecycle is stuck: generous next
/// to the export span, room for a slow machine rather than for another order of magnitude.
const POLL_BUDGET: Duration = Duration::from_secs(60);

/// How long a case waits between two reads of a snapshot while it polls it.
const POLL_STEP: Duration = Duration::from_millis(100);

/// One HTTP answer: its status, and its body as text and as a document.
struct Answer {
    status: u16,
    body: Vec<u8>,
}

impl Answer {
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
}

/// The emulator these rows run against: the three services over ONE engine, so the service's
/// in-process callback reaches this very object store and this very IAM.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The signature itself is not under test here; the credential scope is what routes a
        // request and carries its Region.
        router.set_request_authentication(false);
        router.register_service(Profiles::new(Arc::clone(&engine)));
        router.register_service(Iam::new(Arc::clone(&engine)));
        router.register_service(S3::new(engine));
        Self { router }
    }

    async fn send(
        &self,
        method: &str,
        uri: &str,
        signing_name: &str,
        content_type: &str,
        body: Vec<u8>,
    ) -> Answer {
        let authorization = format!(
            "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
             SignedHeaders=host, Signature=0000"
        );
        let host = format!("{signing_name}.{REGION}.amazonaws.com");
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{uri}"))
            .header("host", host)
            .header("authorization", authorization)
            .header("content-type", content_type)
            .body(bytes::Bytes::from(body))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        Answer {
            status: response.status().as_u16(),
            body: response.into_body().to_vec(),
        }
    }

    /// One Customer Profiles call over its restJson1 wire.
    async fn profiles(&self, method: &str, path: &str, body: Option<Value>) -> Answer {
        let payload = match body {
            Some(value) => serde_json::to_vec(&value).expect("the body serializes"),
            None => Vec::new(),
        };
        self.send(method, path, "profile", "application/json", payload)
            .await
    }

    /// One Customer Profiles call that must be served, answered with its document.
    async fn profiles_ok(&self, case: &str, method: &str, path: &str, body: Option<Value>) -> Value {
        let answer = self.profiles(method, path, body).await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: {method} {path} answered {} {}",
            answer.status,
            answer.text()
        );
        answer.json()
    }

    /// One raw request to the emulator's Amazon S3 front door: path-style, so the bucket and
    /// key live in the URI.
    async fn s3(&self, method: &str, path: &str) -> Answer {
        self.send(method, path, "s3", "application/xml", Vec::new())
            .await
    }

    /// One awsQuery call to IAM that must be served, answered with its XML body. The form
    /// components are escaped by this workspace's own SigV4 query encoder, which is the
    /// encoding an `application/x-www-form-urlencoded` component takes.
    async fn iam_ok(&self, case: &str, action: &str, params: &[(&str, &str)]) -> String {
        let mut body = format!("Action={action}&Version={IAM_API_VERSION}");
        for (name, value) in params {
            body.push('&');
            body.push_str(&service_common::sigv4_sent_bytes::query_encoded(name));
            body.push('=');
            body.push_str(&service_common::sigv4_sent_bytes::query_encoded(value));
        }
        let answer = self
            .send(
                "POST",
                "/",
                "iam",
                "application/x-www-form-urlencoded",
                body.into_bytes(),
            )
            .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: IAM {action} answered {} {}",
            answer.status,
            answer.text()
        );
        answer.text()
    }

    /// The export bucket, created the way a client creates one.
    async fn given_bucket(&self) {
        let answer = self.s3("PUT", &format!("/{BUCKET}")).await;
        assert!(
            (200..300).contains(&answer.status),
            "setup: the export bucket must be created, got {} {}",
            answer.status,
            answer.text()
        );
    }

    /// An IAM role called `name` carrying `trust` as its trust policy, answered with the role
    /// ARN IAM reports.
    async fn given_role(&self, case: &str, name: &str, trust: &str) -> String {
        let created = self
            .iam_ok(
                case,
                "CreateRole",
                &[("RoleName", name), ("AssumeRolePolicyDocument", trust)],
            )
            .await;
        element(&created, "Arn")
    }

    /// The domain, the two profiles and the segment definition every row is answered over.
    async fn given_segment(&self) {
        self.profiles_ok(
            "setup",
            "POST",
            &format!("/domains/{DOMAIN}"),
            Some(json!({ "DefaultExpirationDays": 90 })),
        )
        .await;
        for (first_name, email) in [("Ada", MEMBER_EMAIL), ("Alan", OTHER_EMAIL)] {
            self.profiles_ok(
                "setup",
                "POST",
                &format!("/domains/{DOMAIN}/profiles"),
                Some(json!({ "FirstName": first_name, "EmailAddress": email })),
            )
            .await;
        }
        // The criteria: every profile whose email address ends in the member domain, so one
        // of the two profiles above is a member and the other is not.
        self.profiles_ok(
            "setup",
            "POST",
            &format!("/domains/{DOMAIN}/segment-definitions/{SEGMENT}"),
            Some(json!({
                "DisplayName": SEGMENT,
                "SegmentGroups": {
                    "Include": "ALL",
                    "Groups": [{
                        "Type": "ALL",
                        "SourceType": "ALL",
                        "Dimensions": [{ "ProfileAttributes": {
                            "EmailAddress": {
                                "DimensionType": "ENDS_WITH",
                                "Values": ["@example.com"],
                            },
                        }}],
                    }],
                },
            })),
        )
        .await;
    }

    /// `CreateSegmentSnapshot`:
    /// `POST /domains/{DomainName}/segments/{SegmentDefinitionName}/snapshots`.
    async fn create_snapshot(&self, body: Value) -> Answer {
        self.profiles(
            "POST",
            &format!("/domains/{DOMAIN}/segments/{SEGMENT}/snapshots"),
            Some(body),
        )
        .await
    }

    /// `GetSegmentSnapshot`:
    /// `GET /domains/{DomainName}/segments/{SegmentDefinitionName}/snapshots/{SnapshotId}`.
    async fn get_snapshot(&self, case: &str, snapshot_id: &str) -> Value {
        self.profiles_ok(
            case,
            "GET",
            &format!("/domains/{DOMAIN}/segments/{SEGMENT}/snapshots/{snapshot_id}"),
            None,
        )
        .await
    }

    /// Poll `GetSegmentSnapshot` the way a client does until the snapshot reports a status
    /// other than `IN_PROGRESS`, and hand back the document that first reported it.
    async fn poll_until_settled(&self, case: &str, snapshot_id: &str) -> Value {
        let started = ::std::time::Instant::now();
        loop {
            let document = self.get_snapshot(case, snapshot_id).await;
            let status = document
                .get("Status")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            if status != SEGMENT_SNAPSHOT_IN_PROGRESS {
                return document;
            }
            assert!(
                started.elapsed() < POLL_BUDGET,
                "case {case:?}: a client polling the snapshot must read a settled status \
                 inside {POLL_BUDGET:?} (the export span is {SNAPSHOT_EXPORT_SPAN:?}), it \
                 still reports {status:?}"
            );
            ::tokio::time::sleep(POLL_STEP).await;
        }
    }

    /// Every key the export bucket holds under `prefix`, as `ListObjectsV2` reports them —
    /// the call a client makes to find a finished export.
    async fn listed_keys(&self, case: &str, prefix: &str) -> Vec<String> {
        let answer = self
            .s3("GET", &format!("/{BUCKET}?list-type=2&prefix={prefix}"))
            .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: the export bucket must be listable, got {} {}",
            answer.status,
            answer.text()
        );
        elements(&answer.text(), "Key")
    }

    /// One exported object's bytes, as a client reads them back.
    async fn object(&self, case: &str, key: &str) -> String {
        let answer = self.s3("GET", &format!("/{BUCKET}/{key}")).await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: the exported object must be readable, got {} {}",
            answer.status,
            answer.text()
        );
        answer.text()
    }
}

/// The text of the first `<name>` element of an XML answer.
fn element(body: &str, name: &str) -> String {
    elements(body, name).first().cloned().unwrap_or_default()
}

/// The text of every `<name>` element of an XML answer, in the order they appear.
fn elements(body: &str, name: &str) -> Vec<String> {
    body.split(&format!("<{name}>"))
        .skip(1)
        .filter_map(|tail| tail.split(&format!("</{name}>")).next())
        .map(str::to_string)
        .collect()
}

/// A trust policy granting `principal` `action` under `effect`, written as a client sends it.
fn trust(effect: &str, principal: &str, action: &str) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"{effect}\",\
         \"Principal\":{{\"Service\":\"{principal}\"}},\"Action\":\"{action}\"}}]}}"
    )
}

/// One member of an answered document, as text.
fn member(document: &Value, name: &str) -> String {
    document
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// One row of the export table: the format asked for, where it is exported to, and what the
/// export must come to.
struct ExportRow {
    case: &'static str,
    data_format: &'static str,
    destination: String,
    /// The destination the snapshot RECORDS: the canonical Amazon S3 place the export is
    /// written under, which a later read of the snapshot reports whatever separator the
    /// request spelled the location with.
    recorded: String,
    /// The prefix a reader of the destination lists the object under.
    prefix: &'static str,
    /// The `StatusMessage` the snapshot must report, or `None` for an export that lands.
    failure: Option<String>,
}

fn export_rows() -> Vec<ExportRow> {
    vec![
        ExportRow {
            case: "comma separated rows under a prefix",
            data_format: "CSV",
            destination: format!("s3://{BUCKET}/exports"),
            recorded: format!("s3://{BUCKET}/exports"),
            prefix: "exports",
            failure: None,
        },
        ExportRow {
            case: "json lines under a nested prefix with a trailing separator",
            data_format: "JSONL",
            destination: format!("s3://{BUCKET}/exports/2026/q1/"),
            recorded: format!("s3://{BUCKET}/exports/2026/q1"),
            prefix: "exports/2026/q1",
            failure: None,
        },
        ExportRow {
            case: "comma separated rows at the bucket root",
            data_format: "CSV",
            destination: format!("s3://{BUCKET}"),
            recorded: format!("s3://{BUCKET}"),
            prefix: DOMAIN,
            failure: None,
        },
        ExportRow {
            case: "a destination in a bucket the object store holds nothing of",
            data_format: "CSV",
            destination: format!("s3://{ABSENT_BUCKET}/exports/"),
            recorded: format!("s3://{ABSENT_BUCKET}/exports"),
            prefix: "exports",
            failure: Some(format!(
                "Failed to export the segment to s3://{ABSENT_BUCKET}/exports"
            )),
        },
        ExportRow {
            // No maintained Rust writer for the columnar format is available here, so nothing
            // is written and the job reports the modelled failure naming the format — never a
            // completion for an export nothing performed.
            case: "a format this emulator has no writer for",
            data_format: "ORC",
            destination: format!("s3://{BUCKET}/orc-exports"),
            recorded: format!("s3://{BUCKET}/orc-exports"),
            prefix: "orc-exports",
            failure: Some(
                "Failed to export the segment in the ORC data format: it is not supported"
                    .to_string(),
            ),
        },
    ]
}

#[tokio::test]
async fn a_segment_snapshot_exports_its_member_profiles_to_the_destination() {
    let emulator = Emulator::new();
    emulator.given_bucket().await;
    emulator.given_segment().await;
    let role_arn = emulator
        .given_role(
            "setup",
            "segment-export",
            &trust("Allow", PROFILES_PRINCIPAL, "sts:AssumeRole"),
        )
        .await;

    for row in export_rows() {
        let case = row.case;
        let answer = emulator
            .create_snapshot(json!({
                "DataFormat": row.data_format,
                "DestinationUri": row.destination,
                "RoleArn": role_arn,
            }))
            .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: the create must be served, got {} {}",
            answer.status,
            answer.text()
        );
        let created = answer.json();
        let snapshot_id = member(&created, "SnapshotId");
        assert_eq!(
            snapshot_id.len(),
            32,
            "case {case:?}: expected the modelled 32-character id, got {created:?}"
        );

        // The create reports the state it put the snapshot in: the export is under way.
        let reported = emulator.get_snapshot(case, &snapshot_id).await;
        assert_eq!(
            member(&reported, "Status"),
            SEGMENT_SNAPSHOT_IN_PROGRESS,
            "case {case:?}: a caller reading the snapshot back at once observes the export \
             under way, got {reported:?}"
        );

        let settled = emulator.poll_until_settled(case, &snapshot_id).await;
        // Whatever separator the request spelled the destination with, the snapshot reports
        // the canonical place the export is written under.
        assert_eq!(
            member(&settled, "DestinationUri"),
            row.recorded,
            "case {case:?}: expected the destination the export is written under, got \
             {settled:?}"
        );
        if let Some(failure) = row.failure {
            assert_eq!(
                member(&settled, "Status"),
                SEGMENT_SNAPSHOT_FAILED,
                "case {case:?}: an export that was not made must report the failure, got \
                 {settled:?}"
            );
            assert_eq!(
                member(&settled, "StatusMessage"),
                failure,
                "case {case:?}: expected the failure to say why, got {settled:?}"
            );
            // Nothing landed at the destination for a failed export.
            let keys = emulator.listed_keys(case, row.prefix).await;
            assert!(
                keys.iter().all(|key| !key.contains(&snapshot_id)),
                "case {case:?}: a failed export must write nothing, got {keys:?}"
            );
            continue;
        }
        assert_eq!(
            member(&settled, "Status"),
            SEGMENT_SNAPSHOT_COMPLETED,
            "case {case:?}: an export the store took must report the completion, got {settled:?}"
        );
        assert_eq!(
            settled.get("StatusMessage"),
            None,
            "case {case:?}: a completed export reports no failure, got {settled:?}"
        );

        // The object is really there, under the destination the request named, and carries
        // the member profile and not the other one.
        let keys = emulator.listed_keys(case, row.prefix).await;
        let key = keys
            .iter()
            .find(|key| key.contains(&snapshot_id))
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected the export under {:?}, got {keys:?}",
                    row.prefix
                )
            })
            .clone();
        // The destination the read reports is the place the object really sits under: joined
        // with the rest of its key it IS the object's own location, with one separator between
        // them — so a client that builds a path from the destination it read back reaches the
        // export.
        let located = format!("s3://{BUCKET}/{key}");
        let under = format!("{}/", member(&settled, "DestinationUri"));
        assert!(
            located.starts_with(&under),
            "case {case:?}: expected the exported object {located:?} to sit under {under:?}, \
             got {settled:?}"
        );

        let exported = emulator.object(case, &key).await;
        assert!(
            exported.contains(MEMBER_EMAIL),
            "case {case:?}: expected the member profile in {key}, got {exported:?}"
        );
        assert!(
            !exported.contains(OTHER_EMAIL),
            "case {case:?}: expected the non-member profile to be left out of {key}, got \
             {exported:?}"
        );
    }
}

/// One row of the role table: the trust policy the named role carries, and whether a create
/// naming it is served.
struct RoleRow {
    case: &'static str,
    /// The role's name in IAM, or `None` for a value IAM holds no role under.
    role_name: Option<&'static str>,
    /// The trust policy the role is created with, when it is created at all.
    trust: Option<String>,
    /// Whether the create is served.
    served: bool,
}

fn role_rows() -> Vec<RoleRow> {
    vec![
        RoleRow {
            case: "a role whose trust policy names this service",
            role_name: Some("snapshot-trusted"),
            trust: Some(trust("Allow", PROFILES_PRINCIPAL, "sts:AssumeRole")),
            served: true,
        },
        RoleRow {
            case: "a role granting the assume through a service wildcard",
            role_name: Some("snapshot-wildcard"),
            trust: Some(trust("Allow", PROFILES_PRINCIPAL, "sts:*")),
            served: true,
        },
        RoleRow {
            case: "a role trusting only another service",
            role_name: Some("snapshot-other-service"),
            trust: Some(trust("Allow", "appflow.amazonaws.com", "sts:AssumeRole")),
            served: false,
        },
        RoleRow {
            case: "a role whose trust policy denies this service the assume",
            role_name: Some("snapshot-denied"),
            trust: Some(trust("Deny", PROFILES_PRINCIPAL, "sts:AssumeRole")),
            served: false,
        },
        RoleRow {
            case: "a role granting the assume beside an explicit deny of it",
            role_name: Some("snapshot-denied-beside-grant"),
            trust: Some(format!(
                "{{\"Version\":\"2012-10-17\",\"Statement\":[\
                 {{\"Effect\":\"Allow\",\"Principal\":{{\"Service\":\"{PROFILES_PRINCIPAL}\"}},\
                 \"Action\":\"sts:AssumeRole\"}},\
                 {{\"Effect\":\"Deny\",\"Principal\":{{\"Service\":\"{PROFILES_PRINCIPAL}\"}},\
                 \"Action\":\"sts:AssumeRole\"}}]}}"
            )),
            served: false,
        },
        RoleRow {
            // IAM holds nothing under the name, so nothing is established about the role and
            // the create is served: an execution role is routinely provisioned out of band.
            case: "a value naming no role this account's IAM holds",
            role_name: None,
            trust: None,
            served: true,
        },
    ]
}

#[tokio::test]
async fn a_create_naming_a_role_this_service_cannot_assume_is_refused_and_exports_nothing() {
    let emulator = Emulator::new();
    emulator.given_bucket().await;
    emulator.given_segment().await;

    for row in role_rows() {
        let case = row.case;
        let name = row.role_name.unwrap_or("snapshot-absent-role");
        let role_arn = match &row.trust {
            Some(document) => emulator.given_role(case, name, document).await,
            None => format!("arn:aws:iam::{ACCOUNT}:role/{name}"),
        };
        let answer = emulator
            .create_snapshot(json!({
                "DataFormat": "CSV",
                "DestinationUri": format!("s3://{BUCKET}/{name}"),
                "RoleArn": role_arn,
            }))
            .await;
        if row.served {
            assert_eq!(
                answer.status,
                200,
                "case {case:?}: the create must be served, got {} {}",
                answer.status,
                answer.text()
            );
            continue;
        }
        assert_eq!(
            answer.status,
            400,
            "case {case:?}: the create must be refused, got {} {}",
            answer.status,
            answer.text()
        );
        let refused = answer.json();
        assert!(
            member(&refused, "__type").ends_with("BadRequestException"),
            "case {case:?}: expected the modelled bad request, got {refused:?}"
        );
        assert_eq!(
            member(&refused, "Message"),
            "Failed to assume the provided role",
            "case {case:?}: expected the service's own sentence, got {refused:?}"
        );
        // A refused create commissioned nothing: the destination holds no export.
        let keys = emulator.listed_keys(case, name).await;
        assert!(
            keys.is_empty(),
            "case {case:?}: a refused create must write nothing, got {keys:?}"
        );
    }
}
