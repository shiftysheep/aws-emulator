// SPDX-License-Identifier: CC0-1.0

//! WHERE a web function's console output says it was produced.
//!
//! RULE: every structured application record a run of a web function's code leaves in its
//! log groups states the Region of the execution environment that wrote it, beside the
//! instant, the level and the line itself — so a consumer that filters, groups or routes a
//! function's records by where they came from reads it off the record. The Region is the one
//! the function whose code ran belongs to, so two functions of one account in two Regions
//! leave records a consumer can tell apart. A line the code wrote WHILE SERVING a request
//! names that request — the id the response it was answering is reported by — and the
//! endpoint the request addressed; a line its INITIALIZATION wrote belongs to no request and
//! names neither.
//!
//! Driven end to end over the router the emulator boots, with Amazon S3 (which holds the
//! deployment packages) and Amazon CloudWatch Logs (which holds the log groups) mounted
//! beside this service on ONE engine: each case stages its own package, creates its function,
//! has the published address run the code, and reads the records back with
//! `FilterLogEvents` — so what is asserted is what the owning service really holds.
//!
//! The rows differ along what the rule generalises over: the Region the function runs in
//! (which is what the record has to state), the PHASE the line was written in (the code logs
//! once while it is being loaded and once while it serves) and the group the records are read
//! from — the one the configuration names and its `.local` twin both.

use serde_json::{json, Value};

use service_com_amazonaws_lambdaweb_lambdaweb::state::default_log_group;
use service_com_amazonaws_lambdaweb_lambdaweb::state::endpoint_plane::serve_request;
use service_com_amazonaws_lambdaweb_lambdaweb::state::function_logs::LOCAL_GROUP_SUFFIX;
use service_com_amazonaws_lambdaweb_lambdaweb::state::service_state;
use service_com_amazonaws_lambdaweb_lambdaweb::state::FunctionKey;

use super::endpoint_data_plane::is_the_saturation_answer;
use super::revision_build_outcome::archive;
use super::web_function_lifecycle::{build_config, role_arn, Emulator};

/// The marker the application below writes, so a record read back out of a log group could
/// only have come from that code.
const MARKER: &str = "where-am-i";

/// The key every package below is staged under, in its own Region's bucket.
const PACKAGE_KEY: &str = "log-record-region.zip";

/// The response header every answer a published address names the response it is by.
const REQUEST_ID_HEADER: &str = "lambda-web-request-id";

/// A deployment package whose server logs ONE line while it is being loaded and ONE more
/// while it serves the request, so one run leaves a record of each phase.
fn booting_application() -> Vec<u8> {
    archive(&[(
        "index.js",
        br#"
console.log(process.env.LOG_MARKER + ' boot');
require('http').createServer((req, res) => {
  console.log(process.env.LOG_MARKER + ' request ' + req.url);
  res.writeHead(200, { 'content-type': 'text/plain' });
  res.end('up');
}).listen(8080);
"#,
    )])
}

