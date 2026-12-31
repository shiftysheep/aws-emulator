// SPDX-License-Identifier: CC0-1.0

//! What the MODEL does with the inference body both sample surfaces hand it: the bounds it
//! refuses a request against before it generates anything, the per-token scores it serves
//! when the body asks for them, and the identifier the model-package header resolves
//! against.
//!
//! RULE 1 (bounds): both surfaces "pass the request body to the model without
//! modification", and the model refuses a body it cannot serve BEFORE streaming starts —
//! which `SampleResponseStream` says is "returned as the operation's errors", the modelled
//! `400 ValidationException`: a body that is not JSON at all, a body asking for a number of
//! completions this path does not serve (`n` other than 1), and a body whose `max_tokens`
//! falls outside the range the path serves. None of those refusals moves the session, so the
//! next request inside the bounds is served.
//!
//! RULE 2 (per-token scores): the body's own members are the chat completion protocol's, so
//! a body asking for `logprobs` is answered one `choices[].logprobs.content[]` entry per
//! generated token — as many entries as the final `usage.completion_tokens` — each carrying
//! the token, its score and exactly `top_logprobs` ranked `{token, logprob}` alternatives,
//! with the served token's own score no higher than the best alternative's. A body that asks
//! for none carries no `logprobs` member at all, and one that asks for more alternatives
//! than the protocol's maximum is the fault the stream reports IN BAND: "If an error occurs
//! after streaming has started, it is delivered as a `data: {\"error\": {...}}` event", in
//! place of any completion chunk.
//!
//! RULE 3 (the model-package header): the header carries an identifier of a checkpoint, and
//! every value that resolves to no checkpoint of the session is the request's own fault —
//! `400 ValidationException` naming the identifier as it was sent — while
//! `ResourceNotFoundException` stays what it is modelled for, a session that does not exist.
//!
//! The rows span what each rule generalises over rather than one recorded call: both
//! inference surfaces; each bound at its published edge and one step past it; the
//! alternative counts from none to the protocol's maximum and past it; and every shape of
//! identifier that resolves to no checkpoint (a version ARN of a package the session never
//! wrote, a model-package GROUP ARN, and a value that is no ARN at all).

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_sagemakertrainingsessionruntime_legorouterservice::state;
use service_com_amazonaws_sagemakertrainingsessionruntime_legorouterservice::EmulatedService;

/// The account id every generated emulator presents.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The Region every call here signs for.
const REGION: &str = "us-west-2";

/// The model every body here names, as the recorded traffic names it.
const MODEL: &str = "openai/gpt-oss-20b";

/// The base model every session here is created against.
fn base_model_arn() -> String {
    format!(
        "arn:aws:sagemaker:{REGION}:aws:hub-content/SageMakerPublicHub/Model/\
         openai-reasoning-gpt-oss-20b/1.0.0"
    )
}

/// One emulator: a shared engine with this service mounted on the production router.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The cases assert behaviour, not signatures; the emulator verifies signatures
        // itself and a service never checks them.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// Register `name` as a session the SageMaker control plane created and reports
    /// `Running`: the only thing that makes a training session exist, since this runtime API
    /// models no create.
    fn create_session(&self, name: &str) {
        self.engine
            .state::<service_common::training_sessions::TrainingSessionDirectory>()
            .lock()
            .register(service_common::training_sessions::TrainingSessionRecord {
                name: name.to_string(),
                arn: engine::emulator_arn("sagemaker", REGION, &format!("training-session/{name}")),
                lifecycle: service_common::training_sessions::TrainingSessionLifecycle::settled(
                    "Running",
                ),
                base_model_arn: base_model_arn(),
            });
    }
}

/// What the emulator answered.
struct Answer {
    status: u16,
    error_type: Option<String>,
    content_type: Option<String>,
    body: Vec<u8>,
}

impl Answer {
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    /// The wire error code a client branches on: the `x-amzn-errortype` header the restJson1
    /// envelope carries, falling back to the body's `__type`.
    fn error_code(&self) -> String {
        let raw = self.error_type.clone().unwrap_or_else(|| {
            self.json()
                .get("__type")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        });
        raw.rsplit('#')
            .next()
            .unwrap_or_default()
            .split(':')
            .next()
            .unwrap_or_default()
            .to_string()
    }

