// SPDX-License-Identifier: CC0-1.0

//! The Amazon S3 → AWS Lambda → Amazon OpenSearch Service pipeline a stack deploys, deployed
//! AND exercised in a Region other than the one this emulator treats as its default.
//!
//! RULE under test: **a deployment and every in-process call it makes are addressed at the
//! endpoint of the Region they are signed for — the stack's own — so a pipeline stack deploys
//! its bucket, its indexing function, that function's execution role and its search domain in
//! whichever Region the client created the stack in, the bucket is HELD in that Region, and the
//! object written into it afterwards runs the function whose own signed calls reach that same
//! Region's services, leaving the document readable at the address the domain published.** The
//! Region in a SigV4 credential scope is part of the signing key, so it states which Region's
//! endpoint a request was built for; Amazon S3 holds that scope against the Region of the bucket
//! the request addresses and serves the request when the two agree, which is the case for every
//! call a provider makes at the endpoint of the Region it signs for.
//!
//! Why it matters: a client deploying this pipeline anywhere but one fixed Region otherwise
//! watches the bucket fail — the deployment's own call refused for an authorization header no
//! client wrote — the stack settle `ROLLBACK_COMPLETE`, and the bucket it half-created left
//! behind, so no S3-to-Lambda-to-search pipeline is deployable there at all.
//!
//! The rows differ along what the rule generalises over: the REGION the whole estate is deployed
//! and exercised in — one of the default's own geography and one on the other side of the world,
//! neither of them the Region in which an endpoint and a credential scope agree by accident —
//! and, with them, the key written and the document it carries. The sibling suite
//! [`crate::s3_notification_indexes_into_its_opensearch_domain`] drives this same pipeline in
//! the default Region, where the defect this suite is about can never show; the handler it
//! deploys is the one this suite deploys too, so the two cannot drift on what the function does.
//!
//! Five crates have to agree for a row to pass (CloudFormation deploys the estate, Amazon S3
//! places the bucket and evaluates the notification, Lambda runs the handler, IAM and STS answer
//! for the execution role the handler's own calls are signed as, and Amazon OpenSearch Service
//! serves the signed index and read), so the suite lives here.
//!
//! Nothing here sleeps for a span expecting work to be done: every wait looks again for the
//! CONDITION it needs — the stack reaching its terminal status, the document becoming readable —
//! until it holds or a deadline far beyond the spans this emulator gives those transitions
//! passes, so a loaded host cannot decide any outcome.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{authorization, elements, opt_element, outputs_of, query};
use crate::s3_notification_indexes_into_its_opensearch_domain::INDEXING_HANDLER;

/// CloudFormation's own API version, which every call of its awsQuery wire carries.
const CLOUDFORMATION_VERSION: &str = "2010-05-15";

/// The `StackStatus` a deployment that created everything reaches.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The suffix every `StackStatus` of a deployment still under way ends in, which is what says
/// there is more to wait for rather than a status to judge.
const IN_PROGRESS: &str = "IN_PROGRESS";

/// The engine release every deployed domain runs.
const ENGINE_VERSION: &str = "OpenSearch_2.11";

/// The index the handler writes each object it is handed into.
const INDEX: &str = "documents";

/// The `Capabilities` a template declaring an IAM resource has to acknowledge ("you must
/// explicitly acknowledge that your stack template contains certain capabilities").
const IAM_CAPABILITY: &str = "CAPABILITY_IAM";

/// How long a row waits for the work the clock owes — the stack's resources coming up, and the
/// asynchronous delivery of an object event — and how often it looks while waiting. Both
/// deadlines are generous next to the spans this emulator gives those transitions, so neither
/// decides an outcome on a loaded host.
const STACK_DEADLINE: Duration = Duration::from_secs(60);
const DOCUMENT_DEADLINE: Duration = Duration::from_secs(30);
const LOOK: Duration = Duration::from_millis(100);

/// The header Amazon S3 reports a bucket's own Region in — the modelled binding of
/// `HeadBucketOutput$BucketRegion` — which is what tells a client which Region holds the bucket.
const BUCKET_REGION_HEADER: &str = "x-amz-bucket-region";

