// SPDX-License-Identifier: CC0-1.0

//! An `AWS::Athena::WorkGroup` whose results location lives in a bucket the SAME stack declares
//! deploys in the Region its caller addressed, and Amazon Athena holds that workgroup there.
//!
//! RULE under test: **every call a deployment makes to the service that OWNS a declared resource
//! is addressed at, and signed for, the endpoint of the stack's OWN Region** — an AWS client
//! resolves its endpoint from the Region of its credential scope, so the two are one Region and
//! never two. A SigV4 credential scope is part of the signing key, so it states which endpoint a
//! request was built for: Amazon S3 answers a request whose scope names another Region than the
//! endpoint it reached with HTTP 400 `AuthorizationHeaderMalformed` ("The authorization header is
//! malformed; the region '<signed>' is wrong; expecting '<expected>'"), which is a refusal of the
//! request's HEAD rather than of anything it asked for — and `CreateBucket` models no such error
//! at all (`smithy_query(query="operation",operation="CreateBucket")` reports
//! `BucketAlreadyExists` and `BucketAlreadyOwnedByYou` alone). A provisioning call that earns it
//! is a call built for one endpoint and sent to another: the bucket resource fails, the whole
//! stack rolls back, and everything declared BEHIND the bucket — here the workgroup whose
//! `ResultConfiguration` writes into it — is never created at all.
//!
//! That is what the reported deployments of an Athena/Glue estate over a stack-owned results
//! bucket saw from a `us-west-2` endpoint: `ROLLBACK_COMPLETE`, the bucket `CREATE_FAILED` for
//! that sentence on the create AND on the rollback's own delete, so neither the enforced
//! workgroup configuration nor the results location the checks grade was ever reached.
//!
//! The rows differ along what the rule generalises over: the Region the caller addresses (the
//! default one, which could never show the defect; the Region of the reported deployment; and two
//! Regions of other geographies), and the form the template names its two resources in (left to
//! CloudFormation, or stated outright). Each row reads back, through the OWNING services' own
//! operations, what the deployment claims it made: the bucket's Region
//! (`GetBucketLocation`) and the tag set its declaration asked for (`GetBucketTagging`, a call
//! the provider makes only AFTER the bucket exists), and the workgroup Amazon Athena holds
//! (`GetWorkGroup`), whose `ResultConfiguration$OutputLocation` must name the bucket the
//! deployment really created. A workgroup is REGIONAL — it is resolved in the Region a read is
//! signed for — so each row also asks another Region's endpoint for it, where nothing of it may
//! be held. Then it DELETES the stack, because the teardown makes those same calls again, and
//! checks that both services released what the stack owned.
//!
//! Three crates have to agree for the rule to hold (CloudFormation makes the calls, Amazon S3
//! holds the bucket and Amazon Athena the workgroup), so the suite lives here: a crate-local test
//! can only ever see one side of it. Request authentication is ON, as the emulator serves
//! traffic: the Region judgement under test is made only for a request whose signature this
//! process can reproduce, so a router with authentication off cannot see it, and every call below
//! is signed with the published key pair the way an SDK signs.
//!
//! Nothing is waited out: each stack is polled to the status it settles on, against a deadline
//! far longer than the spans this emulator gives those transitions.
//!
//! Assembling services costs stack, so the router is built — and the requests driven — on an
//! explicitly sized thread.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The form encoder and the XML readers this test crate writes ONCE, and the one reader of Amazon
// S3's documented bucket naming rules this binary already holds.
use crate::cfn_provisions_declared_resources::is_legal_bucket_name;
use crate::query_wire::{block_of, element, elements, form_encode, outputs_of, tag_set_of};

/// Keep this at or above the size the other assembling suites use.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// How long a row waits for a stack to reach a terminal status, and how often it looks
/// meanwhile. Generous: what is asserted is which status the stack settles at, never how fast the
/// host runs.
const TERMINAL_WAIT: Duration = Duration::from_secs(120);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The statuses a stack operation settles at, as `StackStatus` spells them
/// (`smithy_query(query="shape", shape="StackStatus")`).
const TERMINAL_STATUSES: &[&str] = &[
    "CREATE_COMPLETE",
    "CREATE_FAILED",
    "ROLLBACK_COMPLETE",
    "ROLLBACK_FAILED",
    "DELETE_COMPLETE",
    "DELETE_FAILED",
];

const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";

/// The signing names of the three services a row calls.
const CLOUDFORMATION: &str = "cloudformation";
const S3: &str = "s3";
const ATHENA: &str = "athena";

