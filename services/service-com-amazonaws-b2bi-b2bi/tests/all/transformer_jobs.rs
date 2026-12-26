// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the transformer-job slice — `UpdateTransformer`,
//! `StartTransformerJob` and `GetTransformerJob` — driven over the wire (awsJson1_0,
//! `x-amz-target: B2BI.<Operation>`) through the same router the emulator boots, with the
//! emulator's own Amazon S3 service mounted beside b2bi: a job reads its input file from
//! S3 and writes its output file back.
//!
//! The rules under test:
//!
//! * a job runs only on an ACTIVE transformer: one in any other status is refused with
//!   `ValidationException` (HTTP 400) and nothing is written under the requested output
//!   prefix;
//! * a job on an active transformer performs the transformation the transformer is
//!   configured for — the X12 input conversion, then its JSONATA mapping evaluated by a
//!   real JSONata interpreter — writes the result under `outputLocation` and reports it:
//!   the run is done by the call that starts the job, so the job reports `succeeded` with
//!   the output file it wrote;
//! * a transformation this emulator cannot perform ends in the job's own modelled `failed`
//!   state with a message that says why, never in a success that wrote nothing — while an
//!   `inputFile` that names no stored object is the caller's own precondition, REFUSED
//!   before a job exists;
//! * `GetTransformerJob` resolves a job only under the transformer it ran.

use serde_json::{json, Value};
use service_com_amazonaws_b2bi_b2bi::scaffolded::NOT_FOUND_STATUS;

use crate::edi_parsing::{given_object, BUCKET, X12_850, X12_850_TWO_TRANSACTIONS};
use crate::onboarding_loop::{b2bi_router, call, error_code, s3};

/// The prefix a job's output file is written under in these tests.
const OUTPUT_PREFIX: &str = "out/";

/// Whether `text` is the UTC instant a generated output name carries: the date and time to
/// the millisecond, `yyyy-MM-ddTHH:mm:ss.SSSZ`, which [`SHAPE`](is_millisecond_stamp)
/// spells with a `d` for each digit.
pub(crate) fn is_millisecond_stamp(text: &str) -> bool {
    const SHAPE: &str = "dddd-dd-ddTdd:dd:dd.dddZ";
    text.len() == SHAPE.len()
        && text
            .chars()
            .zip(SHAPE.chars())
            .all(|(got, shape)| match shape {
                'd' => got.is_ascii_digit(),
                literal => got == literal,
            })
}

/// Create a transformer with `configuration` merged into the request, and answer its id.
async fn given_transformer_with(
    router: &smithy_server_runtime::MultiServiceRouter,
    name: &str,
    configuration: Value,
) -> String {
    let mut body = json!({ "name": name });
    for (member, value) in configuration.as_object().expect("an object of members") {
        body[member] = value.clone();
    }
    let (status, created) = call(router, "CreateTransformer", body).await;
    assert_eq!(
        status, 200,
        "creating the transformer {name:?} must succeed, got {status} {created}"
    );
    created["transformerId"]
        .as_str()
        .expect("a transformerId")
        .to_string()
}

/// Move `transformer_id` to `status`, answering the reported status.
pub(crate) async fn set_status(
    router: &smithy_server_runtime::MultiServiceRouter,
    transformer_id: &str,
    status: &str,
) -> Value {
    let (code, updated) = call(
        router,
        "UpdateTransformer",
        json!({ "transformerId": transformer_id, "status": status }),
    )
    .await;
    assert_eq!(
        code, 200,
        "moving the transformer to {status:?} must succeed, got {code} {updated}"
    );
    updated
}

/// The `StartTransformerJob` request for `transformer_id` over the object at `key`.
fn start_request(transformer_id: &str, key: &str) -> Value {
    json!({
        "transformerId": transformer_id,
        "inputFile": { "bucketName": BUCKET, "key": key },
        "outputLocation": { "bucketName": BUCKET, "key": OUTPUT_PREFIX }
    })
}

/// The current-style inbound X12 configuration, with the mapping `mapping` (absent when
/// `None`).
fn inbound(mapping: Option<Value>) -> Value {
    let mut configuration = json!({
        "inputConversion": {
            "fromFormat": "X12",
            "formatOptions": {
                "x12": { "transactionSet": "X12_850", "version": "VERSION_4010" }
            }
        }
    });
    if let Some(mapping) = mapping {
        configuration["mapping"] = mapping;
    }
    configuration
}