    fn message(&self) -> String {
        self.json()
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// One inference surface of this service: both take the same input and hand the same body to
/// the same model, so every rule below is driven over both.
#[derive(Clone, Copy)]
struct Surface {
    case: &'static str,
    /// `{}` stands for the session name in the path.
    path: &'static str,
}

const SURFACES: [Surface; 2] = [
    Surface {
        case: "SampleTrainingSession",
        path: "/training-sessions/{}/sample",
    },
    Surface {
        case: "SampleTrainingSessionWithResponseStream",
        path: "/training-sessions/{}/sample-with-response-stream",
    },
];

/// Call `surface` against `session` with `body` and the headers given.
async fn infer(
    emulator: &Emulator,
    surface: Surface,
    session: &str,
    body: &[u8],
    headers: &[(&str, String)],
) -> Answer {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/sagemaker/aws4_request, \
         SignedHeaders=host, Signature=00"
    );
    let mut request = http::Request::builder()
        .method("POST")
        .uri(format!(
            "https://training-session-runtime.sagemaker.{REGION}.amazonaws.com{}",
            surface.path.replace("{}", session)
        ))
        .header("authorization", authorization)
        .header("content-type", "application/json");
    for (name, value) in headers {
        request = request.header(*name, value.as_str());
    }
    let response = emulator
        .router
        .dispatch(
            request
                .body(bytes::Bytes::copy_from_slice(body))
                .expect("the test request builds"),
        )
        .await;
    Answer {
        status: response.status().as_u16(),
        error_type: response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string),
        content_type: response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string),
        body: response.body().to_vec(),
    }
}

/// A chat completion request body: the members every case shares, plus whatever the case
/// itself states.
fn body_with(members: Value) -> Vec<u8> {
    let mut body = json!({
        "model": MODEL,
        "messages": [{"role": "user", "content": "Count from one to three."}],
        "stream": true,
    });
    let (Some(body_members), Some(extra)) = (body.as_object_mut(), members.as_object()) else {
        panic!("case: the body and its members are both objects");
    };
    for (name, value) in extra {
        body_members.insert(name.clone(), value.clone());
    }
    serde_json::to_vec(&body).expect("the body serializes")
}

/// The `data:` payloads of a Server-Sent Events body, in the order they arrive.
fn sse_events(body: &[u8], case: &str) -> Vec<String> {
    String::from_utf8_lossy(body)
        .split("\n\n")
        .map(str::trim_end)
        .filter(|frame| !frame.is_empty())
        .map(|frame| {
            frame
                .strip_prefix("data: ")
                .unwrap_or_else(|| {
                    panic!("case {case:?}: every event of a stream is a `data: ` line, got {frame:?}")
                })
                .to_string()
        })
        .collect()
}

/// Every choice a served answer carries, and the completion tokens it accounted for: the one
/// choice of the synchronous object, and the choices of every streamed chunk.
fn choices_and_usage(surface: Surface, answer: &Answer, case: &str) -> (Vec<Value>, i64) {
    if surface.path.ends_with("sample") {
        let body = answer.json();
        let choices = body["choices"].as_array().cloned().unwrap_or_default();
        return (
            choices,
            body["usage"]["completion_tokens"].as_i64().unwrap_or(-1),
        );
    }
    let events = sse_events(&answer.body, case);
    assert_eq!(
        events.last().map(String::as_str),
        Some("[DONE]"),
        "case {case:?}: a served stream ends with the [DONE] marker, got {events:?}"
    );
    let mut choices = Vec::new();
    let mut completion_tokens = -1;
    for event in events.iter().take(events.len() - 1) {
        let chunk: Value = serde_json::from_str(event)
            .unwrap_or_else(|e| panic!("case {case:?}: an event is not JSON ({e}): {event:?}"));
        if let Some(served) = chunk["usage"]["completion_tokens"].as_i64() {
            completion_tokens = served;
        }
        if let Some(chunk_choices) = chunk["choices"].as_array() {
            choices.extend(chunk_choices.iter().cloned());
        }
    }
    (choices, completion_tokens)
}