/// The logical ids the template gives its two resources — the bucket every reference resolves
/// against, and the workgroup that writes its results into it.
const BUCKET_ID: &str = "ResultsBucket";
const WORK_GROUP_ID: &str = "AnalyticsWorkGroup";

/// The outputs the template publishes.
const BUCKET_OUTPUT: &str = "BucketName";
const WORK_GROUP_OUTPUT: &str = "WorkGroupName";

/// The prefix inside the bucket the workgroup's results location names, as the declaration spells
/// it through `Fn::Sub`.
const RESULTS_PREFIX: &str = "results/";

/// The description and the tag the declaration carries, read back from the services that hold
/// them.
const WORK_GROUP_DESCRIPTION: &str = "the analytics workgroup of this stack";
const TAG_KEY: &str = "Purpose";
const TAG_VALUE: &str = "athena-query-results";

/// The state a workgroup a declaration states none for is in: `CreateWorkGroup` takes no state
/// member at all, so a created workgroup is `ENABLED` (`smithy_query(query="shape",
/// shape="WorkGroupState")`).
const ENABLED: &str = "ENABLED";

/// What Amazon Athena answers a read naming a workgroup it does not hold in the Region the read
/// was signed for: `GetWorkGroup` models no not-found error, and names
/// `InvalidRequestException` (HTTP 400) among its errors
/// (`smithy_query(query="operation", operation="GetWorkGroup")`).
const INVALID_REQUEST: &str = "InvalidRequestException";
const INVALID_REQUEST_STATUS: u16 = 400;

/// The longest a workgroup name may be, which a name CloudFormation generates is held to
/// (`WorkGroupName`, `^[a-zA-Z0-9._-]{1,128}$`).
const MAX_WORK_GROUP_NAME: usize = 128;

/// The emulator this suite drives: the three services over one engine, and the key pair every
/// call it makes is signed with.
struct Emulator {
    router: MultiServiceRouter,
    key_id: String,
    secret: String,
}