/// Poll `GetTransformerJob` until it reports a terminal status, and answer the response.
///
/// The run is performed by the call that started the job, so the first read already
/// reports the outcome; the loop is what a client's own poll loop does, and it waits for
/// the CONDITION rather than for any span.
pub(crate) async fn await_job(
    router: &smithy_server_runtime::MultiServiceRouter,
    transformer_id: &str,
    job_id: &str,
) -> Value {
    let request = json!({ "transformerId": transformer_id, "transformerJobId": job_id });
    let mut last = Value::Null;
    for _ in 0..40 {
        let (status, response) = call(router, "GetTransformerJob", request.clone()).await;
        assert_eq!(
            status, 200,
            "GetTransformerJob must succeed, got {status} {response}"
        );
        if response["status"] != json!("running") {
            return response;
        }
        last = response;
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("the job never left the running status, last report {last}");
}

/// RULE: a transformer job runs only on an ACTIVE transformer. A transformer in any other
/// status is refused with `ValidationException` (400) naming the transformer, and the
/// refused call writes nothing under the requested output prefix.
#[tokio::test]
async fn a_job_on_an_inactive_transformer_is_refused() {
    let router = b2bi_router();
    given_object(&router, "inbound/job-inactive.edi", X12_850).await;

    // Each row: the case, the configuration, and the status the transformer is left in.
    // A freshly created transformer is `inactive`, and `UpdateTransformer`'s one
    // documented move (`inactive` -> `active`) is the only thing that leaves it.
    let cases: Vec<(&str, Value, Option<&str>)> = vec![
        ("freshly created (inactive)", inbound(Some(json!({ "templateLanguage": "JSONATA", "template": "$" }))), None),
        ("renamed while inactive", inbound(None), Some("renamed-while-inactive")),
        (
            "legacy configuration, inactive",
            json!({ "fileFormat": "JSON", "mappingTemplate": "$" }),
            None,
        ),
    ];

    for (index, (case, configuration, rename)) in cases.into_iter().enumerate() {
        let transformer_id =
            given_transformer_with(&router, &format!("inactive-{index}"), configuration).await;
        if let Some(name) = rename {
            // An update that leaves the status alone: the record stays inactive, so the
            // row really does reach `StartTransformerJob` with an updated, inactive
            // transformer.
            let (code, renamed) = call(
                &router,
                "UpdateTransformer",
                json!({ "transformerId": transformer_id.clone(), "name": name }),
            )
            .await;
            assert_eq!(
                code, 200,
                "case {case:?}: renaming an inactive transformer must succeed, got {code} \
                 {renamed}"
            );
        }

        let (code, response) = call(
            &router,
            "StartTransformerJob",
            start_request(&transformer_id, "inbound/job-inactive.edi"),
        )
        .await;
        assert_eq!(
            code, 400,
            "case {case:?}: expected HTTP 400, got {code} {response}"
        );
        assert_eq!(
            error_code(&response),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {response}"
        );
        // The modelled `ValidationException`'s message member is `Message`
        // (`smithy_query(query="shape",shape="ValidationException")`).
        let message = response["Message"].as_str().unwrap_or_default();
        assert!(
            message.contains(&transformer_id) && message.contains("active"),
            "case {case:?}: the refusal must name the transformer and the status it needs, \
             got {message:?}"
        );

        // Nothing was written under the output prefix: the listing is empty.
        let (code, listed) = s3(
            &router,
            "GET",
            &format!("/{BUCKET}?list-type=2&prefix={OUTPUT_PREFIX}"),
            b"",
        )
        .await;
        let listing = String::from_utf8_lossy(&listed);
        assert_eq!(code, 200, "case {case:?}: the listing must succeed, got {code}");
        assert!(
            !listing.contains("<Key>"),
            "case {case:?}: a refused job must write nothing under {OUTPUT_PREFIX}, got {listing}"
        );
    }
}

/// RULE: a job on an active transformer parses the X12 input file, evaluates the
/// transformer's JSONATA mapping over the parsed document and writes the result under
/// `outputLocation`; `GetTransformerJob` reports `succeeded` with the full path to that
/// file, and the file holds what the mapping computed.
#[tokio::test]
async fn a_job_on_an_active_transformer_writes_what_the_mapping_computed() {
    let router = b2bi_router();
    given_object(&router, "inbound/job.edi", X12_850).await;

    // Each row: the case, the transformer's mapping, and what the output document must
    // hold — the JSON pointer-ish path into the written file and the value at it. The
    // path follows the document this service's X12 reader builds: a transaction set's own
    // body segments are entries of its `segments` list (see `ops::test_parsing`).
    let cases: Vec<(&str, Option<Value>, &str, Value)> = vec![
        (
            "no mapping at all: the output is the parsed document",
            None,
            "interchanges/0/functional_groups/0/transactions/0/segments/0/BEG_03",
            json!("PO12345"),
        ),
        (
            "the JSONata identity expression",
            Some(json!({ "templateLanguage": "JSONATA", "template": "$" })),
            "interchanges/0/functional_groups/0/transactions/0/segments/0/BEG_03",
            json!("PO12345"),
        ),
        (
            "a JSONata expression that projects one field",
            Some(json!({
                "templateLanguage": "JSONATA",
                "template": "{\"purchaseOrderNumber\": interchanges[0].functional_groups[0].transactions[0].segments[0].BEG_03}"
            })),
            "purchaseOrderNumber",
            json!("PO12345"),
        ),
        (
            "a JSONata expression that counts the transactions",
            Some(json!({
                "templateLanguage": "JSONATA",
                "template": "{\"transactions\": $count(interchanges[0].functional_groups[0].transactions)}"
            })),
            "transactions",
            json!(1),
        ),
    ];

    for (index, (case, mapping, path, expected)) in cases.into_iter().enumerate() {
        let transformer_id =
            given_transformer_with(&router, &format!("active-{index}"), inbound(mapping)).await;
        set_status(&router, &transformer_id, "active").await;

        let (code, started) = call(
            &router,
            "StartTransformerJob",
            start_request(&transformer_id, "inbound/job.edi"),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: the job must start, got {code} {started}"
        );
        let job_id = started["transformerJobId"].as_str().unwrap_or_default().to_string();
        assert_eq!(
            job_id.len(),
            25,
            "case {case:?}: the modelled TransformerJobId is 25 characters, got {job_id:?}"
        );
        assert!(
            job_id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'),
            "case {case:?}: the job id must satisfy the modelled pattern, got {job_id:?}"
        );

        let report = await_job(&router, &transformer_id, &job_id).await;
        assert_eq!(
            report["status"],
            json!("succeeded"),
            "case {case:?}: the job must succeed, got {report}"
        );
        assert_eq!(
            report["message"],
            Value::Null,
            "case {case:?}: a succeeded job carries no error message, got {report}"
        );
        let output = report["outputFiles"][0].clone();
        assert_eq!(
            output["bucketName"],
            json!(BUCKET),
            "case {case:?}: the output file must be reported in the requested bucket, got {report}"
        );
        let key = output["key"].as_str().unwrap_or_default().to_string();
        assert!(
            key.strip_prefix(&format!("{OUTPUT_PREFIX}job.edi."))
                .and_then(|rest| rest.strip_suffix(".json"))
                .is_some_and(is_millisecond_stamp),
            "case {case:?}: the output key must be the derived file name — the file the job \
             read, the instant it wrote and the output format — under the requested prefix, \
             got {key:?}"
        );

        // The file is really there, and holds what the mapping computed.
        let (code, body) = s3(&router, "GET", &format!("/{BUCKET}/{key}"), b"").await;
        assert_eq!(
            code, 200,
            "case {case:?}: the output file must be readable, got {code}"
        );
        let document: Value = serde_json::from_slice(&body).unwrap_or_else(|error| {
            panic!(
                "case {case:?}: the output file must be JSON, got {error}: {:?}",
                String::from_utf8_lossy(&body)
            )
        });
        let mut found = &document;
        for step in path.split('/') {
            found = match step.parse::<usize>() {
                Ok(index) => &found[index],
                Err(_) => &found[step],
            };
        }
        assert_eq!(
            *found, expected,
            "case {case:?}: the output at {path:?} must be {expected}, got {found} in {document}"
        );
    }
}

/// RULE: a transformation this emulator cannot perform reaches the job's own modelled
/// `failed` status with a message that says why — it is never reported as a success, and
/// it writes no output file.
#[tokio::test]
async fn a_transformation_this_emulator_cannot_perform_fails_the_job() {
    let router = b2bi_router();
    given_object(&router, "inbound/fails.edi", X12_850).await;
    given_object(&router, "inbound/not-edi.txt", "not an interchange at all").await;

    // Each row: the case, the configuration, the input object, and a fragment the failed
    // job's message must carry.
    let cases: Vec<(&str, Value, &str, &str)> = vec![
        (
            "an XSLT mapping, which needs a processor this emulator has not got",
            inbound(Some(json!({
                "templateLanguage": "XSLT",
                "template": "<xsl:stylesheet version=\"1.0\"/>"
            }))),
            "inbound/fails.edi",
            "XSLT",
        ),
        (
            "the outbound direction, which generates EDI",
            json!({
                "outputConversion": {
                    "toFormat": "X12",
                    "formatOptions": {
                        "x12": { "transactionSet": "X12_850", "version": "VERSION_4010" }
                    }
                }
            }),
            "inbound/fails.edi",
            "does not generate EDI",
        ),
        (
            // Both directions at once: the input could be parsed, but an EDI file is what
            // the transformer is configured to produce, so a JSON document would be a
            // plausible wrong answer rather than the transformation asked for.
            "an inputConversion AND an outputConversion",
            json!({
                "inputConversion": {
                    "fromFormat": "X12",
                    "formatOptions": {
                        "x12": { "transactionSet": "X12_850", "version": "VERSION_4010" }
                    }
                },
                "outputConversion": {
                    "toFormat": "X12",
                    "formatOptions": {
                        "x12": { "transactionSet": "X12_850", "version": "VERSION_4010" }
                    }
                }
            }),
            "inbound/fails.edi",
            "does not generate EDI",
        ),
        (
            "an input file that is not an interchange",
            inbound(None),
            "inbound/not-edi.txt",
            "The EDI file could not be parsed.",
        ),
        (
            "a JSONATA mapping that is not a JSONata expression",
            inbound(Some(json!({ "templateLanguage": "JSONATA", "template": "{{{" }))),
            "inbound/fails.edi",
            "could not be evaluated",
        ),
    ];

    for (index, (case, configuration, key, fragment)) in cases.into_iter().enumerate() {
        let transformer_id =
            given_transformer_with(&router, &format!("failing-{index}"), configuration).await;
        set_status(&router, &transformer_id, "active").await;

        let (code, started) = call(
            &router,
            "StartTransformerJob",
            start_request(&transformer_id, key),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: the job must start, got {code} {started}"
        );
        let job_id = started["transformerJobId"].as_str().unwrap_or_default().to_string();
        let report = await_job(&router, &transformer_id, &job_id).await;
        assert_eq!(
            report["status"],
            json!("failed"),
            "case {case:?}: the job must reach the failed status, got {report}"
        );
        let message = report["message"].as_str().unwrap_or_default();
        assert!(
            message.contains(fragment),
            "case {case:?}: expected {fragment:?} in the job's message, got {message:?}"
        );
        assert_eq!(
            report["outputFiles"],
            json!([]),
            "case {case:?}: a failed job reports no output file, got {report}"
        );
    }
}

/// RULE: a caller-supplied mapping is evaluated under bounds that always fire: an
/// expression that does not terminate, one that recurses past the depth bound and one that
/// constructs a document larger than this emulator writes all end as the job's own
/// modelled `failed` state with a message, never as a success and never by holding the
/// request open.
#[tokio::test]
async fn a_mapping_that_runs_away_fails_its_job() {
    let router = b2bi_router();
    given_object(&router, "inbound/runaway.edi", X12_850).await;

    // Each row: the case and the JSONata program. Each one is a program a client could
    // really send, and each one must be stopped by a DIFFERENT bound: unbounded
    // self-recursion by the depth bound, an unbounded loop by the time budget, and a
    // document far past `MAX_OUTPUT_CHARS` by the output bound.
    let cases: Vec<(&str, &str)> = vec![
        (
            "a function that recurses without end",
            "($f := function($n) { $f($n + 1) }; $f(0))",
        ),
        (
            "a fold over an unbounded range",
            "$reduce([1..100000000], function($a, $b) { $a + $b }, 0)",
        ),
        (
            "a document larger than this emulator writes",
            "{\"rows\": [1..400000]}",
        ),
    ];

    for (index, (case, template)) in cases.into_iter().enumerate() {
        let transformer_id = given_transformer_with(
            &router,
            &format!("runaway-{index}"),
            inbound(Some(json!({ "templateLanguage": "JSONATA", "template": template }))),
        )
        .await;
        set_status(&router, &transformer_id, "active").await;

        let (code, started) = call(
            &router,
            "StartTransformerJob",
            start_request(&transformer_id, "inbound/runaway.edi"),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: the job must start, got {code} {started}"
        );
        let job_id = started["transformerJobId"].as_str().unwrap_or_default().to_string();
        let report = await_job(&router, &transformer_id, &job_id).await;
        assert_eq!(
            report["status"],
            json!("failed"),
            "case {case:?}: a mapping stopped by a bound must fail its job, got {report}"
        );
        let message = report["message"].as_str().unwrap_or_default();
        assert!(
            !message.is_empty(),
            "case {case:?}: a failed job must say why, got {report}"
        );
        assert_eq!(
            report["outputFiles"],
            json!([]),
            "case {case:?}: a job stopped by a bound writes no output file, got {report}"
        );
    }
}

/// RULE: a job is reported only under the transformer that ran it, and only while this
/// service holds it: every other pair of ids is `ResourceNotFoundException`.
#[tokio::test]
async fn a_job_resolves_only_under_its_own_transformer() {
    let router = b2bi_router();
    given_object(&router, "inbound/resolve.edi", X12_850).await;

    let transformer_id = given_transformer_with(&router, "resolving", inbound(None)).await;
    set_status(&router, &transformer_id, "active").await;
    let other_id = given_transformer_with(&router, "other", inbound(None)).await;
    let (_, started) = call(
        &router,
        "StartTransformerJob",
        start_request(&transformer_id, "inbound/resolve.edi"),
    )
    .await;
    let job_id = started["transformerJobId"].as_str().unwrap_or_default().to_string();

    // Each row: the case, the transformerId and transformerJobId to ask for, the status.
    let cases: Vec<(&str, String, String, u16)> = vec![
        ("the job under its own transformer", transformer_id.clone(), job_id.clone(), 200),
        ("the job under another transformer", other_id, job_id.clone(), NOT_FOUND_STATUS),
        (
            "an unknown job under a known transformer",
            transformer_id.clone(),
            "0123456789abcdef012345678".to_string(),
            NOT_FOUND_STATUS,
        ),
        (
            "a job under an unknown transformer",
            "tr-00000000000000000".to_string(),
            job_id,
            NOT_FOUND_STATUS,
        ),
    ];

    for (case, transformer, job, expected) in cases {
        let (status, response) = call(
            &router,
            "GetTransformerJob",
            json!({ "transformerId": transformer, "transformerJobId": job }),
        )
        .await;
        assert_eq!(
            status, expected,
            "case {case:?}: expected HTTP {expected}, got {status} {response}"
        );
        if expected == NOT_FOUND_STATUS {
            assert_eq!(
                error_code(&response),
                "ResourceNotFoundException",
                "case {case:?}: expected a ResourceNotFoundException, got {response}"
            );
        }
    }
}

/// RULE: `StartTransformerJob` resolves `transformerId` against this service's store: an
/// id it does not hold is `ResourceNotFoundException`, and a location naming no
/// bucket is `ValidationException` (400).
#[tokio::test]
async fn starting_a_job_resolves_its_transformer_and_its_locations() {
    let router = b2bi_router();
    given_object(&router, "inbound/guard.edi", X12_850).await;
    let transformer_id = given_transformer_with(&router, "guarded", inbound(None)).await;
    set_status(&router, &transformer_id, "active").await;

    // Each row: the case, the request, the expected status and error code.
    let cases: Vec<(&str, Value, u16, &str)> = vec![
        (
            "an unknown transformerId",
            start_request("tr-00000000000000000", "inbound/guard.edi"),
            NOT_FOUND_STATUS,
            "ResourceNotFoundException",
        ),
        (
            "an inputFile with no bucket",
            json!({
                "transformerId": transformer_id.clone(),
                "inputFile": { "key": "inbound/guard.edi" },
                "outputLocation": { "bucketName": BUCKET, "key": OUTPUT_PREFIX }
            }),
            400,
            "ValidationException",
        ),
        (
            "an inputFile with no key",
            json!({
                "transformerId": transformer_id.clone(),
                "inputFile": { "bucketName": BUCKET },
                "outputLocation": { "bucketName": BUCKET, "key": OUTPUT_PREFIX }
            }),
            400,
            "ValidationException",
        ),
        (
            "an outputLocation with no bucket",
            json!({
                "transformerId": transformer_id.clone(),
                "inputFile": { "bucketName": BUCKET, "key": "inbound/guard.edi" },
                "outputLocation": { "key": OUTPUT_PREFIX }
            }),
            400,
            "ValidationException",
        ),
    ];

    for (case, body, expected_status, expected_code) in cases {
        let (status, response) = call(&router, "StartTransformerJob", body).await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {status} {response}"
        );
        assert_eq!(
            error_code(&response),
            expected_code,
            "case {case:?}: expected a {expected_code}, got {response}"
        );
    }
}

