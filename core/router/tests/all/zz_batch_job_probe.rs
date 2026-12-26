// SPDX-License-Identifier: CC0-1.0

//! The HARNESS an S3 Batch Operations job is driven over on the assembled,
//! authenticating emulator: how a call is signed, addressed and dispatched, what a `CreateJob`
//! request looks like, and how a client polls `DescribeJob` for a terminal status.
//!
//! It pins no rule of its own any more. The rule it held — **a job `CreateJob` accepted with
//! no confirmation required runs on its own and reaches a TERMINAL `JobStatus` a caller
//! polling `DescribeJob` observes, `Complete` once its action has been carried out as the role
//! the create named, or `Failed` with a `FailureReasons` entry naming that role when the
//! account's IAM withholds `sts:AssumeRole` from `batchoperations.s3.amazonaws.com`** — is
//! pinned over a WIDER table of manifests, prefixes and task outcomes by the s3control crate's
//! own `batch_job_terminal_status_and_report.rs`, and the ADDRESS axis by
//! [`super::s3control_account_prefixed_endpoint_jobs`], which drives this same harness; what
//! this file held beside them was another driving of the two over the trust policies that
//! crate's own suite already spans.
//!
//! Why the suite is gone and the harness stays: this one test target links every service crate
//! of the workspace, and the x86-64 release refuses to link a binary whose code reaches further
//! than the limit the merge gate measures — a binary that does not link blocks every release.
//! The probes of this directory are where that reach is bought most cheaply, which is why the
//! rest of them are husks too (`zz_array_probe.rs` states the same). What is kept here is only
//! what [`super::s3control_account_prefixed_endpoint_jobs`] and
//! [`super::batch_served_sequential_array_failure`] drive the emulator through.
//!
//! Assembling the router costs stack, so a suite using this harness runs on an explicitly
//! sized thread for the same reason `boot_serve.rs` does.

use std::sync::Arc;
use std::time::{Duration, Instant};

use aws_emulator_router::{build_router, InMemoryEngine};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudformation_provisions_stack_resources::xml_texts;

/// Keep this at or above `boot_serve.rs`'s stack: the same assembly runs here.
pub(crate) const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The Region every request below is signed for.
pub(crate) const REGION: &str = "us-west-2";

/// The account the S3 Control calls name, in `x-amz-account-id`: the caller's own, which is
/// the only account S3 Control authorizes a request for.
pub(crate) const ACCOUNT: &str = ::engine::EMULATOR_ACCOUNT_ID;

/// The XML namespace S3's own model declares, which a client's payload carries.
pub(crate) const S3_XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The XML namespace S3 Control's model declares.
const XMLNS: &str = "http://awss3control.amazonaws.com/doc/2018-08-20/";

/// The service principal S3 Batch Operations assumes a job's role as, spelled out here
/// rather than imported from the service crate.
pub(crate) const BATCH_OPERATIONS_PRINCIPAL: &str = "batchoperations.s3.amazonaws.com";

/// How long a row waits for its job to settle: far above the span the service holds a job
/// before its run begins, plus room for the tasks themselves. Driven off the STATUS the job
/// reports rather than off a fixed sleep, so a slow host delays a row instead of failing it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(90);

/// One poll of `DescribeJob` inside [`SETTLE_DEADLINE`].
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// What one call answered.
pub(crate) struct Answer {
    pub(crate) status: u16,
    pub(crate) body: String,
    /// The `ETag` response header, for the write whose entity tag a manifest names.
    pub(crate) etag: String,
}

impl Answer {
    /// The text of the first `<name>` element of the body, or the empty string.
    pub(crate) fn text(&self, name: &str) -> String {
        xml_texts(&self.body, name).into_iter().next().unwrap_or_default()
    }
}

/// One `CreateJob` request that puts a tag on every object its manifest lists: the request
/// shape [`super::s3control_account_prefixed_endpoint_jobs`] submits, so the payload is
/// written once and each suite varies what it is about.
///
/// The members are `CreateJob`'s own: the manifest's `ObjectArn`/`ETag`, the
/// `S3PutObjectTagging` tag set, the completion `Report` and the `RoleArn` the job runs as.
pub(crate) struct TaggingJobRequest<'a> {
    /// `ClientRequestToken`, which makes a resubmission idempotent.
    pub(crate) token: &'a str,
    /// The bucket holding the manifest, the objects it lists and the report.
    pub(crate) bucket: &'a str,
    /// The key of the CSV manifest, and the entity tag the write of it answered.
    pub(crate) manifest_key: &'a str,
    pub(crate) manifest_etag: &'a str,
    /// `Report$Prefix`, under which the completion report is written.
    pub(crate) report_prefix: &'a str,
    /// The role Batch Operations runs the job's tasks as.
    pub(crate) role_arn: &'a str,
    /// The tag the job's `S3PutObjectTagging` action sets.
    pub(crate) tag: (&'a str, &'a str),
}