/// An Amazon S3 client over this emulator's own in-process callback, addressed to `region` —
/// the seam a build fetches its package through, built here per Region because a bucket is
/// served at the endpoint of the Region it was created in.
fn s3(emulator: &Emulator, region: &str) -> aws_sdk_s3::Client {
    let callback = smithy_server_runtime::EmbeddedEmulator::from_router(emulator.router().clone());
    let config = aws_sdk_s3::Config::builder()
        .behavior_version(aws_sdk_s3::config::BehaviorVersion::latest())
        .region(aws_sdk_s3::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://s3.{region}.amazonaws.com"))
        .force_path_style(true)
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(aws_sdk_s3::config::retry::RetryConfig::disabled())
        .timeout_config(aws_sdk_s3::config::timeout::TimeoutConfig::disabled())
        .identity_cache(aws_sdk_s3::config::IdentityCache::no_cache())
        .stalled_stream_protection(aws_sdk_s3::config::StalledStreamProtectionConfig::disabled())
        .build();
    aws_sdk_s3::Client::from_conf(config)
}

/// The bucket a Region's package is staged in.
fn bucket_of(region: &str) -> String {
    format!("lambda-web-records-{region}")
}

/// Stage the package in `region`'s own bucket, through Amazon S3's OWN operations.
async fn stage_package(emulator: &Emulator, region: &str) {
    let bucket = bucket_of(region);
    let client = s3(emulator, region);
    let mut create = client.create_bucket().bucket(&bucket);
    // `us-east-1` is the one Region a create must NOT state a location constraint for; every
    // other Region's bucket names itself, which is what makes it served at that endpoint.
    if region != "us-east-1" {
        create = create.create_bucket_configuration(
            aws_sdk_s3::types::CreateBucketConfiguration::builder()
                .location_constraint(aws_sdk_s3::types::BucketLocationConstraint::from(region))
                .build(),
        );
    }
    let created = create.send().await;
    assert!(
        created.is_ok(),
        "staging {bucket}: the bucket must be created, got {created:?}"
    );
    let put = client
        .put_object()
        .bucket(&bucket)
        .key(PACKAGE_KEY)
        .body(aws_sdk_s3::primitives::ByteStream::from(
            booting_application(),
        ))
        .send()
        .await;
    assert!(
        put.is_ok(),
        "staging s3://{bucket}/{PACKAGE_KEY}: the object must be stored, got {put:?}"
    );
}

/// `PUT /web-functions` in `region`: one revision built from that Region's staged package,
/// publishing one `ApplicationManaged` endpoint.
async fn create_function(emulator: &Emulator, region: &str, name: &str) {
    let created = emulator
        .send(
            "PUT",
            "/web-functions",
            region,
            Some(json!({
                "functionName": name,
                "revisionConfig": {
                    "buildConfig": build_config("nodejs24.x", &bucket_of(region), PACKAGE_KEY, None),
                    "serviceConfig": {
                        "executionRoleArn": role_arn(name),
                        "environmentVariables": { "LOG_MARKER": MARKER },
                    },
                },
                "endpointConfig": {
                    "endpointName": "ep",
                    "endpointType": "HomeRegion",
                    "authType": "ApplicationManaged",
                },
            })),
        )
        .await;
    assert_eq!(
        created.status, 202,
        "CreateWebFunction {name} in {region}: expected 202, got {} {:?}",
        created.status, created.body
    );
}

/// Poll `GetWebFunctionEndpoint` in `region` until the endpoint reports `Active`.
///
/// The `Pending -> Active` transition is owed to the CLOCK, so this waits for the condition
/// rather than for a duration: it looks again until it holds, or until a deadline far longer
/// than the service's own span has passed.
async fn poll_until_active(emulator: &Emulator, region: &str, name: &str) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let read = emulator
            .send(
                "GET",
                &format!("/web-functions/{name}/endpoints/ep"),
                region,
                None,
            )
            .await;
        if read.field("state") == Some(&json!("Active")) {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the endpoint of {name} in {region} never reached Active, last read {:?}",
            read.body
        );
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}

/// Wait until every revision of `name` in `region` has finished BUILDING, whatever its build
/// settled on: a create answers before its revision is built, and the build settles on the
/// CLOCK, so this looks again until the condition holds or a generous deadline passes.
async fn poll_until_the_build_settles(emulator: &Emulator, region: &str, name: &str) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let listed = emulator
            .send(
                "POST",
                &format!("/web-functions/{name}/list-revisions"),
                region,
                Some(json!({})),
            )
            .await;
        let revisions = listed.field("revisions").and_then(Value::as_array).cloned();
        let settled = revisions.as_ref().is_some_and(|revisions| {
            !revisions.is_empty()
                && revisions.iter().all(|revision| {
                    revision.get("state").and_then(Value::as_str) != Some("Pending")
                })
        });
        if settled {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the revisions of {name} in {region} never finished building, last read {:?}",
            listed.body
        );
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}

/// One request to the published address of `name`'s endpoint in `region`, answered by the
/// decision the core's listener serves there — put again while this process is answering the
/// saturation, by the same policy every suite driving a published address follows
/// ([`is_the_saturation_answer`]).
async fn request_endpoint(
    emulator: &Emulator,
    region: &str,
    name: &str,
) -> ::http::Response<Vec<u8>> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let request = ::http::Request::builder()
            .method("GET")
            .uri("/start")
            .body(Vec::new())
            .expect("a well-formed request");
        let state = service_state(&**emulator.engine()).expect("this service's store");
        let answered = serve_request(
            &state,
            &FunctionKey::new(region, name),
            "ep",
            &request,
        )
        .await;
        if !is_the_saturation_answer(&answered) || std::time::Instant::now() >= deadline {
            return answered;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}

