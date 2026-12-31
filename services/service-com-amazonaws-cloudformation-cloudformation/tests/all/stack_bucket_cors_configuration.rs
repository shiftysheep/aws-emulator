// SPDX-License-Identifier: CC0-1.0

//! A bucket's CROSS-ORIGIN RESOURCE SHARING configuration as a stack declares it, read back
//! through Amazon S3.
//!
//! RULE: a resource CloudFormation provisions carries, in the service that OWNS it, every
//! sub-resource configuration its declaration states — each applied by the one API call that
//! service publishes for it, since none of them is a member of the create. For an
//! `AWS::S3::Bucket` the whole `CorsConfiguration` is ONE `PutBucketCors`, so a bucket a
//! template declares cross-origin rules for reads back through `GetBucketCors` exactly like a
//! bucket configured through that call — rather than answering `NoSuchCORSConfiguration`, which
//! is the state every bucket is CREATED in and so is indistinguishable from a declaration that
//! never reached S3.
//!
//! The template's spelling is not quite the API's, and the translation is part of the rule: the
//! container's list is `CorsRules` where the API carries `CORSConfiguration$CORSRules`, and
//! inside one rule `Id` is the API's `CORSRule$ID`, `ExposedHeaders` its `ExposeHeaders` and
//! `MaxAge` its `MaxAgeSeconds`.
//!
//! The rows differ along what the rule generalises over: how many rules one bucket declares,
//! which optional members a rule states (an id, allowed headers, exposed headers, a cache age),
//! which methods and origins it allows, a bucket that declares NO cross-origin configuration at
//! all, and the template SPELLING (JSON and YAML). A second case drives the UPDATE half: a
//! changed declaration is applied to the bucket that exists, and a declaration that drops the
//! property leaves it with no cross-origin configuration at all.
//!
//! Every expected value is computed from what the row declares, never read back out of the
//! answer under test.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::stack_lifecycle::{
    call, create_stack, describe_stack, member, router, xml_text, xml_texts,
};
use crate::stack_resource_provisioning::s3;
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The longest this suite waits for a stack to reach its terminal status, and how often it
/// looks. Generous: the wait is for a CONDITION the emulator settles on its own clock, so the
/// deadline only has to outlast a loaded machine, and nothing here asserts on elapsed time.
const DEPLOY_DEADLINE: Duration = Duration::from_secs(60);
const DEPLOY_POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The code Amazon S3 answers `GetBucketCors` with for a bucket carrying no cross-origin
/// configuration.
const NO_SUCH_CORS_CONFIGURATION: &str = "NoSuchCORSConfiguration";

/// Deploy a template and wait for the stack to reach `CREATE_COMPLETE`.
async fn deploy(router: &MultiServiceRouter, case: &str, stack: &str, template: &str) {
    let (http_status, created) = create_stack(router, stack, template, &[]).await;
    assert_eq!(
        http_status, 200,
        "case {case:?}: CreateStack must answer 200, got {http_status} {created}"
    );
    settled(
        router,
        case,
        stack,
        status::CREATE_IN_PROGRESS,
        status::CREATE_COMPLETE,
    )
    .await;
}

/// `UpdateStack` with a new revision of the same template, waited out the same way.
async fn update(router: &MultiServiceRouter, case: &str, stack: &str, template: &str) {
    let (http_status, body) = call(
        router,
        "UpdateStack",
        &[
            member("StackName", stack),
            member("TemplateBody", template),
        ],
    )
    .await;
    assert_eq!(
        http_status, 200,
        "case {case:?}: UpdateStack must answer 200, got {http_status} {body}"
    );
    settled(
        router,
        case,
        stack,
        status::UPDATE_IN_PROGRESS,
        status::UPDATE_COMPLETE,
    )
    .await;
}