/// RULE: a body asking for `logprobs` is answered one scored entry per generated token —
/// exactly as many entries as the completion accounted tokens — each carrying the token, its
/// score and exactly `top_logprobs` alternatives, none of which is ranked above the token
/// that was served.
#[tokio::test]
async fn a_body_asking_for_logprobs_is_answered_one_scored_entry_per_served_token() {
    let emulator = Emulator::new();
    let session = "logprob-fields";
    emulator.create_session(session);

    // From none through the protocol's own maximum: `top_logprobs` is documented as an
    // integer between 0 and that maximum, so the rows are its bounds and the counts between.
    let maximum = state::MAX_TOP_LOGPROBS;
    for surface in SURFACES {
        for alternatives in [0, 1, 2, 5, maximum] {
            let case = format!("{}: top_logprobs {alternatives}", surface.case);
            let answer = infer(
                &emulator,
                surface,
                session,
                &body_with(json!({
                    "max_tokens": 5,
                    "logprobs": true,
                    "top_logprobs": alternatives,
                })),
                &[],
            )
            .await;
            assert_eq!(
                answer.status,
                200,
                "case {case:?}: expected the call to be served, got {} {}",
                answer.status,
                answer.text()
            );
            let (choices, completion_tokens) = choices_and_usage(surface, &answer, &case);
            let entries: Vec<Value> = choices
                .iter()
                .filter_map(|choice| choice["logprobs"]["content"].as_array())
                .flat_map(|content| content.iter().cloned())
                .collect();
            assert_eq!(
                i64::try_from(entries.len()).unwrap_or(-1),
                completion_tokens,
                "case {case:?}: expected one scored entry per served token, got {} entries \
                 for {completion_tokens} token(s)",
                entries.len()
            );
            assert!(
                completion_tokens > 0,
                "case {case:?}: the completion must have served tokens to score, got \
                 {completion_tokens}"
            );
            for (index, entry) in entries.iter().enumerate() {
                let token = entry["token"].as_str();
                assert!(
                    token.is_some(),
                    "case {case:?}: entry {index} must name the token it scores, got {entry}"
                );
                let scored = entry["logprob"].as_f64();
                assert!(
                    scored.is_some_and(f64::is_finite),
                    "case {case:?}: entry {index} must carry the token's score, got {entry}"
                );
                let top = entry["top_logprobs"].as_array().cloned().unwrap_or_default();
                assert_eq!(
                    i64::try_from(top.len()).unwrap_or(-1),
                    alternatives,
                    "case {case:?}: entry {index} must carry exactly {alternatives} \
                     alternative(s), got {}",
                    top.len()
                );
                let best = top
                    .iter()
                    .filter_map(|candidate| candidate["logprob"].as_f64())
                    .fold(f64::NEG_INFINITY, f64::max);
                assert!(
                    top.iter()
                        .all(|candidate| candidate["token"].as_str().is_some()),
                    "case {case:?}: entry {index}: every alternative names its token, got \
                     {top:?}"
                );
                if alternatives > 0 {
                    assert!(
                        scored.is_some_and(|scored| scored <= best),
                        "case {case:?}: entry {index}: the served token's score must not \
                         exceed the best alternative's {best}, got {scored:?}"
                    );
                }
            }
        }

        // A body that asks for no scores carries no `logprobs` member at all: the block is
        // what the body asked for, not something every answer carries.
        for (row, members) in [
            ("no logprobs member", json!({"max_tokens": 5})),
            ("logprobs false", json!({"max_tokens": 5, "logprobs": false})),
            (
                "logprobs false beside a count",
                json!({"max_tokens": 5, "logprobs": false, "top_logprobs": 3}),
            ),
        ] {
            let case = format!("{}: {row}", surface.case);
            let answer = infer(&emulator, surface, session, &body_with(members), &[]).await;
            assert_eq!(
                answer.status,
                200,
                "case {case:?}: expected the call to be served, got {} {}",
                answer.status,
                answer.text()
            );
            let (choices, _) = choices_and_usage(surface, &answer, &case);
            assert!(
                choices
                    .iter()
                    .all(|choice| choice.get("logprobs").is_none()),
                "case {case:?}: a body asking for no scores carries no logprobs member, got \
                 {}",
                answer.text()
            );
        }
    }
}