/// One row: the Region the estate is deployed and exercised in, the names it is deployed under,
/// and the object written into the deployed bucket afterwards.
struct Row {
    case: &'static str,
    region: &'static str,
    stack: &'static str,
    bucket: &'static str,
    key: &'static str,
    document: &'static str,
}

/// The Regions this rule is read over. Neither is the Region this emulator treats as its default
/// — a deployment there reaches the endpoint it signed for whether or not the rule holds, so it
/// could never show the defect; the sibling suite named in this module's docs covers it.
const ROWS: &[Row] = &[
    Row {
        case: "a Region of the default's own geography",
        region: "us-west-2",
        stack: "regional-search-pipeline-usw2",
        bucket: "regional-search-pipeline-usw2-landing",
        key: "items/widget-1.json",
        document: r#"{"id":"widget-1","title":"a widget","qty":7}"#,
    },
    Row {
        case: "a Region on the other side of the world",
        region: "ap-southeast-2",
        stack: "regional-search-pipeline-apse2",
        bucket: "regional-search-pipeline-apse2-landing",
        key: "feed/latest.json",
        document: r#"{"id":"latest","title":"the feed","qty":0}"#,
    },
];

/// The emulator as it is ASSEMBLED, on one engine: the calls the deployment makes and the ones
/// the running handler makes are dispatched back into this same router, so the bucket, the
/// function and the domain a row reads are the ones its stack created.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = aws_emulator_router::build_router(engine);
    router.set_request_authentication(false);
    router
}

/// The whole pipeline as ONE stack: the search domain whose access policy names the indexer's
/// role, the indexing function configured with the address that domain publishes, the grant
/// Amazon S3 needs to invoke it, and the landing bucket whose notification configuration names
/// it. Nothing in it names a Region: the Region is the one the stack is created in.
fn pipeline_template(bucket: &str) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "IndexerRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": { "Service": "lambda.amazonaws.com" },
                            "Action": "sts:AssumeRole",
                        }],
                    },
                    "Policies": [{
                        "PolicyName": "index-the-object",
                        "PolicyDocument": {
                            "Version": "2012-10-17",
                            "Statement": [{
                                "Effect": "Allow",
                                "Action": ["s3:GetObject", "es:ESHttp*", "logs:*"],
                                "Resource": "*",
                            }],
                        },
                    }],
                },
            },
            "SearchDomain": {
                "Type": "AWS::OpenSearchService::Domain",
                "Properties": {
                    "EngineVersion": ENGINE_VERSION,
                    "ClusterConfig": { "InstanceType": "t3.small.search", "InstanceCount": 1 },
                    "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
                    "AccessPolicies": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": { "AWS": { "Fn::GetAtt": ["IndexerRole", "Arn"] } },
                            "Action": "es:ESHttp*",
                            "Resource": "*",
                        }],
                    },
                },
            },
            "Indexer": {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "Runtime": "python3.12",
                    "Handler": "index.handler",
                    "Role": { "Fn::GetAtt": ["IndexerRole", "Arn"] },
                    "Timeout": 30,
                    "Environment": {
                        "Variables": {
                            "SEARCH_ENDPOINT": { "Fn::GetAtt": ["SearchDomain", "DomainEndpoint"] },
                            "SEARCH_INDEX": INDEX,
                        },
                    },
                    "Code": { "ZipFile": INDEXING_HANDLER },
                },
            },
            "InvokePermission": {
                "Type": "AWS::Lambda::Permission",
                "Properties": {
                    "FunctionName": { "Fn::GetAtt": ["Indexer", "Arn"] },
                    "Action": "lambda:InvokeFunction",
                    "Principal": "s3.amazonaws.com",
                    "SourceArn": format!("arn:aws:s3:::{bucket}"),
                },
            },
            "LandingBucket": {
                "Type": "AWS::S3::Bucket",
                "DependsOn": "InvokePermission",
                "Properties": {
                    "BucketName": bucket,
                    "NotificationConfiguration": {
                        "LambdaConfigurations": [{
                            "Event": "s3:ObjectCreated:*",
                            "Function": { "Fn::GetAtt": ["Indexer", "Arn"] },
                        }],
                    },
                },
            },
        },
        "Outputs": {
            "DomainEndpoint": { "Value": { "Fn::GetAtt": ["SearchDomain", "DomainEndpoint"] } },
            "FunctionArn": { "Value": { "Fn::GetAtt": ["Indexer", "Arn"] } },
        },
    })
    .to_string()
}