impl Emulator {
    /// One signed request against the regional endpoint of `signing_name`, answering the status
    /// and the body as answered.
    async fn send(
        &self,
        signing_name: &str,
        region: &str,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: Vec<u8>,
    ) -> (u16, String) {
        let host = format!("{signing_name}.{region}.amazonaws.com");
        let mut builder = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{path}"))
            .header("host", &host);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        // The digest the service verifies the body against, as an Amazon S3 client states it.
        let digest = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(&body));
        let built = builder
            .header("x-amz-content-sha256", digest)
            .body(body)
            .expect("the test request is well formed");
        let signed = crate::sigv4_request_signing::signed_request(
            built,
            signing_name,
            region,
            &self.key_id,
            &self.secret,
        );
        let (parts, payload) = signed.into_parts();
        let request = http::Request::from_parts(parts, Bytes::from(payload));
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        (status, String::from_utf8_lossy(response.body()).into_owned())
    }

    /// One CloudFormation action over its `awsQuery` wire, signed for `region`.
    async fn cloudformation(
        &self,
        region: &str,
        action: &str,
        members: &[(&str, &str)],
    ) -> (u16, String) {
        let mut body = format!("Action={action}&Version=2010-05-15");
        for (key, value) in members {
            body.push('&');
            body.push_str(&form_encode(key));
            body.push('=');
            body.push_str(&form_encode(value));
        }
        self.send(
            CLOUDFORMATION,
            region,
            "POST",
            "/",
            &[("content-type", "application/x-www-form-urlencoded")],
            body.into_bytes(),
        )
        .await
    }

    /// One Amazon S3 read of a bucket's sub-resource: `GET /<bucket>?<sub_resource>`, addressed at
    /// `region`'s own endpoint and signed for it.
    async fn s3_read(&self, region: &str, bucket: &str, sub_resource: &str) -> (u16, String) {
        self.send(
            S3,
            region,
            "GET",
            &format!("/{bucket}?{sub_resource}"),
            &[],
            Vec::new(),
        )
        .await
    }

    /// `GetWorkGroup` for `name` at `region`'s own Amazon Athena endpoint: the model binds it to
    /// `GET /workgroups/{WorkGroup}` and its whole input travels in that label, so the request
    /// carries no body.
    async fn work_group(&self, region: &str, name: &str) -> (u16, Value) {
        let (status, answered) = self
            .send(
                ATHENA,
                region,
                "GET",
                &format!("/workgroups/{name}"),
                &[("content-type", "application/json")],
                Vec::new(),
            )
            .await;
        (
            status,
            serde_json::from_str(&answered).unwrap_or(Value::Null),
        )
    }

    /// The stack's status, polled until it is terminal or [`TERMINAL_WAIT`] passes — the wait a
    /// client makes on a stack — with the answer it was last read from.
    async fn settled(&self, case: &str, region: &str, stack_id: &str) -> (String, String) {
        let deadline = Instant::now() + TERMINAL_WAIT;
        loop {
            let (status, body) = self
                .cloudformation(region, "DescribeStacks", &[("StackName", stack_id)])
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: DescribeStacks must answer, got {status} with body {body}"
            );
            let reported = element(&body, "StackStatus");
            if TERMINAL_STATUSES.contains(&reported.as_str()) {
                return (reported, body);
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the stack must reach a terminal status, last reported \
                 {reported:?} in {body}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// Every `ResourceStatusReason` the stack's events carry, for the failure message of a row
    /// whose stack did not settle where the rule says it must.
    async fn failure_reasons(&self, region: &str, stack_id: &str) -> Vec<String> {
        let (_, body) = self
            .cloudformation(region, "DescribeStackEvents", &[("StackName", stack_id)])
            .await;
        elements(&body, "ResourceStatusReason")
    }
}

/// One row: the Region the caller addresses, another Region the regional resources may NOT be
/// held in, and the form the template names its resources in.
struct Row {
    case: &'static str,
    region: &'static str,
    /// Empty for `us-east-1`, whose buckets carry no location constraint at all ("buckets in
    /// Region us-east-1 have a LocationConstraint of null").
    location: &'static str,
    /// Another Region's endpoint, which holds nothing this stack created.
    elsewhere: &'static str,
    /// The bucket name the template states, or `None` where it states none and CloudFormation
    /// generates it — the form the reported templates are written in.
    declared_bucket: Option<&'static str>,
    /// The workgroup name the template states, under the same rule.
    declared_work_group: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "the default Region, where the endpoint and the scope agree either way",
        region: "us-east-1",
        location: "",
        elsewhere: "us-west-2",
        declared_bucket: Some("athresults-named-store-us-east-1"),
        declared_work_group: Some("athresults-named-us-east-1"),
    },
    Row {
        case: "the Region of the reported deployment",
        region: "us-west-2",
        location: "us-west-2",
        elsewhere: "us-east-1",
        declared_bucket: Some("athresults-named-store-us-west-2"),
        declared_work_group: Some("athresults-named-us-west-2"),
    },
    Row {
        case: "a Region of another geography, with both names left to CloudFormation",
        region: "eu-central-1",
        location: "eu-central-1",
        elsewhere: "us-east-1",
        declared_bucket: None,
        declared_work_group: None,
    },
    Row {
        case: "a Region on the other side of the world, with both names left to CloudFormation",
        region: "ap-southeast-2",
        location: "ap-southeast-2",
        elsewhere: "eu-central-1",
        declared_bucket: None,
        declared_work_group: None,
    },
];

/// The stack name a row deploys under: one per row, because a row reads its own stack.
fn stack_of(row: &Row) -> String {
    format!("athresults-{}", row.region)
}

/// The template a row deploys: the reported estate's shape — a tagged results bucket, and the
/// workgroup whose `ResultConfiguration$OutputLocation` is an `Fn::Sub` over that bucket's own
/// reference, enforcing the configuration on every query that runs in it.
fn template(row: &Row) -> String {
    let mut bucket = json!({
        "Tags": [{ "Key": TAG_KEY, "Value": TAG_VALUE }]
    });
    if let Some(name) = row.declared_bucket {
        bucket["BucketName"] = json!(name);
    }
    let mut work_group = json!({
        "Description": WORK_GROUP_DESCRIPTION,
        "RecursiveDeleteOption": true,
        "WorkGroupConfiguration": {
            "EnforceWorkGroupConfiguration": true,
            "PublishCloudWatchMetricsEnabled": true,
            "ResultConfiguration": {
                "OutputLocation": {
                    "Fn::Sub": format!("s3://${{{BUCKET_ID}}}/{RESULTS_PREFIX}")
                }
            }
        }
    });
    if let Some(name) = row.declared_work_group {
        work_group["Name"] = json!(name);
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "an Athena workgroup writing its results into a bucket this stack owns",
        "Resources": {
            BUCKET_ID: {
                "Type": "AWS::S3::Bucket",
                "DeletionPolicy": "Delete",
                "Properties": bucket
            },
            WORK_GROUP_ID: {
                "Type": "AWS::Athena::WorkGroup",
                "Properties": work_group
            }
        },
        "Outputs": {
            BUCKET_OUTPUT: { "Value": { "Ref": BUCKET_ID } },
            WORK_GROUP_OUTPUT: { "Value": { "Ref": WORK_GROUP_ID } }
        }
    })
    .to_string()
}