/// Look at the stack again until it reports something other than `in_progress`, then assert it
/// reached `expected`.
async fn settled(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    in_progress: &str,
    expected: &str,
) {
    let started = Instant::now();
    let mut described = String::new();
    while started.elapsed() < DEPLOY_DEADLINE {
        let (http_status, body) = describe_stack(router, stack).await;
        assert_eq!(
            http_status, 200,
            "case {case:?}: DescribeStacks must answer 200, got {http_status} {body}"
        );
        described = body;
        let reported = xml_text(&described, "StackStatus");
        if reported.as_deref() != Some(in_progress) && reported.is_some() {
            break;
        }
        tokio::time::sleep(DEPLOY_POLL_INTERVAL).await;
    }
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(expected),
        "case {case:?}: the stack must reach {expected}, got {described}"
    );
}

/// What `GetBucketCors` answered for one bucket.
struct Reported {
    status: u16,
    body: String,
}

impl Reported {
    /// Every value of `tag` the configuration carries, in document order — which is the order
    /// the declaration listed the rules in.
    fn texts(&self, tag: &str) -> Vec<String> {
        xml_texts(&self.body, tag)
    }

    /// The `Code` of the error envelope the answer carries, or the empty string for an answer
    /// that is no refusal.
    fn error_code(&self) -> String {
        xml_text(&self.body, "Code").unwrap_or_default()
    }
}

/// `GET /<bucket>?cors` — `GetBucketCors`, as a client of the bucket reads it.
async fn cors(router: &MultiServiceRouter, bucket: &str) -> Reported {
    let answer = s3(router, "GET", &format!("/{bucket}?cors"), b"").await;
    Reported {
        status: answer.status,
        body: answer.body,
    }
}

/// One row of the create table: the case, the bucket the declaration names, and the
/// `(element, values)` pairs `GetBucketCors` must report, each list in document order — an empty
/// list of pairs for a bucket that must have no cross-origin configuration at all.
struct Row {
    case: &'static str,
    bucket: &'static str,
    reported: Vec<(&'static str, Vec<&'static str>)>,
}

/// The stack whose buckets declare each form of cross-origin configuration, in JSON.
const JSON_TEMPLATE: &str = r#"{"Resources":{
     "MinimalBucket":{"Type":"AWS::S3::Bucket","Properties":{
       "BucketName":"stack-cors-minimal",
       "CorsConfiguration":{"CorsRules":[
         {"AllowedMethods":["GET"],"AllowedOrigins":["*"]}]}}},
     "FullBucket":{"Type":"AWS::S3::Bucket","Properties":{
       "BucketName":"stack-cors-full",
       "CorsConfiguration":{"CorsRules":[
         {"Id":"browser-uploads",
          "AllowedHeaders":["*"],
          "AllowedMethods":["GET","PUT","POST"],
          "AllowedOrigins":["https://app.example.com"],
          "ExposedHeaders":["ETag","x-amz-request-id"],
          "MaxAge":3000}]}}},
     "SeveralRulesBucket":{"Type":"AWS::S3::Bucket","Properties":{
       "BucketName":"stack-cors-several",
       "CorsConfiguration":{"CorsRules":[
         {"Id":"reads","AllowedMethods":["GET","HEAD"],"AllowedOrigins":["*"]},
         {"Id":"writes","AllowedMethods":["PUT"],
          "AllowedOrigins":["https://one.example","https://two.example"]}]}}},
     "PlainBucket":{"Type":"AWS::S3::Bucket","Properties":{
       "BucketName":"stack-cors-plain"}}}}"#;

/// The same rule in YAML, with a rule carrying a cache age quoted as a scalar: the template
/// SPELLING is one of the dimensions the rule generalises over.
const YAML_TEMPLATE: &str = concat!(
    "Resources:\n",
    "  ArchiveBucket:\n",
    "    Type: AWS::S3::Bucket\n",
    "    Properties:\n",
    "      BucketName: stack-cors-archive\n",
    "      CorsConfiguration:\n",
    "        CorsRules:\n",
    "          - Id: archive-reads\n",
    "            AllowedMethods:\n",
    "              - GET\n",
    "            AllowedOrigins:\n",
    "              - https://archive.example\n",
    "            MaxAge: \"600\"\n",
);