/// One request against a REST surface of this emulator: the status, the bound response headers
/// and the body it was served. `host` is the address the call is made at — a Region's own service
/// endpoint, or the address a domain PUBLISHES — and `signing_name` with `region` is the
/// credential scope it is signed under, which is what routes it and what each handler reads its
/// Region from.
async fn rest(
    router: &MultiServiceRouter,
    host: &str,
    signing_name: &str,
    region: &str,
    method: &str,
    path: &str,
    body: &[u8],
) -> (u16, ::http::HeaderMap, String) {
    let request = ::http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header("content-type", "application/json")
        .header("authorization", authorization(signing_name, region))
        .body(Bytes::copy_from_slice(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let headers = response.headers().clone();
    let served = String::from_utf8_lossy(response.body()).into_owned();
    (status, headers, served)
}

/// One request at a Region's own Amazon S3 endpoint, signed for that same Region — the way a
/// client that deployed there addresses the bucket it created.
async fn s3(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    path: &str,
    body: &[u8],
) -> (u16, ::http::HeaderMap, String) {
    let host = format!("s3.{region}.amazonaws.com");
    rest(router, &host, "s3", region, method, path, body).await
}

/// One request at the address a domain PUBLISHES, dialled the way a client dials it — the host
/// (and any path prefix) of that address, signed for the Region the domain is in.
async fn at_address(
    router: &MultiServiceRouter,
    address: &str,
    region: &str,
    path: &str,
) -> (u16, Value) {
    let (host, prefix) = match address.split_once('/') {
        Some((host, under)) => (host.to_string(), format!("/{under}")),
        None => (address.to_string(), String::new()),
    };
    let (status, _headers, body) = rest(
        router,
        &host,
        "es",
        region,
        "GET",
        &format!("{prefix}{path}"),
        b"",
    )
    .await;
    (status, serde_json::from_str(&body).unwrap_or(Value::Null))
}

/// The reasons the stack recorded for its resources, newest first — what a client reads to learn
/// WHY a deployment did not complete.
async fn recorded_reasons(router: &MultiServiceRouter, row: &Row) -> Vec<String> {
    let (_code, body) = query(
        router,
        "cloudformation",
        row.region,
        CLOUDFORMATION_VERSION,
        "DescribeStackEvents",
        &[("StackName", row.stack)],
    )
    .await;
    elements(&body, "ResourceStatusReason")
}

/// Create the row's stack and answer the status its submission was served.
async fn create_stack(router: &MultiServiceRouter, row: &Row) -> (u16, String) {
    query(
        router,
        "cloudformation",
        row.region,
        CLOUDFORMATION_VERSION,
        "CreateStack",
        &[
            ("StackName", row.stack),
            ("TemplateBody", &pipeline_template(row.bucket)),
            ("Capabilities.member.1", IAM_CAPABILITY),
        ],
    )
    .await
}

/// Look at the row's stack again until it leaves `*_IN_PROGRESS`, and answer the outputs of the
/// completed deployment — failing with what the stack recorded for anything else.
async fn deployed_outputs(router: &MultiServiceRouter, row: &Row) -> BTreeMap<String, String> {
    let case = row.case;
    let deadline = Instant::now() + STACK_DEADLINE;
    loop {
        let (code, body) = query(
            router,
            "cloudformation",
            row.region,
            CLOUDFORMATION_VERSION,
            "DescribeStacks",
            &[("StackName", row.stack)],
        )
        .await;
        let reported = opt_element(&body, "StackStatus").unwrap_or_default();
        if reported == CREATE_COMPLETE {
            return outputs_of(&body);
        }
        let waiting = reported.ends_with(IN_PROGRESS);
        if !waiting || Instant::now() >= deadline {
            let reasons = recorded_reasons(router, row).await;
            panic!(
                "case {case:?}: the pipeline stack must reach {CREATE_COMPLETE} in {}, got \
                 {reported:?} ({code} {body}); the stack recorded {reasons:?}",
                row.region
            );
        }
        tokio::time::sleep(LOOK).await;
    }
}

/// Look again for the document the handler indexes until the domain serves it, and answer the
/// last answer it gave.
async fn awaited_document(
    router: &MultiServiceRouter,
    address: &str,
    region: &str,
    document_id: &str,
) -> (u16, Value) {
    let path = format!("/{INDEX}/_doc/{document_id}");
    let deadline = Instant::now() + DOCUMENT_DEADLINE;
    loop {
        let answer = at_address(router, address, region, &path).await;
        if answer.0 == 200 || Instant::now() >= deadline {
            return answer;
        }
        tokio::time::sleep(LOOK).await;
    }
}

/// Every row: the estate deploys in the row's Region, Amazon S3 holds the bucket THERE, and the
/// object written into it afterwards is indexed into the domain the same stack deployed, readable
/// at the address that domain published.
#[tokio::test]
async fn a_pipeline_stack_deploys_and_indexes_in_the_region_it_was_created_in() {
    let router = build_router();

    // Every row's stack is submitted first, so the Regions' deployments come up alongside each
    // other rather than one after the other: each is then waited on for the status it settles on.
    for row in ROWS {
        let (code, body) = create_stack(&router, row).await;
        assert_eq!(
            code, 200,
            "case {:?}: CreateStack in {} must be accepted, got {code} {body}",
            row.case, row.region
        );
    }

    for row in ROWS {
        let case = row.case;
        let outputs = deployed_outputs(&router, row).await;

        // The function the stack created belongs to the Region the stack was created in, which is
        // what its ARN states.
        let function_arn = outputs.get("FunctionArn").cloned().unwrap_or_default();
        assert!(
            function_arn.starts_with(&format!("arn:aws:lambda:{}:", row.region)),
            "case {case:?}: the deployed function must be a function of {}, got \
             {function_arn:?}",
            row.region
        );

        // Amazon S3 really holds the bucket at THAT Region's endpoint, and reports that Region as
        // the bucket's own.
        let (code, headers, body) =
            s3(&router, row.region, "HEAD", &format!("/{}", row.bucket), b"").await;
        assert_eq!(
            code, 200,
            "case {case:?}: Amazon S3 must hold {} at the {} endpoint, got {code} {body}",
            row.bucket, row.region
        );
        let held_in = headers
            .get(BUCKET_REGION_HEADER)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            held_in, row.region,
            "case {case:?}: the bucket must be reported in {}, got {held_in:?}",
            row.region
        );

        // ...and the address the domain published is one the stack really resolved.
        let address = outputs.get("DomainEndpoint").cloned().unwrap_or_default();
        assert!(
            !address.is_empty(),
            "case {case:?}: the stack must output the address its domain publishes, got \
             {outputs:?}"
        );

        // The write runs the deployed function, whose own calls — the object read and the signed
        // index request — are made in the Region the function belongs to, so the document is
        // readable at the address the domain published.
        let (code, _headers, body) = s3(
            &router,
            row.region,
            "PUT",
            &format!("/{}/{}", row.bucket, row.key),
            row.document.as_bytes(),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: PutObject({:?}) at the {} endpoint must succeed, got {code} {body}",
            row.key, row.region
        );

        let document_id = row.key.replace('/', "_");
        let (code, answered) =
            awaited_document(&router, &address, row.region, &document_id).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the document the handler indexed must be readable at {address:?}, got \
             {code} with {answered}"
        );
        let expected: Value = serde_json::from_str(row.document).unwrap_or_else(|error| {
            panic!("case {case:?}: the row's document must be JSON: {error}")
        });
        assert_eq!(
            answered["_source"], expected,
            "case {case:?}: expected the written document as the indexed _source, got {answered}"
        );
    }
}