/// Whether `name` satisfies `WorkGroupName`'s own pattern and length bound.
fn is_legal_work_group_name(name: &str) -> bool {
    (1..=MAX_WORK_GROUP_NAME).contains(&name.len())
        && name.chars().all(|character| {
            character.is_ascii_alphanumeric()
                || character == '.'
                || character == '_'
                || character == '-'
        })
}

/// One published output, or a panic naming the case and the answer it was missing from.
fn published(case: &str, described: &str, key: &str) -> String {
    outputs_of(described)
        .get(key)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected an output {key:?} in {described}"))
}

/// The error code an Amazon Athena refusal carries, read from the `__type` its `awsJson`-shaped
/// envelope states.
fn refusal_code(answered: &Value) -> String {
    answered
        .get("__type")
        .and_then(Value::as_str)
        .map(|code| code.rsplit('#').next().unwrap_or(code).to_string())
        .unwrap_or_default()
}

/// RULE: a stack deployed through a Region's endpoint creates its results bucket and the
/// workgroup over it in THAT Region, reaching `CREATE_COMPLETE`, and the results location the
/// workgroup is held under names the bucket the deployment really created.
#[test]
fn an_athena_workgroup_over_its_stacks_bucket_deploys_in_every_region() {
    std::thread::Builder::new()
        .name("cfn-athena-results-bucket-regions".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .expect("build a current-thread runtime");
            runtime.block_on(drive());
        })
        .expect("spawn the sized thread")
        .join()
        .expect("the suite thread runs to completion");
}

/// The three services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them, with request authentication ON.
fn emulator() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(true);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_athena_amazonathena::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    let published = ::emulator_server::SigV4Authenticator::minted_credentials()
        .expect("turning authentication on publishes this process's keys");
    Emulator {
        router,
        key_id: published.access_key_id.clone(),
        secret: published.secret_access_key.clone(),
    }
}