/// RULE: a body asking for more alternatives per token than the protocol's maximum is the
/// fault a stream reports IN BAND — a single `data: {"error": {...}}` event in place of any
/// completion chunk — while the surface that has no stream to report it on answers the
/// operation's own 400; either way the session keeps serving.
#[tokio::test]
async fn more_alternatives_than_the_maximum_are_refused_against_the_maximum() {
    let emulator = Emulator::new();
    let session = "logprob-limit";
    emulator.create_session(session);
    let maximum = state::MAX_TOP_LOGPROBS;

    // One past the maximum, and far past it: both are refused against the same maximum, with
    // the number the request itself asked for.
    for requested in [maximum + 1, maximum * 3, 1_000] {
        let expected = state::sample_logprobs_over_limit(requested);
        let body = body_with(json!({
            "max_tokens": 5,
            "logprobs": true,
            "top_logprobs": requested,
        }));

        let case = format!("the stream: top_logprobs {requested}");
        let answer = infer(&emulator, SURFACES[1], session, &body, &[]).await;
        assert_eq!(
            (answer.status, answer.content_type.clone()),
            (200, Some("text/event-stream".to_string())),
            "case {case:?}: a fault the stream reports in band still answers the stream, \
             got {} {:?}",
            answer.status,
            answer.content_type
        );
        let events = sse_events(&answer.body, &case);
        assert_eq!(
            events.len(),
            2,
            "case {case:?}: the stream carries the error event and its terminator, got \
             {events:?}"
        );
        assert_eq!(
            events.last().map(String::as_str),
            Some("[DONE]"),
            "case {case:?}: the stream is still closed by its terminator, got {events:?}"
        );
        let event: Value = serde_json::from_str(&events[0])
            .unwrap_or_else(|e| panic!("case {case:?}: the event is not JSON ({e}): {events:?}"));
        assert_eq!(
            (
                event["error"]["message"].as_str(),
                event["error"]["type"].as_str(),
                event["error"]["param"].as_str(),
                event["error"]["code"].as_i64(),
            ),
            (
                Some(expected.as_str()),
                Some("BadRequestError"),
                Some("logprobs"),
                Some(400),
            ),
            "case {case:?}: expected the protocol's own error event, got {event}"
        );

        // The synchronous surface has no stream to deliver it on, so the same fault is the
        // operation's modelled 400.
        let case = format!("the synchronous surface: top_logprobs {requested}");
        let answer = infer(&emulator, SURFACES[0], session, &body, &[]).await;
        assert_eq!(
            (answer.status, answer.error_code(), answer.message()),
            (400, "ValidationException".to_string(), expected.clone()),
            "case {case:?}: expected the modelled refusal naming the maximum, got {} {}",
            answer.status,
            answer.text()
        );
    }

    // The refusal disturbs nothing: a request at the maximum still streams, with its scores.
    for surface in SURFACES {
        let case = format!("{}: a later request at the maximum", surface.case);
        let answer = infer(
            &emulator,
            surface,
            session,
            &body_with(json!({
                "max_tokens": 5,
                "logprobs": true,
                "top_logprobs": maximum,
            })),
            &[],
        )
        .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: expected the call to be served, got {} {}",
            answer.status,
            answer.text()
        );
        let (choices, completion_tokens) = choices_and_usage(surface, &answer, &case);
        let entries = choices
            .iter()
            .filter_map(|choice| choice["logprobs"]["content"].as_array())
            .map(Vec::len)
            .sum::<usize>();
        assert_eq!(
            i64::try_from(entries).unwrap_or(-1),
            completion_tokens,
            "case {case:?}: expected one scored entry per served token, got {entries} for \
             {completion_tokens} token(s)"
        );
    }
}

/// One body the model refuses, and the sentence it refuses it with.
struct Refused {
    row: &'static str,
    body: Vec<u8>,
    message: String,
}

/// Every body outside what this path serves, at each bound's edge and one step past it.
fn refused_bodies() -> Vec<Refused> {
    let mut rows = Vec::new();
    // `n` asks for how many completions to generate, and this path serves exactly one.
    for completions in [0, 2, 3, 128, -1] {
        rows.push(Refused {
            row: "a body asking for a number of completions this path does not serve",
            body: body_with(json!({"n": completions, "max_tokens": 1})),
            message: state::single_completion_only(),
        });
    }
    // `max_tokens` is served between its published bounds; each bound is served (below) and
    // each step outside it is refused.
    for ceiling in [
        state::MIN_MAX_TOKENS - 1,
        -1,
        state::MAX_MAX_TOKENS + 1,
        state::MAX_MAX_TOKENS * 2,
    ] {
        rows.push(Refused {
            row: "a body whose token ceiling is outside the range this path serves",
            body: body_with(json!({"max_tokens": ceiling})),
            message: state::max_tokens_out_of_range(),
        });
    }
    // A body that is not JSON is not a request at all, whatever is missing from it.
    for body in [
        b"{\"model\": \"openai/gpt-oss-20b\", \"messages\": [".to_vec(),
        b"not json at all".to_vec(),
        Vec::new(),
        b"{".to_vec(),
    ] {
        rows.push(Refused {
            row: "a body that does not parse as JSON",
            body,
            message: state::invalid_request_body(),
        });
    }
    rows
}