/// RULE: `clientToken` is this operation's `@idempotencyToken`, so one token names ONE
/// request: a repeat of the SAME request under a settled token answers with the job that
/// token started (and starts no second job), while a DIFFERENT request under that token is
/// refused with `ConflictException` (409) — the same two arms `CreateTransformer` applies
/// to its own token. A request carrying no token at all starts a job of its own every time.
///
/// The rows differ along what the rule generalises over: which member of the request
/// changed, and whether a token is carried at all.
#[tokio::test]
async fn one_client_token_names_one_transformer_job() {
    let router = b2bi_router();
    given_object(&router, "inbound/token-a.edi", X12_850).await;
    given_object(&router, "inbound/token-b.edi", X12_850).await;
    let transformer_id = given_transformer_with(&router, "tokened", inbound(None)).await;
    set_status(&router, &transformer_id, "active").await;

    let token = "shared-job-token";
    let with_token = |body: Value| {
        let mut body = body;
        body["clientToken"] = json!(token);
        body
    };

    // The first call under the token starts the job every later row is compared with. Its
    // in-flight window is the processing of that call, so it is over as soon as the call has
    // answered: a repeat is a replay from then on, with nothing waited for.
    let first = with_token(start_request(&transformer_id, "inbound/token-a.edi"));
    let (status, started) = call(&router, "StartTransformerJob", first.clone()).await;
    assert_eq!(
        status, 200,
        "the first call under the token must start a job, got {status} {started}"
    );
    let job_id = started["transformerJobId"]
        .as_str()
        .expect("a transformerJobId")
        .to_string();
    await_job(&router, &transformer_id, &job_id).await;

    // Each row: the case, the request, and what it must be answered with — the job the
    // token already started, or a conflict.
    let cases: Vec<(&str, Value, Option<&str>)> = vec![
        (
            "the identical request under the same token",
            first.clone(),
            Some(job_id.as_str()),
        ),
        (
            "a different inputFile under the same token",
            with_token(start_request(&transformer_id, "inbound/token-b.edi")),
            None,
        ),
        (
            "a different outputLocation under the same token",
            with_token(json!({
                "transformerId": transformer_id.clone(),
                "inputFile": { "bucketName": BUCKET, "key": "inbound/token-a.edi" },
                "outputLocation": { "bucketName": BUCKET, "key": "elsewhere/" }
            })),
            None,
        ),
    ];

    for (case, body, replayed) in cases {
        let (status, response) = call(&router, "StartTransformerJob", body).await;
        match replayed {
            Some(expected) => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: a replay must answer with the original job, got \
                     {status} {response}"
                );
                assert_eq!(
                    response["transformerJobId"],
                    json!(expected),
                    "case {case:?}: the replay must answer with job {expected:?}, got \
                     {response}"
                );
            }
            None => {
                assert_eq!(
                    status, 409,
                    "case {case:?}: a different request under a used token must conflict, \
                     got {status} {response}"
                );
                assert_eq!(
                    error_code(&response),
                    "ConflictException",
                    "case {case:?}: expected a ConflictException, got {response}"
                );
            }
        }
    }

    // …and two calls carrying NO token each start their own job.
    let mut ids = Vec::new();
    for attempt in 0..2 {
        let (status, response) = call(
            &router,
            "StartTransformerJob",
            start_request(&transformer_id, "inbound/token-a.edi"),
        )
        .await;
        assert_eq!(
            status, 200,
            "attempt {attempt} without a token must start a job, got {status} {response}"
        );
        ids.push(
            response["transformerJobId"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        );
    }
    assert_ne!(
        ids[0], ids[1],
        "two calls carrying no clientToken must start two jobs, got {ids:?}"
    );
}