#[tokio::test]
async fn a_bucket_a_stack_declares_carries_the_cors_configuration_it_declared() {
    let router = router();
    deploy(
        &router,
        "four buckets, in JSON: each form of declared cross-origin configuration",
        "stack-cors-json",
        JSON_TEMPLATE,
    )
    .await;
    deploy(
        &router,
        "one bucket, in YAML: a rule with a quoted cache age",
        "stack-cors-yaml",
        YAML_TEMPLATE,
    )
    .await;

    let rows: [Row; 5] = [
        Row {
            case: "one rule stating only the two required lists",
            bucket: "stack-cors-minimal",
            reported: vec![
                ("AllowedMethod", vec!["GET"]),
                ("AllowedOrigin", vec!["*"]),
            ],
        },
        Row {
            case: "one rule stating every member the structure publishes",
            bucket: "stack-cors-full",
            reported: vec![
                ("ID", vec!["browser-uploads"]),
                ("AllowedHeader", vec!["*"]),
                ("AllowedMethod", vec!["GET", "PUT", "POST"]),
                ("AllowedOrigin", vec!["https://app.example.com"]),
                ("ExposeHeader", vec!["ETag", "x-amz-request-id"]),
                ("MaxAgeSeconds", vec!["3000"]),
            ],
        },
        Row {
            case: "two rules, kept in the order the declaration lists them",
            bucket: "stack-cors-several",
            reported: vec![
                ("ID", vec!["reads", "writes"]),
                ("AllowedMethod", vec!["GET", "HEAD", "PUT"]),
                (
                    "AllowedOrigin",
                    vec!["*", "https://one.example", "https://two.example"],
                ),
            ],
        },
        Row {
            case: "no cross-origin configuration declared at all",
            bucket: "stack-cors-plain",
            reported: Vec::new(),
        },
        Row {
            case: "a rule with a quoted cache age declared in YAML",
            bucket: "stack-cors-archive",
            reported: vec![
                ("ID", vec!["archive-reads"]),
                ("AllowedMethod", vec!["GET"]),
                ("AllowedOrigin", vec!["https://archive.example"]),
                ("MaxAgeSeconds", vec!["600"]),
            ],
        },
    ];

    for Row {
        case,
        bucket,
        reported,
    } in &rows
    {
        let answer = cors(&router, bucket).await;
        if reported.is_empty() {
            // A bucket that declared none keeps the state every bucket is created in.
            assert_eq!(
                answer.status, 404,
                "case {case:?}: GetBucketCors({bucket:?}) must answer 404, got {} {}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.error_code(),
                NO_SUCH_CORS_CONFIGURATION,
                "case {case:?}: expected {NO_SUCH_CORS_CONFIGURATION:?}, got {:?} ({})",
                answer.error_code(),
                answer.body
            );
            continue;
        }
        assert_eq!(
            answer.status, 200,
            "case {case:?}: GetBucketCors({bucket:?}) must answer 200, got {} {}",
            answer.status, answer.body
        );
        for (element, expected) in reported {
            let found = answer.texts(element);
            assert_eq!(
                found, *expected,
                "case {case:?}: {bucket:?} must report {element} {expected:?}, got {found:?} \
                 ({})",
                answer.body
            );
        }
        // A rule that declared no exposed header must not report one either: a configuration
        // the deployment invented members for is as wrong as one it never applied.
        if !reported.iter().any(|(element, _)| *element == "ExposeHeader") {
            let found = answer.texts("ExposeHeader");
            assert!(
                found.is_empty(),
                "case {case:?}: {bucket:?} must report no ExposeHeader, got {found:?} ({})",
                answer.body
            );
        }
    }
}

/// The bucket every revision of the update case declares.
const UPDATED_BUCKET: &str = "stack-cors-updated";

