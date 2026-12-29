// SPDX-License-Identifier: CC0-1.0

//! BOTH arms of a processing job's create-time input enumeration, driven end to end in EVERY
//! Region a client addresses the emulator in.
//!
//! The rule under test: **what `CreateProcessingJob` settles about its SageMaker-managed
//! `S3Input` is decided by the enumeration of that location AS the execution role, and is the
//! same reading whichever Region the call was addressed to.** In any Region, a role that may not
//! `s3:ListBucket` the bucket behind its `S3Prefix` input is refused HTTP 400
//! `ValidationException` with the sentence naming the S3 URL, that Region, the role, the bucket
//! and what Amazon S3 answered — leaving no job and nothing under its declared output prefix —
//! while the otherwise-identical role that may list it is accepted, its job's own work is
//! performed, the status the clock owes it is `Completed`, and the object under its declared
//! output prefix carries the input object's bytes.
//!
//! The rows differ along the Region the call is addressed to — the default one, which Amazon S3
//! takes a bucket created with no location constraint in, and two that a bucket must be created
//! WITH a location constraint in — so a reading of the location, of the role's grant or of the
//! Region slot in the refusal that only holds in the default Region fails here. The pair of
//! roles each carries the CloudWatch Logs grant a processing job's execution role is given
//! beside its Amazon S3 statements, so neither arm is decided by a policy holding Amazon S3
//! statements alone.
//!
//! The sibling suites own the neighbouring readings: [`crate::processing_input_listing_grant`]
//! drives the least-privilege pair in one Region, and
//! [`crate::processing_input_enumeration_session`] owns WHICH session the refusal's Amazon S3
//! clause names. This suite drives THAT suite's own request builder
//! ([`crate::processing_input_enumeration_session::processing_request`]) and its wording of what
//! Amazon S3 answered ([`crate::processing_input_enumeration_session::withheld`]), so the three
//! cannot word one refusal three ways; only the location sentence is stated here, because the
//! Region it names is what these rows vary and the sibling's copy pins one Region.
//!
//! Every wait polls for the CONDITION under a deadline far longer than any span this state
//! gives a job's work, so a loaded host takes more turns of the loop rather than a different
//! answer; nothing here is timed.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::state::PROCESSING_VALIDATION_SESSION;
use smithy_server_runtime::MultiServiceRouter;

use super::model_artifact_admission::{error_code, message, role_arn, str_field, trust_for};
use super::processing_input_enumeration_session::{
    processing_request, withheld, INPUT_BYTES, INPUT_DIRECTORY, INPUT_KEY, NOT_STATED,
    OUTPUT_DIRECTORY, SERVICE_PRINCIPAL,
};

/// How long a job is polled for the status it has to reach, and how often. The wait is for the
/// CONDITION, so a loaded host takes more turns rather than a different answer; the deadline is
/// only what stops a broken emulator from hanging the suite, and is far longer than the span
/// this state gives a processing job's work.
const SETTLE_BUDGET: Duration = Duration::from_secs(180);
const SETTLE_POLL: Duration = Duration::from_millis(25);

/// SageMaker, Amazon S3 and IAM on ONE engine, addressed in one Region.
struct Emulator {
    router: MultiServiceRouter,
    region: String,
}