/// RULE: the status move `StartTransformerJob` needs is `UpdateTransformer`'s: a stored
/// transformer moves from `inactive` to `active`, the move is what a later
/// `GetTransformer` reports, and a job's precondition reads that stored status — which, as
/// the one-way move leaves it, is terminal.
///
/// `UpdateTransformer`'s own contract — partial update, the configuration styles, the
/// immutability of an active transformer — is covered by that operation's suite
/// (`tests/all/update_transformer.rs`); this asserts only the part the transformer-job
/// slice depends on, on each side of the move.
#[tokio::test]
async fn a_transformers_status_move_is_what_the_job_reads() {
    let router = b2bi_router();
    given_object(&router, "inbound/status.edi", X12_850).await;
    let transformer_id = given_transformer_with(&router, "movable", inbound(None)).await;

    // Each row: the status the record rests in, and whether a job may then run. The first
    // row is the status a create leaves it in, the second the one move a caller can drive.
    for (status, job_runs) in [("inactive", false), ("active", true)] {
        if status == "active" {
            let updated = set_status(&router, &transformer_id, status).await;
            assert_eq!(
                updated["status"],
                json!(status),
                "moving to {status:?} must be reported, got {updated}"
            );
        }
        let (code, read_back) = call(
            &router,
            "GetTransformer",
            json!({ "transformerId": transformer_id.clone() }),
        )
        .await;
        assert_eq!(code, 200, "the read-back must succeed, got {code} {read_back}");
        assert_eq!(
            read_back["status"],
            json!(status),
            "the stored transformer must report {status:?}, got {read_back}"
        );

        let (code, response) = call(
            &router,
            "StartTransformerJob",
            start_request(&transformer_id, "inbound/status.edi"),
        )
        .await;
        let expected = if job_runs { 200 } else { 400 };
        assert_eq!(
            code, expected,
            "with the transformer {status:?} a job must answer {expected}, got {code} \
             {response}"
        );
    }
}

/// The prefix the two tests below ask a job to write its output under.
const ABSENT_INPUT_OUTPUT_PREFIX: &str = "jobs-out/";

/// The one object those tests really store, so a row can address its sibling and its
/// prefix.
const STORED_INPUT_KEY: &str = "inbound/stored/850.edi";

/// Create an ACTIVE transformer configured with `configuration`, and answer its id — the
/// status a job's own precondition needs.
async fn given_active_transformer(
    router: &smithy_server_runtime::MultiServiceRouter,
    name: &str,
    configuration: Value,
) -> String {
    let transformer_id = given_transformer_with(router, name, configuration).await;
    set_status(router, &transformer_id, "active").await;
    transformer_id
}