/// Every record the log group `group` of `region` holds, as a client reads one:
/// `FilterLogEvents` over the whole group, driven the way an SDK drives that service.
async fn records(emulator: &Emulator, region: &str, group: &str) -> Vec<String> {
    let body = json!({ "logGroupName": group });
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("logs.{region}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", "Logs_20140328.FilterLogEvents")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/logs/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=deadbeef"
            ),
        )
        .body(::bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = emulator.router().dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let read: Value = if bytes.is_empty() {
        Value::Null
    } else {
        ::serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    assert_eq!(
        status, 200,
        "FilterLogEvents({group:?}) in {region}: expected 200, got {status} with {read:?}"
    );
    read["events"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|event| event.get("message").and_then(Value::as_str))
        .map(ToString::to_string)
        .collect()
}

/// Wait until the group `group` of `region` holds BOTH application records of a run — the
/// records that are not a platform event — and report them parsed. The delivery happens while
/// the request is being answered, so this looks again until they are there rather than waiting
/// a fixed time.
async fn poll_until_the_application_records_arrive(
    emulator: &Emulator,
    region: &str,
    group: &str,
) -> Vec<Value> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let parsed: Vec<Value> = records(emulator, region, group)
            .await
            .iter()
            .filter_map(|record| ::serde_json::from_str::<Value>(record).ok())
            .filter(|record| record.get("type").is_none())
            .collect();
        if parsed.len() >= 2 {
            return parsed;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the application records never reached {group:?} in {region}, last read {parsed:?}"
        );
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}

/// RULE: every application record a run leaves in either of the function's log groups states
/// the Region of the environment that produced it — the Region the function belongs to —
/// beside the instant, the level and the line the code wrote; and a line written WHILE SERVING
/// names the request it was answering and the endpoint that request addressed, while a line
/// the initialization wrote names neither.
#[tokio::test]
async fn every_log_record_a_web_function_writes_states_the_region_it_ran_in() {
    let emulator = Emulator::with_object_store_and_log_groups();

    // (case, the Region the function is created and run in, its name). The rows differ in the
    // Region, which is what the record has to state, and nothing else.
    let rows: [(&str, &str, &str); 2] = [
        (
            "the home Region of the recorded run",
            "us-west-2",
            "records-west",
        ),
        ("another Region entirely", "eu-central-1", "records-central"),
    ];
    for (_, region, name) in rows {
        stage_package(&emulator, region).await;
        create_function(&emulator, region, name).await;
    }
    for (case, region, name) in rows {
        poll_until_active(&emulator, region, name).await;
        poll_until_the_build_settles(&emulator, region, name).await;
        let answered = request_endpoint(&emulator, region, name).await;
        assert_eq!(
            answered.status().as_u16(),
            200,
            "case {case:?}: the request must have reached the code, got {} with {:?}",
            answered.status(),
            String::from_utf8_lossy(answered.body())
        );
        // The id the answer was reported by, which the record of a line written while serving
        // it names.
        let request_id = answered
            .headers()
            .get(REQUEST_ID_HEADER)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        assert!(
            !request_id.is_empty(),
            "case {case:?}: every answer names the response it is"
        );
        let configured = default_log_group(name);
        for group in [
            configured.clone(),
            format!("{configured}{LOCAL_GROUP_SUFFIX}"),
        ] {
            let held = poll_until_the_application_records_arrive(&emulator, region, &group).await;
            // (the line the code wrote, whether it wrote it while serving the request)
            let expected: [(String, bool); 2] = [
                (format!("{MARKER} boot"), false),
                (format!("{MARKER} request /start"), true),
            ];
            assert_eq!(
                held.len(),
                expected.len(),
                "case {case:?}, group {group:?}: expected the lines the code wrote, got {held:?}"
            );
            for (record, (line, while_serving)) in held.iter().zip(expected) {
                assert_eq!(
                    record.get("region").and_then(Value::as_str),
                    Some(region),
                    "case {case:?}, group {group:?}: expected the Region the environment ran \
                     in, got {record:?}"
                );
                assert_eq!(
                    (
                        record.get("level").and_then(Value::as_str),
                        record.get("message").and_then(Value::as_str),
                    ),
                    (Some("INFO"), Some(line.as_str())),
                    "case {case:?}, group {group:?}: expected the line the code wrote at the \
                     level a console line carries, got {record:?}"
                );
                assert!(
                    record
                        .get("timestamp")
                        .and_then(Value::as_str)
                        .is_some_and(|stated| !stated.is_empty()),
                    "case {case:?}, group {group:?}: expected the instant the record was \
                     written, got {record:?}"
                );
                let named = (
                    record.get("requestId").and_then(Value::as_str),
                    record.get("endpointName").and_then(Value::as_str),
                );
                let wanted = if while_serving {
                    (Some(request_id.as_str()), Some("ep"))
                } else {
                    (None, None)
                };
                assert_eq!(
                    named, wanted,
                    "case {case:?}, group {group:?}, line {line:?}: expected the request and \
                     endpoint a line written while serving names, got {record:?}"
                );
            }
        }
    }
}