/// Every row against one emulator: each row deploys under a stack name of its own, so one
/// Region's estate is never another's.
async fn drive() {
    let emulator = emulator();
    for row in ROWS {
        let case = row.case;
        let region = row.region;
        let stack = stack_of(row);

        let (status, created) = emulator
            .cloudformation(
                region,
                "CreateStack",
                &[("StackName", &stack), ("TemplateBody", &template(row))],
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateStack must be accepted, got {status} with body {created}"
        );
        let stack_id = element(&created, "StackId");
        assert!(
            !stack_id.is_empty(),
            "case {case:?}: CreateStack must report a StackId, got {created}"
        );

        // 1. The estate deploys in the Region its caller addressed: no resource of it is refused
        // for the endpoint the deployment's own calls reached.
        let (settled, described) = emulator.settled(case, region, &stack_id).await;
        assert_eq!(
            settled,
            CREATE_COMPLETE,
            "case {case:?}: a stack deployed at {region}'s endpoint must reach \
             {CREATE_COMPLETE}, got {settled:?}; the failures it reported: {:?}; last answer \
             {described}",
            emulator.failure_reasons(region, &stack_id).await
        );

        // 2. Both references resolve to what the creates really made.
        let bucket = published(case, &described, BUCKET_OUTPUT);
        match row.declared_bucket {
            Some(declared) => assert_eq!(
                bucket, declared,
                "case {case:?}: a bucket the template names keeps that name, got {bucket:?}"
            ),
            None => assert!(
                is_legal_bucket_name(&bucket),
                "case {case:?}: a generated bucket name must satisfy Amazon S3's naming rules, \
                 got {bucket:?}"
            ),
        }
        let work_group = published(case, &described, WORK_GROUP_OUTPUT);
        match row.declared_work_group {
            Some(declared) => assert_eq!(
                work_group, declared,
                "case {case:?}: a workgroup the template names keeps that name, got \
                 {work_group:?}"
            ),
            None => assert!(
                is_legal_work_group_name(&work_group),
                "case {case:?}: a generated workgroup name must satisfy WorkGroupName's pattern, \
                 got {work_group:?}"
            ),
        }

        // 3. Amazon S3 holds that bucket, at the endpoint of the Region the stack was deployed
        // in, with the tags the declaration asked for — a call the provider makes only after the
        // bucket exists, and so one a wrongly addressed endpoint refuses in its turn.
        let (status, located) = emulator.s3_read(region, &bucket, "location").await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetBucketLocation({bucket:?}) at {region}'s endpoint must answer 200, \
             got {status} with body {located}"
        );
        // The element carries the service's own `xmlns`, so the BLOCK is read rather than a bare
        // `<LocationConstraint>` tag.
        let reported = block_of(&located, "LocationConstraint")
            .unwrap_or_default()
            .trim()
            .to_string();
        assert_eq!(
            reported, row.location,
            "case {case:?}: expected LocationConstraint {:?}, got {reported:?} in {located}",
            row.location
        );

        let (status, tagged) = emulator.s3_read(region, &bucket, "tagging").await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetBucketTagging({bucket:?}) must answer 200, got {status} with body \
             {tagged}"
        );
        let tags = tag_set_of(&tagged);
        assert_eq!(
            tags.get(TAG_KEY).map(String::as_str),
            Some(TAG_VALUE),
            "case {case:?}: expected the declared tag on the bucket, got {tags:?}"
        );

        // 4. Amazon Athena holds the workgroup, in the stack's Region, with the configuration the
        // declaration asked for — and its results location names the bucket the deployment really
        // created, which is what the `Fn::Sub` over the bucket's reference had to resolve to.
        let (status, answered) = emulator.work_group(region, &work_group).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetWorkGroup({work_group:?}) in {region} must answer 200, got \
             {status} with body {answered}"
        );
        let held = answered.get("WorkGroup").cloned().unwrap_or(Value::Null);
        assert_eq!(
            held.get("Name").and_then(Value::as_str),
            Some(work_group.as_str()),
            "case {case:?}: expected the workgroup the stack published, got {held}"
        );
        assert_eq!(
            held.get("State").and_then(Value::as_str),
            Some(ENABLED),
            "case {case:?}: expected a created workgroup to be {ENABLED}, got {held}"
        );
        assert_eq!(
            held.get("Description").and_then(Value::as_str),
            Some(WORK_GROUP_DESCRIPTION),
            "case {case:?}: expected the declared description, got {held}"
        );
        assert_eq!(
            held.pointer("/Configuration/EnforceWorkGroupConfiguration")
                .and_then(Value::as_bool),
            Some(true),
            "case {case:?}: expected the declared enforcement, got {held}"
        );
        assert_eq!(
            held.pointer("/Configuration/PublishCloudWatchMetricsEnabled")
                .and_then(Value::as_bool),
            Some(true),
            "case {case:?}: expected the declared metrics publication, got {held}"
        );
        let location = held
            .pointer("/Configuration/ResultConfiguration/OutputLocation")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            location,
            format!("s3://{bucket}/{RESULTS_PREFIX}"),
            "case {case:?}: expected the workgroup to write its results into the bucket the stack \
             created, got {location:?} in {held}"
        );

        // ...and only there: a workgroup exists in the Region it was created in, so another
        // Region's endpoint holds nothing of it.
        let (status, elsewhere) = emulator.work_group(row.elsewhere, &work_group).await;
        assert_eq!(
            status,
            INVALID_REQUEST_STATUS,
            "case {case:?}: GetWorkGroup({work_group:?}) at {}'s endpoint must be refused, got \
             {status} with body {elsewhere}",
            row.elsewhere
        );
        assert_eq!(
            refusal_code(&elsewhere),
            INVALID_REQUEST,
            "case {case:?}: expected {INVALID_REQUEST} from {}'s endpoint, got {elsewhere}",
            row.elsewhere
        );

        // 5. The teardown makes those same calls again, so a Region that cannot be deployed in
        // cannot be torn down in either — and both services release what the stack owned.
        let (status, deleted) = emulator
            .cloudformation(region, "DeleteStack", &[("StackName", &stack_id)])
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteStack must be accepted, got {status} with body {deleted}"
        );
        let (settled, redescribed) = emulator.settled(case, region, &stack_id).await;
        assert_eq!(
            settled,
            DELETE_COMPLETE,
            "case {case:?}: the deleted stack must reach {DELETE_COMPLETE}, got {settled:?}; the \
             failures it reported: {:?}; last answer {redescribed}",
            emulator.failure_reasons(region, &stack_id).await
        );

        let (status, gone) = emulator.s3_read(region, &bucket, "location").await;
        assert_eq!(
            status, 404,
            "case {case:?}: the deleted stack's bucket must be gone from Amazon S3, got {status} \
             with body {gone}"
        );
        let (status, released) = emulator.work_group(region, &work_group).await;
        assert_eq!(
            status,
            INVALID_REQUEST_STATUS,
            "case {case:?}: the deleted stack's workgroup must be gone from Amazon Athena, got \
             {status} with body {released}"
        );
        assert_eq!(
            refusal_code(&released),
            INVALID_REQUEST,
            "case {case:?}: the deleted stack's workgroup must be gone from Amazon Athena, got \
             {status} with body {released}"
        );
    }
}