/// A `StartTransformerJob` request over the object at `key`, writing under
/// [`ABSENT_INPUT_OUTPUT_PREFIX`].
fn start_request_out(transformer_id: &str, key: &str) -> Value {
    json!({
        "transformerId": transformer_id,
        "inputFile": { "bucketName": BUCKET, "key": key },
        "outputLocation": { "bucketName": BUCKET, "key": ABSENT_INPUT_OUTPUT_PREFIX }
    })
}

/// The listing under [`ABSENT_INPUT_OUTPUT_PREFIX`], as the XML Amazon S3 answers it.
async fn listing_under_output_prefix(
    router: &smithy_server_runtime::MultiServiceRouter,
) -> String {
    let (status, listed) = s3(
        router,
        "GET",
        &format!("/{BUCKET}?list-type=2&prefix={ABSENT_INPUT_OUTPUT_PREFIX}"),
        b"",
    )
    .await;
    assert_eq!(status, 200, "the listing must succeed, got {status}");
    String::from_utf8_lossy(&listed).to_string()
}

/// RULE: an operation that must READ the object a required `S3Location` member names
/// resolves it before it mints anything, so a job whose `inputFile` names an object object
/// storage does not hold is REFUSED with the modelled `ResourceNotFoundException` carrying
/// the service's one missing-object sentence — never accepted and then reported as the
/// started job's own failure. No `transformerJobId` is answered and nothing is written
/// under the requested output prefix.
///
/// The rows differ along what the rule generalises over: the shape of the key that
/// addresses nothing (deeply prefixed, no prefix at all, a sibling of the object that IS
/// stored, and its prefix) and the transformer's configuration —
/// including transformations this emulator cannot perform at all, so the refusal is shown
/// to precede the job's own plan. The same sentence over the other two operations that
/// read an input object is asserted by `tests/all/client_error_bodies.rs`.
#[tokio::test]
async fn a_job_over_an_input_object_that_is_not_there_is_refused() {
    use service_com_amazonaws_b2bi_b2bi::state::s3_object_not_found;

    let router = b2bi_router();
    given_object(&router, STORED_INPUT_KEY, X12_850).await;

    // Each row: the case, the transformer's configuration, and the key that addresses
    // nothing.
    let cases: Vec<(&str, Value, &str)> = vec![
        (
            "no mapping, a deeply prefixed key",
            inbound(None),
            "inbound/2026/01/27/interchange-0001.edi",
        ),
        (
            "a JSONATA mapping, a key with no prefix at all",
            inbound(Some(json!({ "templateLanguage": "JSONATA", "template": "$" }))),
            "850",
        ),
        (
            "a JSONATA mapping, a sibling of the object that IS stored",
            inbound(Some(json!({ "templateLanguage": "JSONATA", "template": "$" }))),
            "inbound/stored/851.edi",
        ),
        (
            // The prefix of a stored object is not an object: a listing finds something
            // under it, a read of it finds nothing. (A key that ENDS in `/` is a folder
            // name, refused at input validation instead — see
            // `an_input_key_that_names_a_folder_is_refused_as_not_a_file_name`.)
            "no mapping, the prefix of the object that IS stored",
            inbound(None),
            "inbound/stored",
        ),
        (
            "an XSLT mapping, which this emulator cannot evaluate",
            inbound(Some(json!({
                "templateLanguage": "XSLT",
                "template": "<xsl:stylesheet version=\"1.0\"/>"
            }))),
            "inbound/xslt-input.edi",
        ),
        (
            "an outputConversion, which this emulator cannot generate",
            json!({
                "outputConversion": {
                    "toFormat": "X12",
                    "formatOptions": {
                        "x12": { "transactionSet": "X12_850", "version": "VERSION_4010" }
                    }
                }
            }),
            "inbound/outbound-input.edi",
        ),
        (
            // The deprecated configuration style carries the same precondition.
            "the deprecated configuration members, a key nothing is stored at",
            json!({ "fileFormat": "JSON", "mappingTemplate": "$" }),
            "inbound/legacy-input.edi",
        ),
    ];

    for (index, (case, configuration, key)) in cases.into_iter().enumerate() {
        let transformer_id =
            given_active_transformer(&router, &format!("absent-input-{index}"), configuration)
                .await;

        let (status, body) = call(
            &router,
            "StartTransformerJob",
            start_request_out(&transformer_id, key),
        )
        .await;
        assert_eq!(
            status, NOT_FOUND_STATUS,
            "case {case:?}: a missing input object must be refused with {NOT_FOUND_STATUS}, \
             got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {case:?}: expected a ResourceNotFoundException, got {body}"
        );
        // `ResourceNotFoundException`'s member is `message`
        // (`smithy_query(query="shape",shape="ResourceNotFoundException")`).
        assert_eq!(
            body["message"].as_str().unwrap_or_default(),
            s3_object_not_found(BUCKET, key),
            "case {case:?}: expected the missing-object sentence, got {body}"
        );
        assert!(
            body["transformerJobId"].is_null(),
            "case {case:?}: a refused start answers with no job id, got {body}"
        );

        let listing = listing_under_output_prefix(&router).await;
        assert!(
            !listing.contains("<Key>"),
            "case {case:?}: a refused start must write nothing under \
             {ABSENT_INPUT_OUTPUT_PREFIX}, got {listing}"
        );
    }
}