impl TaggingJobRequest<'_> {
    /// The `CreateJobRequest` document, in this service's own XML namespace.
    pub(crate) fn xml(&self) -> String {
        let Self {
            token,
            bucket,
            manifest_key,
            manifest_etag,
            report_prefix,
            role_arn,
            tag: (tag_key, tag_value),
        } = self;
        format!(
            "<CreateJobRequest xmlns=\"{XMLNS}\">\
             <ClientRequestToken>{token}</ClientRequestToken>\
             <ConfirmationRequired>false</ConfirmationRequired>\
             <Operation><S3PutObjectTagging><TagSet>\
             <member><Key>{tag_key}</Key><Value>{tag_value}</Value>\
             </member></TagSet></S3PutObjectTagging></Operation>\
             <Report><Bucket>arn:aws:s3:::{bucket}</Bucket>\
             <Format>Report_CSV_20180820</Format><Enabled>true</Enabled>\
             <Prefix>{report_prefix}</Prefix>\
             <ReportScope>AllTasks</ReportScope></Report>\
             <Manifest><Spec>\
             <Format>S3BatchOperations_CSV_20180820</Format>\
             <Fields><member>Bucket</member><member>Key</member></Fields>\
             </Spec><Location>\
             <ObjectArn>arn:aws:s3:::{bucket}/{manifest_key}</ObjectArn>\
             <ETag>{manifest_etag}</ETag></Location></Manifest>\
             <Priority>1</Priority><RoleArn>{role_arn}</RoleArn>\
             </CreateJobRequest>"
        )
    }
}

/// The emulator this harness drives, and the credential every call it makes is signed with:
/// the pair this process publishes once request authentication is on.
pub(crate) struct Emulator {
    router: MultiServiceRouter,
    key_id: String,
    secret: String,
}

impl Emulator {
    /// The whole emulator over one engine, serving as it serves traffic — with request
    /// authentication ON, so every call made through it, and every call a job's own run makes
    /// over the in-process callback, is verified.
    pub(crate) fn start() -> Self {
        let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
        let mut router = build_router(engine);
        router.set_request_authentication(true);
        let published = ::emulator_server::SigV4Authenticator::minted_credentials()
            .expect("turning authentication on publishes this process's keys");
        Self {
            router,
            key_id: published.access_key_id.clone(),
            secret: published.secret_access_key.clone(),
        }
    }

    /// Sign `request` for `signing_name` in [`REGION`], in the `Authorization` header an SDK
    /// request carries — through the one signer this test binary shares
    /// ([`crate::sigv4_request_signing`]).
    fn signed(
        &self,
        request: http::Request<Vec<u8>>,
        signing_name: &str,
    ) -> http::Request<Vec<u8>> {
        crate::sigv4_request_signing::signed_request(
            request,
            signing_name,
            REGION,
            &self.key_id,
            &self.secret,
        )
    }

    /// Dispatch one signed request as it arrives on the wire.
    pub(crate) async fn send(
        &self,
        method: &str,
        host: &str,
        signing: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: &str,
    ) -> Answer {
        let mut builder = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{path}"))
            .header("host", host);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let built = builder
            .body(body.as_bytes().to_vec())
            .expect("a well-formed request");
        let (parts, payload) = self.signed(built, signing).into_parts();
        let response = self
            .router
            .dispatch(http::Request::from_parts(
                parts,
                bytes::Bytes::from(payload),
            ))
            .await;
        let status = response.status().as_u16();
        let etag = response
            .headers()
            .get("etag")
            .map(|value| String::from_utf8_lossy(value.as_bytes()).to_string())
            .unwrap_or_default();
        Answer {
            status,
            body: String::from_utf8_lossy(response.body()).into_owned(),
            etag,
        }
    }

    /// One Amazon S3 REST call, path-style as the emulator serves it.
    pub(crate) async fn s3(&self, method: &str, path: &str, body: &str) -> Answer {
        let host = format!("s3.{REGION}.amazonaws.com");
        self.send(method, &host, "s3", path, &[], body).await
    }

    /// One S3 Control call for this account, stating `authority` as the endpoint it was
    /// sent to: a client prepends the modelled `{AccountId}.` host prefix to WHATEVER
    /// endpoint authority it resolved, so that authority is a parameter.
    pub(crate) async fn s3control_at(
        &self,
        authority: &str,
        method: &str,
        path: &str,
        body: &str,
    ) -> Answer {
        self.send(
            method,
            authority,
            "s3",
            path,
            &[
                ("x-amz-account-id", ACCOUNT),
                ("content-type", "application/xml"),
            ],
            body,
        )
        .await
    }

    /// One IAM `awsQuery` call.
    pub(crate) async fn iam(&self, body: &str) -> Answer {
        self.send(
            "POST",
            "iam.amazonaws.com",
            "iam",
            "/",
            &[("content-type", "application/x-www-form-urlencoded")],
            body,
        )
        .await
    }

    /// Poll `DescribeJob` at `authority` until the job reports a terminal status, exactly as
    /// a client waits for one, and answer that answer's body.
    ///
    /// Waits for the CONDITION rather than for a span, under a deadline far above the span
    /// the service holds a job for. `authority` is the endpoint the client that submitted the
    /// job is configured with.
    pub(crate) async fn await_terminal_at(
        &self,
        case: &str,
        authority: &str,
        job_id: &str,
    ) -> String {
        let deadline = Instant::now() + SETTLE_DEADLINE;
        loop {
            let described = self
                .s3control_at(authority, "GET", &format!("/v20180820/jobs/{job_id}"), "")
                .await;
            assert_eq!(
                described.status, 200,
                "case {case:?}: DescribeJob must answer 200, got {} with {}",
                described.status, described.body
            );
            let status = described.text("Status");
            if status == "Complete" || status == "Failed" || status == "Cancelled" {
                return described.body;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the job never reached a terminal status; last status \
                 {status:?} in {}",
                described.body
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}