/// The template one revision of the update case deploys: the bucket under its fixed name, with
/// the cross-origin configuration the revision declares (and none at all for `None`).
fn revision(declared: Option<Value>) -> String {
    let mut properties = json!({"BucketName": UPDATED_BUCKET});
    if let (Some(target), Some(configuration)) = (properties.as_object_mut(), declared) {
        target.insert("CorsConfiguration".to_string(), configuration);
    }
    json!({"Resources": {"Store": {"Type": "AWS::S3::Bucket", "Properties": properties}}})
        .to_string()
}

/// One revision of the update case: the case, the configuration it declares (`None` for a
/// revision that declares none at all), and the `(element, values)` pairs `GetBucketCors` must
/// report afterwards.
type Revision = (
    &'static str,
    Option<Value>,
    Vec<(&'static str, Vec<&'static str>)>,
);

#[tokio::test]
async fn a_changed_cors_declaration_is_applied_to_the_bucket_that_exists() {
    let router = router();
    let stack = "stack-cors-updates";
    deploy(
        &router,
        "the first revision: one rule allowing reads from anywhere",
        stack,
        &revision(Some(json!({"CorsRules": [
            {"Id": "reads", "AllowedMethods": ["GET"], "AllowedOrigins": ["*"]}
        ]}))),
    )
    .await;

    // The rows differ along what CHANGED: the methods a rule allows, a second rule added beside
    // the first, the rule set narrowed back to one, and the property dropped altogether.
    let revisions: [Revision; 4] = [
        (
            "another method allowed by the same rule",
            Some(json!({"CorsRules": [
                {"Id": "reads", "AllowedMethods": ["GET", "HEAD"], "AllowedOrigins": ["*"]}
            ]})),
            vec![
                ("ID", vec!["reads"]),
                ("AllowedMethod", vec!["GET", "HEAD"]),
                ("AllowedOrigin", vec!["*"]),
            ],
        ),
        (
            "a second rule added beside the first",
            Some(json!({"CorsRules": [
                {"Id": "reads", "AllowedMethods": ["GET", "HEAD"], "AllowedOrigins": ["*"]},
                {"Id": "writes", "AllowedMethods": ["PUT"],
                 "AllowedOrigins": ["https://app.example.com"], "MaxAge": 120}
            ]})),
            vec![
                ("ID", vec!["reads", "writes"]),
                ("AllowedMethod", vec!["GET", "HEAD", "PUT"]),
                ("AllowedOrigin", vec!["*", "https://app.example.com"]),
                ("MaxAgeSeconds", vec!["120"]),
            ],
        ),
        (
            "the rule set narrowed back to one rule",
            Some(json!({"CorsRules": [
                {"Id": "writes", "AllowedMethods": ["PUT"],
                 "AllowedOrigins": ["https://app.example.com"]}
            ]})),
            vec![
                ("ID", vec!["writes"]),
                ("AllowedMethod", vec!["PUT"]),
                ("AllowedOrigin", vec!["https://app.example.com"]),
            ],
        ),
        ("the cross-origin configuration dropped", None, Vec::new()),
    ];

    for (case, declared, reported) in revisions {
        update(&router, case, stack, &revision(declared)).await;
        let answer = cors(&router, UPDATED_BUCKET).await;
        if reported.is_empty() {
            assert_eq!(
                answer.status, 404,
                "case {case:?}: GetBucketCors must answer 404, got {} {}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.error_code(),
                NO_SUCH_CORS_CONFIGURATION,
                "case {case:?}: expected {NO_SUCH_CORS_CONFIGURATION:?}, got {:?} ({})",
                answer.error_code(),
                answer.body
            );
            continue;
        }
        assert_eq!(
            answer.status, 200,
            "case {case:?}: GetBucketCors must answer 200, got {} {}",
            answer.status, answer.body
        );
        for (element, expected) in &reported {
            let found = answer.texts(element);
            assert_eq!(
                found, *expected,
                "case {case:?}: expected {element} {expected:?}, got {found:?} ({})",
                answer.body
            );
        }
    }
}