/// RULE: a member that must address ONE stored document cannot be satisfied by a key whose
/// last character is `/` — that names a folder, not a document — so such a request is
/// refused at input validation with the modelled `ValidationException` (400) naming the
/// member, before any object lookup, and a real document under that same folder is accepted
/// and runs. The output location is exempt: it is documented as "an Amazon S3 bucket and
/// prefix", which is exactly what a trailing `/` names.
///
/// The rows differ along what the rule generalises over: the depth of the folder (the
/// bucket root, one level, several), whether the folder holds a stored object at all, and
/// the transformer's configuration.
#[tokio::test]
async fn an_input_key_that_names_a_folder_is_refused_as_not_a_file_name() {
    use service_com_amazonaws_b2bi_b2bi::state::key_not_a_file_name;

    let router = b2bi_router();
    // One real document, inside the folder the rows below name: the folder exists in
    // object storage, and is still not a document.
    let stored = "drop/2024-02/order-5120.x12";
    given_object(&router, stored, X12_850).await;

    // The sentence, pinned literally: it is entirely fixed text naming the member the key
    // arrived in, with nothing of the request or the store in it.
    assert_eq!(
        key_not_a_file_name("inputFile"),
        "inputFile key is not a file name",
        "the refusal must state the recorded sentence"
    );

    // Each row: the case, the transformer's configuration, and the folder-shaped key.
    let cases: Vec<(&str, Value, &str)> = vec![
        (
            "no mapping, the folder that holds the stored document",
            inbound(None),
            "drop/2024-02/",
        ),
        (
            "a JSONATA mapping, a one-level folder",
            inbound(Some(json!({ "templateLanguage": "JSONATA", "template": "$" }))),
            "drop/",
        ),
        (
            "a JSONATA mapping, a deep folder nothing is stored under",
            inbound(Some(json!({ "templateLanguage": "JSONATA", "template": "$" }))),
            "inbound/2026/01/27/",
        ),
        (
            "no mapping, the bucket root itself",
            inbound(None),
            "/",
        ),
        (
            // The deprecated configuration style carries the same input validation.
            "the deprecated configuration members, a folder key",
            json!({ "fileFormat": "JSON", "mappingTemplate": "$" }),
            "legacy/drop/",
        ),
    ];

    for (index, (case, configuration, key)) in cases.into_iter().enumerate() {
        let transformer_id =
            given_active_transformer(&router, &format!("folder-key-{index}"), configuration).await;

        let (status, body) = call(
            &router,
            "StartTransformerJob",
            start_request_out(&transformer_id, key),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a folder-shaped inputFile key must be refused with 400, got \
             {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {body}"
        );
        // The modelled `ValidationException`'s message member is `Message`
        // (`smithy_query(query="shape",shape="ValidationException")`).
        assert_eq!(
            body["Message"].as_str().unwrap_or_default(),
            key_not_a_file_name("inputFile"),
            "case {case:?}: expected the not-a-file-name sentence, got {body}"
        );
        assert!(
            body["transformerJobId"].is_null(),
            "case {case:?}: a refused start answers with no job id, got {body}"
        );

        let listing = listing_under_output_prefix(&router).await;
        assert!(
            !listing.contains("<Key>"),
            "case {case:?}: a refused start must write nothing under \
             {ABSENT_INPUT_OUTPUT_PREFIX}, got {listing}"
        );
    }

    // The same folder, with the document under it named: served, and the output written
    // under an `outputLocation` key that is itself a prefix ending in `/`.
    let transformer_id = given_active_transformer(&router, "folder-key-served", inbound(None)).await;
    let (status, started) = call(
        &router,
        "StartTransformerJob",
        start_request_out(&transformer_id, stored),
    )
    .await;
    assert_eq!(
        status, 200,
        "a document under that same folder must be served, got {status} {started}"
    );
    let job_id = started["transformerJobId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let report = await_job(&router, &transformer_id, &job_id).await;
    assert_eq!(
        report["status"],
        json!("succeeded"),
        "the job over the named document must succeed, got {report}"
    );
}

/// RULE (the other side of that precondition): the refusal is about the REQUEST, so
/// nothing is recorded for it — the `clientToken` it carried stays free, and once the
/// object is stored the very same request under that token is served, starts a job the
/// reader reports, and only then does the token name that job.
///
/// The rows differ along the shape of the key the input object is finally stored at, which
/// is what the rule generalises over.
#[tokio::test]
async fn a_refused_start_records_no_job_and_frees_its_client_token() {
    let router = b2bi_router();
    let transformer_id = given_active_transformer(&router, "retried-input", inbound(None)).await;

    for (index, (case, key)) in [
        ("a prefixed key", "inbound/retry/850.edi"),
        ("a key with no prefix", "retry-850.edi"),
    ]
    .into_iter()
    .enumerate()
    {
        // The bucket exists and the object does not, so the first attempt is refused for
        // the input object alone.
        given_object(&router, &format!("inbound/other-{index}.edi"), X12_850).await;
        let token = format!("retry-token-{index}");
        let mut request = start_request_out(&transformer_id, key);
        request["clientToken"] = json!(token);

        let (status, refused) = call(&router, "StartTransformerJob", request.clone()).await;
        assert_eq!(
            status, NOT_FOUND_STATUS,
            "case {case:?}: the first attempt must be refused, got {status} {refused}"
        );

        // The caller uploads the input file and retries the IDENTICAL request, token and
        // all: no job was recorded under that token, so the retry is served rather than
        // refused as a conflict or answered with the id of a job that never ran.
        given_object(&router, key, X12_850).await;
        let (status, started) = call(&router, "StartTransformerJob", request.clone()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the retry over the uploaded object must be served, got {status} \
             {started}"
        );
        let job_id = started["transformerJobId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            !job_id.is_empty(),
            "case {case:?}: the served retry must answer with a job id, got {started}"
        );

        // The job that retry started is the one the reader reports, and it succeeded.
        let report = await_job(&router, &transformer_id, &job_id).await;
        assert_eq!(
            report["status"],
            json!("succeeded"),
            "case {case:?}: the retried job must succeed, got {report}"
        );

        // And the token now names THAT job: the identical request replays it.
        let (status, replayed) = call(&router, "StartTransformerJob", request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the replay must be served, got {status} {replayed}"
        );
        assert_eq!(
            replayed["transformerJobId"],
            json!(job_id),
            "case {case:?}: the replay must answer with job {job_id:?}, got {replayed}"
        );
    }
}

/// RULE: the run is performed by the call that starts the job, so the status the run
/// reached is what the client's FIRST `GetTransformerJob` reports — there is no span in
/// which a finished run is reported as unfinished — and a second read reports exactly the
/// same thing, because a read never moves a job on.
///
/// The rows differ along what the rule generalises over: the outcome the run reaches
/// (`succeeded` with an output file, `failed` with a message and no output file) and why it
/// reaches it.
#[tokio::test]
async fn the_first_read_of_a_job_reports_what_the_run_reached() {
    let router = b2bi_router();
    given_object(&router, "inbound/first-read.edi", X12_850).await;

    // Each row: the case, the configuration, and the status the run reaches.
    let cases: Vec<(&str, Value, &str)> = vec![
        ("no mapping: the parsed document", inbound(None), "succeeded"),
        (
            "a JSONATA mapping",
            inbound(Some(json!({ "templateLanguage": "JSONATA", "template": "$" }))),
            "succeeded",
        ),
        (
            "an XSLT mapping, which this emulator cannot evaluate",
            inbound(Some(json!({
                "templateLanguage": "XSLT",
                "template": "<xsl:stylesheet version=\"1.0\"/>"
            }))),
            "failed",
        ),
        (
            "an outputConversion, which this emulator cannot generate",
            json!({
                "outputConversion": {
                    "toFormat": "X12",
                    "formatOptions": {
                        "x12": { "transactionSet": "X12_850", "version": "VERSION_4010" }
                    }
                }
            }),
            "failed",
        ),
    ];

    for (index, (case, configuration, expected)) in cases.into_iter().enumerate() {
        let transformer_id =
            given_transformer_with(&router, &format!("first-read-{index}"), configuration).await;
        set_status(&router, &transformer_id, "active").await;

        let (code, started) = call(
            &router,
            "StartTransformerJob",
            start_request(&transformer_id, "inbound/first-read.edi"),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: the job must start, got {code} {started}"
        );
        let job_id = started["transformerJobId"]
            .as_str()
            .unwrap_or_default()
            .to_string();

        // The FIRST read, with nothing waited for.
        let request = json!({ "transformerId": transformer_id, "transformerJobId": job_id });
        let (code, first) = call(&router, "GetTransformerJob", request.clone()).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the first read must succeed, got {code} {first}"
        );
        assert_eq!(
            first["status"],
            json!(expected),
            "case {case:?}: the first read must report {expected:?}, got {first}"
        );
        if expected == "succeeded" {
            assert!(
                first["outputFiles"][0]["key"].is_string(),
                "case {case:?}: a succeeded run reports the file it wrote, got {first}"
            );
        } else {
            assert!(
                first["message"].as_str().is_some_and(|m| !m.is_empty()),
                "case {case:?}: a failed run reports why, got {first}"
            );
            assert_eq!(
                first["outputFiles"],
                json!([]),
                "case {case:?}: a failed run reports no output file, got {first}"
            );
        }

        // And the read changed nothing: the next one reports the same job.
        let (code, again) = call(&router, "GetTransformerJob", request).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the second read must succeed, got {code} {again}"
        );
        assert_eq!(
            again, first,
            "case {case:?}: two reads of one job must agree, got {first} then {again}"
        );
    }
}