impl Emulator {
    fn new(region: &str) -> Self {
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
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
        );
        Self {
            router,
            region: region.to_string(),
        }
    }

    /// A SigV4 `Authorization` header whose credential scope names the service and this Region:
    /// it is what routes the request. Nothing here is a credential — this harness turns request
    /// authentication off.
    fn authorization(&self, service: &str) -> String {
        format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{}/{service}/aws4_request, \
             SignedHeaders=host, Signature=not-verified",
            self.region
        )
    }

    async fn sagemaker(&self, target: &str, body: &Value) -> (u16, Value) {
        let host = format!("api.sagemaker.{}.amazonaws.com", self.region);
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{host}/"))
            .header("host", host)
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("SageMaker.{target}"))
            .header("authorization", self.authorization("sagemaker"))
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

    async fn s3(&self, method: &str, path: &str, body: &[u8]) -> (u16, Vec<u8>) {
        let host = format!("s3.{}.amazonaws.com", self.region);
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{path}"))
            .header("host", host)
            .header("authorization", self.authorization("s3"))
            .body(bytes::Bytes::copy_from_slice(body))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        (response.status().as_u16(), response.body().to_vec())
    }

    /// `PUT /<bucket>` — `CreateBucket`, carrying the location constraint Amazon S3 requires
    /// outside its default Region ("If you don't specify a Region, the bucket is created in the
    /// US East (N. Virginia) Region").
    async fn given_bucket(&self, bucket: &str) {
        let body = if self.region == "us-east-1" {
            Vec::new()
        } else {
            format!(
                "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
                 <LocationConstraint>{}</LocationConstraint></CreateBucketConfiguration>",
                self.region
            )
            .into_bytes()
        };
        let (status, answered) = self.s3("PUT", &format!("/{bucket}"), &body).await;
        assert_eq!(
            status,
            200,
            "case {:?}: the bucket {bucket} must be created, got {status} {}",
            self.region,
            String::from_utf8_lossy(&answered)
        );
    }

    async fn given_object(&self, bucket: &str, key: &str, body: &str) {
        let (status, answered) = self
            .s3("PUT", &format!("/{bucket}/{key}"), body.as_bytes())
            .await;
        assert_eq!(
            status,
            200,
            "case {:?}: the object {key} must be stored, got {status} {}",
            self.region,
            String::from_utf8_lossy(&answered)
        );
    }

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
            .uri("https://iam.amazonaws.com/")
            .header("host", "iam.amazonaws.com")
            .header("content-type", "application/x-www-form-urlencoded")
            .header("authorization", self.authorization("iam"))
            .body(bytes::Bytes::from(body))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        (
            response.status().as_u16(),
            String::from_utf8_lossy(response.body()).to_string(),
        )
    }

    /// Hold `role_name` in IAM, trusting SageMaker, carrying `grant` as its one inline policy.
    async fn given_role(&self, role_name: &str, grant: &Value) -> String {
        let (status, body) = self
            .iam(
                "CreateRole",
                &[
                    ("RoleName", role_name),
                    ("AssumeRolePolicyDocument", &trust_for(SERVICE_PRINCIPAL)),
                ],
            )
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: the role {role_name} must be created, got {status} {body}",
            self.region
        );
        let (status, body) = self
            .iam(
                "PutRolePolicy",
                &[
                    ("RoleName", role_name),
                    ("PolicyName", "granted"),
                    ("PolicyDocument", &grant.to_string()),
                ],
            )
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: the role {role_name} must carry its policy, got {status} {body}",
            self.region
        );
        role_arn(role_name)
    }

    /// The keys Amazon S3 lists under `prefix`.
    async fn listed_keys(&self, bucket: &str, prefix: &str) -> Vec<String> {
        let (status, body) = self
            .s3(
                "GET",
                &format!("/{bucket}?list-type=2&prefix={prefix}"),
                &[],
            )
            .await;
        let rendered = String::from_utf8_lossy(&body).to_string();
        assert_eq!(
            status, 200,
            "case {:?}: the listing of {bucket}/{prefix} must be served, got {status} {rendered}",
            self.region
        );
        rendered
            .split("<Key>")
            .skip(1)
            .filter_map(|tail| tail.split("</Key>").next())
            .map(str::to_string)
            .collect()
    }
}

/// The grant both roles carry — read the input bucket's objects, write the output bucket's and
/// list it, and publish the container's logs — plus `s3:ListBucket` on the INPUT bucket only
/// when `list_input`, which is the one difference between the pair.
fn grant(input: &str, output: &str, list_input: bool) -> Value {
    let mut statements = vec![
        json!({
            "Effect": "Allow",
            "Action": ["s3:GetObject"],
            "Resource": [format!("arn:aws:s3:::{input}/*")],
        }),
        json!({
            "Effect": "Allow",
            "Action": ["s3:PutObject"],
            "Resource": [format!("arn:aws:s3:::{output}/*")],
        }),
        json!({
            "Effect": "Allow",
            "Action": ["s3:ListBucket"],
            "Resource": [format!("arn:aws:s3:::{output}")],
        }),
        json!({
            "Effect": "Allow",
            "Action": ["logs:CreateLogGroup", "logs:CreateLogStream", "logs:PutLogEvents"],
            "Resource": "*",
        }),
    ];
    if list_input {
        statements.push(json!({
            "Effect": "Allow",
            "Action": ["s3:ListBucket"],
            "Resource": [format!("arn:aws:s3:::{input}")],
        }));
    }
    json!({ "Version": "2012-10-17", "Statement": statements })
}

/// The `ProcessingJobStatus` members a job's work has ENDED in
/// (`smithy_query(query="shape",shape="ProcessingJobStatus")` lists these three beside the
/// transient ones).
const TERMINAL_STATUSES: [&str; 3] = ["Completed", "Failed", "Stopped"];

/// Poll `DescribeProcessingJob` until the job's work has ENDED, answering the read that saw it.
///
/// What is waited for is the CONDITION the clock owes — a terminal status — rather than one
/// particular member, so a job that settles in another terminal status fails its case with that
/// status in hand instead of spinning out the deadline.
async fn ended(emulator: &Emulator, case: &str, job: &str) -> Value {
    let deadline = Instant::now() + SETTLE_BUDGET;
    loop {
        let (status, read) = emulator
            .sagemaker("DescribeProcessingJob", &json!({ "ProcessingJobName": job }))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeProcessingJob must be served, got {status} with {read}"
        );
        if TERMINAL_STATUSES.contains(&str_field(&read, "ProcessingJobStatus").as_str()) {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the job never reached a terminal ProcessingJobStatus; last read \
             {read}"
        );
        tokio::time::sleep(SETTLE_POLL).await;
    }
}