/// RULE: the model refuses a body it cannot serve before it generates anything — the
/// modelled 400 `ValidationException` with the sentence that states the rule it broke — and
/// the refusal leaves the session serving.
#[tokio::test]
async fn a_body_outside_the_bounds_is_refused_before_anything_is_generated() {
    let emulator = Emulator::new();
    let session = "body-bounds";
    emulator.create_session(session);

    for surface in SURFACES {
        for refused in refused_bodies() {
            let case = format!(
                "{}: {} ({})",
                surface.case,
                refused.row,
                String::from_utf8_lossy(&refused.body)
            );
            let answer = infer(&emulator, surface, session, &refused.body, &[]).await;
            assert_eq!(
                (answer.status, answer.error_code(), answer.message()),
                (
                    400,
                    "ValidationException".to_string(),
                    refused.message.clone()
                ),
                "case {case:?}: expected the model's own refusal, got {} {}",
                answer.status,
                answer.text()
            );
            assert!(
                !answer.text().contains("data: "),
                "case {case:?}: a refusal before streaming starts carries no event, got {}",
                answer.text()
            );
        }

        // The complement: the same body inside every bound is served, at each published edge
        // of the ceiling and at the one number of completions this path serves.
        for ceiling in [state::MIN_MAX_TOKENS, 2, 4_096, state::MAX_MAX_TOKENS] {
            let case = format!("{}: max_tokens {ceiling} with n=1", surface.case);
            let answer = infer(
                &emulator,
                surface,
                session,
                &body_with(json!({"n": 1, "max_tokens": ceiling})),
                &[],
            )
            .await;
            assert_eq!(
                answer.status,
                200,
                "case {case:?}: expected the call to be served, got {} {}",
                answer.status,
                answer.text()
            );
            let (_, completion_tokens) = choices_and_usage(surface, &answer, &case);
            assert!(
                completion_tokens > 0 && completion_tokens <= ceiling,
                "case {case:?}: expected 0 < completion_tokens <= {ceiling}, got \
                 {completion_tokens}"
            );
        }
    }
}

/// RULE: the model-package header carries an IDENTIFIER of a checkpoint, so every value that
/// resolves to no checkpoint of the session is the request's own fault — 400
/// `ValidationException` naming the identifier as it was sent — and the session serves the
/// same stream without the header, before and after.
#[tokio::test]
async fn an_identifier_that_resolves_to_no_checkpoint_is_the_requests_own_fault() {
    let emulator = Emulator::new();
    let session = "checkpoint-identifier";
    emulator.create_session(session);
    let body = body_with(json!({"max_tokens": 5}));

    // Every shape of identifier that names no checkpoint this session wrote: a version ARN
    // of a package it never wrote, one of its own group, a model-package GROUP ARN, an ARN
    // of another service, and a value that is no ARN at all.
    let identifiers = [
        format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:model-package/{session}/1"),
        format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:model-package/elsewhere/7"),
        format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:model-package-group/{session}"),
        format!("arn:aws:s3:{REGION}:{ACCOUNT}:model-package/name/1"),
        "checkpoint-1".to_string(),
    ];

    for surface in SURFACES {
        // Without the header the session is served by the base model it adapts, before any
        // refusal below.
        let case = format!("{}: no header, before the refusals", surface.case);
        let answer = infer(&emulator, surface, session, &body, &[]).await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: expected the call to be served, got {} {}",
            answer.status,
            answer.text()
        );

        for identifier in &identifiers {
            let case = format!("{}: the identifier {identifier:?}", surface.case);
            let answer = infer(
                &emulator,
                surface,
                session,
                &body,
                &[("x-amzn-sagemaker-model-package", identifier.clone())],
            )
            .await;
            assert_eq!(
                (answer.status, answer.error_code(), answer.message()),
                (
                    400,
                    "ValidationException".to_string(),
                    state::no_checkpoint_for_identifier(identifier)
                ),
                "case {case:?}: expected the identifier the request sent to be reported, \
                 got {} {}",
                answer.status,
                answer.text()
            );
        }

        // And the same stream still serves afterwards: none of the refusals disturbed the
        // session.
        let case = format!("{}: no header, after the refusals", surface.case);
        let answer = infer(&emulator, surface, session, &body, &[]).await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: expected the call to be served, got {} {}",
            answer.status,
            answer.text()
        );
    }

    // A session the control plane does not hold is the other answer, and the one the
    // modelled not-found is for.
    for surface in SURFACES {
        let answer = infer(
            &emulator,
            surface,
            "never-created",
            &body,
            &[(
                "x-amzn-sagemaker-model-package",
                format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:model-package/elsewhere/1"),
            )],
        )
        .await;
        assert_eq!(
            (answer.status, answer.error_code()),
            (404, "ResourceNotFoundException".to_string()),
            "case {}: a session nothing created is the modelled not-found, got {} {}",
            surface.case,
            answer.status,
            answer.text()
        );
    }
}