/// RULE: a succeeded job names the document it wrote after the run that produced it — the
/// name of the file it read, the UTC instant it wrote at to the millisecond, and the output
/// format's extension — under the requested output prefix, and answers the file it read
/// with both X12 acknowledgments named after that document under the prefix's own `ACK/`.
#[tokio::test]
async fn a_succeeded_job_names_its_output_after_the_file_it_read() {
    let router = b2bi_router();
    let transformer_id = given_transformer_with(
        &router,
        "derived-output-names",
        inbound(Some(json!({ "templateLanguage": "JSONATA", "template": "$" }))),
    )
    .await;
    set_status(&router, &transformer_id, "active").await;

    // Each row: the case, the key the input file is stored under, and the output prefix the
    // job is given. The rows differ along everything the derived name is built from — how
    // deep a prefix the input file is stored under, what its own name looks like (an
    // extension, several dots, no extension at all) — and along where the documents land: a
    // prefix, a nested prefix, a prefix written without its trailing `/`, and the bucket's
    // own root.
    let cases: Vec<(&str, &str, &str)> = vec![
        ("a file under one prefix", "inbound/po-7731.x12", "converted/"),
        (
            "a file under nested prefixes",
            "inbound/2026/01/order.edi",
            "converted/nested/",
        ),
        ("a name carrying several dots", "inbound/po.7731.v2.x12", "converted/"),
        ("a name with no extension", "inbound/purchase-order", "converted/"),
        ("the bucket root as the output prefix", "root-level.x12", ""),
        (
            "an output prefix written without its trailing slash",
            "inbound/no-slash.x12",
            "converted-no-slash",
        ),
    ];

    for (case, input_key, prefix) in cases {
        given_object(&router, input_key, X12_850).await;
        let mut output_location = json!({ "bucketName": BUCKET });
        if !prefix.is_empty() {
            output_location["key"] = json!(prefix);
        }
        let (code, started) = call(
            &router,
            "StartTransformerJob",
            json!({
                "transformerId": transformer_id,
                "inputFile": { "bucketName": BUCKET, "key": input_key },
                "outputLocation": output_location
            }),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: the job must start, got {code} {started}"
        );
        let job_id = started["transformerJobId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let report = await_job(&router, &transformer_id, &job_id).await;
        assert_eq!(
            report["status"],
            json!("succeeded"),
            "case {case:?}: the job must succeed, got {report}"
        );

        // A prefix is a directory: the documents sit directly under it, however the caller
        // wrote it.
        let directory = match prefix {
            "" => String::new(),
            named if named.ends_with('/') => named.to_string(),
            named => format!("{named}/"),
        };
        let read_name = input_key
            .rsplit_once('/')
            .map_or(input_key, |(_prefix, name)| name);
        let key = report["outputFiles"][0]["key"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let name = key.strip_prefix(&directory).unwrap_or_default().to_string();
        assert!(
            name.strip_prefix(&format!("{read_name}."))
                .and_then(|rest| rest.strip_suffix(".json"))
                .is_some_and(is_millisecond_stamp),
            "case {case:?}: expected {directory:?} then {read_name:?}, the instant to the \
             millisecond and .json, got {key:?}"
        );

        // The document really is there, and is the JSON the mapping computed.
        let (code, body) = s3(&router, "GET", &format!("/{BUCKET}/{key}"), b"").await;
        assert_eq!(
            code, 200,
            "case {case:?}: the output document {key:?} must be readable, got {code}"
        );
        assert!(
            serde_json::from_slice::<Value>(&body).is_ok(),
            "case {case:?}: the output document must be JSON, got {:?}",
            String::from_utf8_lossy(&body)
        );

        // …and so are the two acknowledgments, named after it under the prefix's own ACK/.
        // Each is an X12 interchange carrying the segment the document it is consists of.
        for (document, segment) in [("997", "AK1"), ("TA1", "TA1")] {
            let acknowledgment = format!("{directory}ACK/{name}.{document}");
            let (code, held) = s3(
                &router,
                "GET",
                &format!("/{BUCKET}/{acknowledgment}"),
                b"",
            )
            .await;
            let text = String::from_utf8_lossy(&held).to_string();
            assert!(
                code == 200 && text.starts_with("ISA") && text.contains(segment),
                "case {case:?}: the acknowledgment {acknowledgment:?} must hold the X12 \
                 interchange it names, got {code} {text:?}"
            );
        }
    }
}

/// The keys an Amazon S3 list-objects response reports, read off the `<Key>` elements of
/// the listing it answers with.
fn listed_keys(listing: &str) -> Vec<String> {
    listing
        .split("<Key>")
        .skip(1)
        .filter_map(|rest| rest.split_once("</Key>"))
        .map(|(key, _after)| key.to_string())
        .collect()
}

/// RULE: every object a succeeded job writes under its output prefix is named after the run
/// that produced it, so a run that transformed MORE than one document — a transformer
/// splitting its input by transaction set transforms each transaction set on its own — names
/// each of them with the position it holds within the run, ahead of the one instant the whole
/// run carries; the prefix holds those documents and the acknowledgments the run owes the
/// FILE, and nothing named anything else.
///
/// The rows differ along what the rule generalises over here — how many documents one run
/// transforms, which is the file's transaction sets against the transformer's split
/// configuration — rather than along the input file's own name, which
/// [`a_succeeded_job_names_its_output_after_the_file_it_read`] spans.
#[tokio::test]
async fn a_job_names_every_document_of_one_run_after_the_file_it_read() {
    let router = b2bi_router();
    given_object(&router, "inbound/sets/one-set.x12", X12_850).await;
    given_object(
        &router,
        "inbound/sets/two-sets.x12",
        X12_850_TWO_TRANSACTIONS,
    )
    .await;

    // Each row: the case, whether the transformer splits by transaction set, the key the
    // input file is stored under, and how many documents the run therefore transforms.
    let cases: Vec<(&str, bool, &str, usize)> = vec![
        (
            "no splitting: a file of two transaction sets is one document",
            false,
            "inbound/sets/two-sets.x12",
            1,
        ),
        (
            "splitting a file that holds one transaction set",
            true,
            "inbound/sets/one-set.x12",
            1,
        ),
        (
            "splitting a file that holds two transaction sets",
            true,
            "inbound/sets/two-sets.x12",
            2,
        ),
    ];

    for (index, (case, split, input_key, documents)) in cases.into_iter().enumerate() {
        let mut configuration = inbound(Some(
            json!({ "templateLanguage": "JSONATA", "template": "$" }),
        ));
        if split {
            // The member `TestParsing` reads on the same `advancedOptions`
            // (`smithy_query(query="shape",shape="X12SplitOptions")` -> `splitBy`).
            configuration["inputConversion"]["advancedOptions"] =
                json!({ "x12": { "splitOptions": { "splitBy": "TRANSACTION" } } });
        }
        let transformer_id =
            given_transformer_with(&router, &format!("numbered-{index}"), configuration).await;
        set_status(&router, &transformer_id, "active").await;

        // One prefix per row, so the listing below reports exactly what THIS run wrote.
        let prefix = format!("numbered-{index}/");
        let (code, started) = call(
            &router,
            "StartTransformerJob",
            json!({
                "transformerId": transformer_id,
                "inputFile": { "bucketName": BUCKET, "key": input_key },
                "outputLocation": { "bucketName": BUCKET, "key": prefix }
            }),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: the job must start, got {code} {started}"
        );
        let job_id = started["transformerJobId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let report = await_job(&router, &transformer_id, &job_id).await;
        assert_eq!(
            report["status"],
            json!("succeeded"),
            "case {case:?}: the job must succeed, got {report}"
        );

        let keys: Vec<String> = report["outputFiles"]
            .as_array()
            .map(|files| {
                files
                    .iter()
                    .map(|file| file["key"].as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            keys.len(),
            documents,
            "case {case:?}: expected {documents} output file(s), got {keys:?} in {report}"
        );

        let read_name = input_key
            .rsplit_once('/')
            .map_or(input_key, |(_prefix, name)| name);
        let mut stamps: Vec<String> = Vec::new();
        for (at, key) in keys.iter().enumerate() {
            let name = key.strip_prefix(&prefix).unwrap_or_default();
            let derived = name
                .strip_prefix(&format!("{read_name}."))
                .and_then(|rest| rest.strip_suffix(".json"));
            // The whole file transformed as one document carries no position; one document of
            // several carries its own, counted from 1, ahead of the run's instant.
            let stamp = if documents == 1 {
                derived.map(str::to_string)
            } else {
                derived
                    .and_then(|rest| rest.strip_prefix(&format!("{}.", at + 1)))
                    .map(str::to_string)
            };
            assert!(
                stamp.as_deref().is_some_and(is_millisecond_stamp),
                "case {case:?}: expected {prefix:?}, then {read_name:?}, then the position of \
                 document {} of {documents} where a run transformed several, then the instant \
                 to the millisecond and .json, got {key:?}",
                at + 1
            );
            stamps.push(stamp.unwrap_or_default());

            let (code, body) = s3(&router, "GET", &format!("/{BUCKET}/{key}"), b"").await;
            assert_eq!(
                code, 200,
                "case {case:?}: the document {key:?} must be readable, got {code}"
            );
            assert!(
                serde_json::from_slice::<Value>(&body).is_ok(),
                "case {case:?}: the document {key:?} must be JSON, got {:?}",
                String::from_utf8_lossy(&body)
            );
        }
        assert!(
            stamps.windows(2).all(|pair| pair[0] == pair[1]),
            "case {case:?}: every document of one run must carry the one instant the run was \
             performed at, got {stamps:?}"
        );

        // The acknowledgments answer the FILE, so one run generates one pair however many
        // documents the file was transformed into, named after the whole file under the
        // prefix's own ACK/.
        let stamp = stamps.first().cloned().unwrap_or_default();
        let mut expected: Vec<String> = keys.clone();
        for document in ["997", "TA1"] {
            expected.push(format!("{prefix}ACK/{read_name}.{stamp}.json.{document}"));
        }

        // Nothing else is under the prefix: every object the run wrote is one of the names
        // the rule derives, so no delivered object is an unattributable one.
        let (code, listed) = s3(
            &router,
            "GET",
            &format!("/{BUCKET}?list-type=2&prefix={prefix}"),
            b"",
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: listing {prefix:?} must succeed, got {code}"
        );
        let listing = String::from_utf8_lossy(&listed).to_string();
        let mut found = listed_keys(&listing);
        found.sort();
        expected.sort();
        assert_eq!(
            found, expected,
            "case {case:?}: expected exactly the derived names under {prefix:?}, got {found:?}"
        );
    }
}

/// RULE: a request refused for a member it did not carry states that member path and the
/// requirement and NOTHING in place of the value — a member that carried no value has no
/// value for the clause to name — inside this service's own
/// `N validation error(s) detected: ` envelope.
#[tokio::test]
async fn an_absent_required_member_is_stated_without_a_value() {
    let router = b2bi_router();

    // Each row: the case, the operation, the request, and the member path the report names.
    // Validation runs ahead of every precondition a handler owns, so the resources named
    // here need not exist for the refusal to be the one under test; every id that IS
    // carried satisfies its own modelled bounds, so each row reports exactly one clause.
    // The rows span the class the rule covers rather than one operation's one member: the
    // report is this service's, so every operation of it states an absent member alike.
    let transformer_id = "transformer-0123456789";
    // The modelled `TransformerJobId` is exactly 25 characters of `^[a-zA-Z0-9_-]+$`.
    let job_id = "abcdefghijklmnopqrstuvwxy";
    let input_file = json!({ "bucketName": BUCKET, "key": "inbound/absent.x12" });
    let output_location = json!({ "bucketName": BUCKET, "key": OUTPUT_PREFIX });
    let cases: Vec<(&str, &str, Value, &str)> = vec![
        (
            "a job with no outputLocation",
            "StartTransformerJob",
            json!({ "transformerId": transformer_id, "inputFile": input_file }),
            "outputLocation",
        ),
        (
            "a job with no inputFile",
            "StartTransformerJob",
            json!({ "transformerId": transformer_id, "outputLocation": output_location }),
            "inputFile",
        ),
        (
            "a job with no transformerId",
            "StartTransformerJob",
            json!({ "inputFile": input_file, "outputLocation": output_location }),
            "transformerId",
        ),
        (
            "a transformer created with no name",
            "CreateTransformer",
            json!({}),
            "name",
        ),
        (
            "a job read with no transformerId",
            "GetTransformerJob",
            json!({ "transformerJobId": job_id }),
            "transformerId",
        ),
        (
            "a job read with no transformerJobId",
            "GetTransformerJob",
            json!({ "transformerId": transformer_id }),
            "transformerJobId",
        ),
        (
            "a profile deleted with no profileId",
            "DeleteProfile",
            json!({}),
            "profileId",
        ),
    ];

    for (case, operation, body, member) in cases {
        let (code, response) = call(&router, operation, body).await;
        assert_eq!(
            code, 400,
            "case {case:?}: expected HTTP 400, got {code} {response}"
        );
        assert_eq!(
            error_code(&response),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {response}"
        );
        // A refusal the framework made before the handler ran carries its sentence in
        // `message`; the modelled `ValidationException` a handler raises itself spells that
        // member `Message` (`smithy_query(query="shape",shape="ValidationException")`), so
        // a client reads whichever of the two the envelope carries.
        let message = response["message"]
            .as_str()
            .or_else(|| response["Message"].as_str())
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            message,
            format!(
                "1 validation error detected: Value at '{member}' failed to satisfy \
                 constraint: Member must not be null"
            ),
            "case {case:?}: the report must name the member and the requirement and no \
             value at all, got {message:?}"
        );
    }
}