/// RULE: in every Region, the role that may list its input bucket is accepted and its job
/// completes with the declared output written, and the one that may not is refused with the
/// sentence naming that Region.
#[tokio::test]
async fn the_input_enumeration_answers_the_same_in_every_region() {
    for region in ["us-east-1", "us-west-2", "eu-central-1"] {
        let case = region;
        let emulator = Emulator::new(region);
        let (input_ok, output_ok) = ("region-in-granted", "region-out-granted");
        let (input_no, output_no) = ("region-in-denied", "region-out-denied");
        for bucket in [input_ok, output_ok, input_no, output_no] {
            emulator.given_bucket(bucket).await;
        }
        emulator.given_object(input_ok, INPUT_KEY, INPUT_BYTES).await;
        emulator.given_object(input_no, INPUT_KEY, INPUT_BYTES).await;
        let granted = emulator
            .given_role("region-granted", &grant(input_ok, output_ok, true))
            .await;
        let denied = emulator
            .given_role("region-denied", &grant(input_no, output_no, false))
            .await;
        let program = format!("cp {INPUT_DIRECTORY}/data.txt {OUTPUT_DIRECTORY}/data.txt");

        // The role that MAY list its input bucket: accepted, and the job's own work performed.
        let (status, answered) = emulator
            .sagemaker(
                "CreateProcessingJob",
                &processing_request(
                    "regiongranted",
                    &granted,
                    input_ok,
                    output_ok,
                    &program,
                ),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the create must be accepted, got {status} with {answered}"
        );
        // The job's own work is PERFORMED: the status the clock owes it is the completed one,
        // which this looks again for rather than timing, and the object its program wrote under
        // the declared output prefix carries the input object's bytes.
        let read = ended(&emulator, case, "regiongranted").await;
        assert_eq!(
            str_field(&read, "ProcessingJobStatus"),
            "Completed",
            "case {case:?}: the accepted job's work runs to Completed, got {read}"
        );
        let (status, uploaded) = emulator
            .s3("GET", &format!("/{output_ok}/output/data.txt"), &[])
            .await;
        assert_eq!(
            (status, String::from_utf8_lossy(&uploaded).to_string()),
            (200, INPUT_BYTES.to_string()),
            "case {case:?}: the output object carries the input's own bytes"
        );

        // The role that may NOT: refused, with the sentence naming this Region.
        let (status, answered) = emulator
            .sagemaker(
                "CreateProcessingJob",
                &processing_request(
                    "regiondenied",
                    &denied,
                    input_no,
                    output_no,
                    &program,
                ),
            )
            .await;
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "ValidationException"),
            "case {case:?}: the create must be refused, got {status} with {answered}"
        );
        // The location sentence is stated here because the Region it names is what these rows
        // vary; what Amazon S3 answered is the sibling suite's own wording of that clause, so the
        // two suites cannot word one refusal two ways.
        let expected = format!(
            "No S3 objects found under S3 URL \"s3://{input_no}/input/\" given in input data \
             source. Please ensure that the bucket exists in the selected region ({region}), \
             that objects exist under that S3 prefix, and that the role \"{denied}\" has \
             \"s3:ListBucket\" permissions on bucket \"{input_no}\".{}",
            withheld(
                PROCESSING_VALIDATION_SESSION,
                "region-denied",
                input_no,
                NOT_STATED
            )
        );
        let answered_message = message(&answered);
        assert_eq!(
            answered_message, expected,
            "case {case:?}: expected {expected:?}, got {answered_message:?}"
        );
        let left = emulator.listed_keys(output_no, "output/").await;
        assert!(
            left.is_empty(),
            "case {case:?}: a refused create writes nothing under its output prefix, got {left:?}"
        );
        // The refusal is PRE-CREATION, so it leaves nothing behind either: the name is not
        // taken, and the read of it is refused the way this service refuses a job it does not
        // hold — 400 `ValidationException`, not the modelled `ResourceNotFound`.
        let (read_status, read) = emulator
            .sagemaker(
                "DescribeProcessingJob",
                &json!({ "ProcessingJobName": "regiondenied" }),
            )
            .await;
        assert_eq!(
            (read_status, error_code(&read).as_str()),
            (400, "ValidationException"),
            "case {case:?}: a refused create stores no job, so the read of that name is refused, \
             got {read_status} with {read}"
        );
    }
}
