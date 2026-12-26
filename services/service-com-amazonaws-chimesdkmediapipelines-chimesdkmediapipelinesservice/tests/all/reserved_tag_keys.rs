// SPDX-License-Identifier: CC0-1.0

//! The reserved tag-key namespace, over every route of this service that writes a caller's
//! tags, end to end over HTTP.
//!
//! The RULE under test, one level above the recorded case (one key, one call):
//!
//! > The `aws:` tag-key namespace belongs to the tags the platform itself sets, so a request
//! > asking this service to write a key in it is refused `400 BadRequestException` with the
//! > message "Caller is an end user and not allowed to mutate system tags" — as a WHOLE, before
//! > anything is written, so an ordinary key sent in the same list is not applied and a create
//! > carrying one mints nothing. The namespace is where a key BEGINS and is matched without
//! > regard to case, so a key that merely carries the prefix further along is an ordinary key
//! > and is stored.
//!
//! The tables span what the rule generalises over: the CASING of the prefix, the prefix alone,
//! where in the key it sits, where in the `Tags` list the reserved entry sits beside ordinary
//! ones, the resource KIND tagged, and the ROUTE the write arrived on — `TagResource` and each
//! create of this service that carries `Tags`.

use std::collections::BTreeMap;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmediapipelines_chimesdkmediapipelinesservice::state::SYSTEM_TAG_MUTATION_REFUSED;
use service_com_amazonaws_chimesdkmediapipelines_chimesdkmediapipelinesservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for.
const REGION: &str = "us-west-2";

/// A `ResourceAccessRoleArn` satisfying the modelled `Arn` shape.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/media-insights-access";

/// The wire error-shape name restJson1 resolves from `x-amzn-errortype`, and the `ErrorCode`
/// value that shape carries in its body `Code` member. Source:
/// `smithy_query(query="shape",shape="ErrorCode")`.
const BAD_REQUEST_EXCEPTION: &str = "BadRequestException";
const ERROR_CODE_BAD_REQUEST: &str = "BadRequest";

/// One emulator: a shared engine with this service mounted on it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    async fn call(&self, method: &str, path_and_query: &str, body: Option<Value>) -> Answer {
        let payload = body.map_or_else(Vec::new, |value| {
            serde_json::to_vec(&value).expect("a JSON value serializes")
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!(
                "https://media-pipelines-chime.{REGION}.amazonaws.com{path_and_query}"
            ))
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDTESTSUITE/20261216/{REGION}/chime/aws4_request, \
                     SignedHeaders=host;x-amz-date, Signature=deadbeef"
                ),
            )
            .body(Bytes::from(payload))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let raw = response.into_body();
        let body = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or(Value::Null)
        };
        Answer {
            status,
            error_type,
            body,
        }
    }

    /// `TagResource` on `arn` with `pairs`.
    async fn tag(&self, arn: &str, pairs: &[(&str, &str)]) -> Answer {
        self.call(
            "POST",
            "/tags?operation=tag-resource",
            Some(json!({ "ResourceARN": arn, "Tags": wire_tags(pairs) })),
        )
        .await
    }

    /// The tags `ListTagsForResource` reports for `arn`.
    async fn tags_of(&self, arn: &str) -> BTreeMap<String, String> {
        let listed = self
            .call("GET", &format!("/tags?arn={}", encode(arn)), None)
            .await;
        assert_eq!(
            listed.status, 200,
            "ListTagsForResource({arn}) must serve, got {} with {}",
            listed.status, listed.body
        );
        listed.body["Tags"]
            .as_array()
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(|tag| {
                        Some((
                            tag["Key"].as_str()?.to_string(),
                            tag["Value"].as_str()?.to_string(),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// `CreateMediaCapturePipeline`, optionally carrying `tags`.
    async fn create_capture_pipeline(&self, suffix: &str, tags: &[(&str, &str)]) -> Answer {
        let mut request = json!({
            "SourceType": "ChimeSdkMeeting",
            "SourceArn": format!("arn:aws:chime:{REGION}:000000000000:meeting/m-{suffix}"),
            "SinkType": "S3Bucket",
            "SinkArn": format!("arn:aws:s3:::bucket-{suffix}/captures"),
        });
        if !tags.is_empty() {
            request["Tags"] = wire_tags(tags);
        }
        self.call("POST", "/sdk-media-capture-pipelines", Some(request))
            .await
    }

    /// `CreateMediaInsightsPipelineConfiguration`, optionally carrying `tags`.
    async fn create_insights_configuration(&self, name: &str, tags: &[(&str, &str)]) -> Answer {
        let mut request = json!({
            "MediaInsightsPipelineConfigurationName": name,
            "ResourceAccessRoleArn": ROLE_ARN,
            // A transcription processor with the data-stream sink it delivers to: the smallest
            // routable element set.
            "Elements": [
                {
                    "Type": "AmazonTranscribeProcessor",
                    "AmazonTranscribeProcessorConfiguration": { "LanguageCode": "en-US" },
                },
                {
                    "Type": "KinesisDataStreamSink",
                    "KinesisDataStreamSinkConfiguration": {
                        "InsightsTarget": format!(
                            "arn:aws:kinesis:{REGION}:000000000000:stream/insights"
                        ),
                    },
                },
            ],
        });
        if !tags.is_empty() {
            request["Tags"] = wire_tags(tags);
        }
        self.call(
            "POST",
            "/media-insights-pipeline-configurations",
            Some(request),
        )
        .await
    }

    /// `CreateMediaPipelineKinesisVideoStreamPool`, optionally carrying `tags`.
    async fn create_stream_pool(&self, name: &str, tags: &[(&str, &str)]) -> Answer {
        let mut request = json!({
            "PoolName": name,
            "StreamConfiguration": { "Region": REGION, "DataRetentionInHours": 2 },
        });
        if !tags.is_empty() {
            request["Tags"] = wire_tags(tags);
        }
        self.call(
            "POST",
            "/media-pipeline-kinesis-video-stream-pools",
            Some(request),
        )
        .await
    }

    /// How many resources a collection route reports under `member`.
    async fn held(&self, path: &str, member: &str) -> usize {
        let listed = self.call("GET", path, None).await;
        assert_eq!(
            listed.status, 200,
            "the listing of {path} must serve, got {} with {}",
            listed.status, listed.body
        );
        listed.body[member].as_array().map_or(0, Vec::len)
    }
}

/// One request/response round trip.
struct Answer {
    status: u16,
    error_type: Option<String>,
    body: Value,
}

impl Answer {
    fn error_code(&self) -> String {
        self.error_type
            .clone()
            .or_else(|| {
                self.body
                    .get("__type")
                    .and_then(Value::as_str)
                    .map(|wire| wire.rsplit('#').next().unwrap_or_default().to_string())
            })
            .unwrap_or_default()
    }

    fn message(&self) -> String {
        self.body
            .pointer("/Message")
            .or_else(|| self.body.pointer("/message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    fn string_at(&self, pointer: &str) -> String {
        self.body
            .pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("no {pointer} in {}", self.body))
            .to_string()
    }
}

fn wire_tags(pairs: &[(&str, &str)]) -> Value {
    Value::Array(
        pairs
            .iter()
            .map(|(key, value)| json!({ "Key": key, "Value": value }))
            .collect(),
    )
}

/// Percent-encode a value for a query value, the way an AWS SDK encodes one.
fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(char::from(byte));
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// Assert `answer` is the modelled refusal of a write to the reserved namespace.
fn assert_system_tag_refused(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected the modelled 400, got {} with {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        BAD_REQUEST_EXCEPTION,
        "case {case:?}: expected the modelled error shape, got {}",
        answer.body
    );
    assert_eq!(
        answer.body.pointer("/Code").and_then(Value::as_str),
        Some(ERROR_CODE_BAD_REQUEST),
        "case {case:?}: expected the modelled ErrorCode, got {}",
        answer.body
    );
    assert_eq!(
        answer.message(),
        SYSTEM_TAG_MUTATION_REFUSED,
        "case {case:?}: expected the system-tag sentence, got {:?}",
        answer.message()
    );
}

/// The `Tags` lists a tagging call is refused for: a reserved key alone, and beside ordinary
/// ones on either side of it. The spellings span the casing of the prefix and the prefix with
/// nothing after it.
fn refused_lists() -> Vec<(String, Vec<(&'static str, &'static str)>)> {
    let reserved: &[(&str, &str)] = &[
        ("aws:costcenter", "x"),
        ("AWS:costcenter", "x"),
        ("aWs:costcenter", "x"),
        ("aws:", "x"),
    ];
    let mut rows = Vec::new();
    for (key, value) in reserved {
        rows.push((format!("{key:?} alone"), vec![(*key, *value)]));
        rows.push((
            format!("{key:?} after an ordinary key"),
            vec![("team", "insights"), (*key, *value)],
        ));
        rows.push((
            format!("{key:?} before an ordinary key"),
            vec![(*key, *value), ("team", "insights")],
        ));
    }
    rows
}

/// RULE: a tagging call naming a key in the reserved namespace is refused as a whole and
/// changes nothing — on either resource kind of this service, and wherever in the list the
/// reserved entry sits.
#[tokio::test]
async fn a_tagging_call_naming_a_reserved_key_writes_nothing() {
    let emulator = Emulator::new();
    let pipeline = emulator
        .create_capture_pipeline("reserved", &[("owner", "capture")])
        .await
        .string_at("/MediaCapturePipeline/MediaPipelineArn");
    let configuration = emulator
        .create_insights_configuration("reserved-keys", &[("owner", "insights")])
        .await
        .string_at("/MediaInsightsPipelineConfiguration/MediaInsightsPipelineConfigurationArn");

    for (resource_kind, arn, created_tag) in [
        ("a media capture pipeline", &pipeline, "capture"),
        ("a media insights configuration", &configuration, "insights"),
    ] {
        let before = emulator.tags_of(arn).await;
        for (row, pairs) in refused_lists() {
            let case = format!("{resource_kind} / {row}");
            let answered = emulator.tag(arn, &pairs).await;
            assert_system_tag_refused(&case, &answered);
            let after = emulator.tags_of(arn).await;
            assert_eq!(
                after, before,
                "case {case:?}: a refused tagging call must leave the tags as they were, got \
                 {after:?}"
            );
            assert_eq!(
                after.get("owner").map(String::as_str),
                Some(created_tag),
                "case {case:?}: the create-time tag must still be there, got {after:?}"
            );
        }
    }
}

/// RULE (the other half): the namespace is where a key BEGINS, so a key that merely carries
/// the prefix further along — or opens with the letters and no colon — is an ordinary key and
/// is stored.
#[tokio::test]
async fn a_key_carrying_the_prefix_further_along_is_stored() {
    let emulator = Emulator::new();
    let pipeline = emulator
        .create_capture_pipeline("ordinary", &[])
        .await
        .string_at("/MediaCapturePipeline/MediaPipelineArn");

    let admitted: &[(&str, &str)] = &[
        ("team:aws:owner", "platform"),
        ("_aws:owner", "platform"),
        ("awsome", "yes"),
        ("aws", "no-colon"),
        ("cost:centre", "42"),
    ];
    for (key, value) in admitted {
        let case = format!("the ordinary key {key:?}");
        let answered = emulator.tag(&pipeline, &[(key, value)]).await;
        assert_eq!(
            answered.status, 204,
            "case {case:?}: expected the modelled 204, got {} with {}",
            answered.status, answered.body
        );
    }
    let stored = emulator.tags_of(&pipeline).await;
    for (key, value) in admitted {
        assert_eq!(
            stored.get(*key).map(String::as_str),
            Some(*value),
            "case {key:?}: expected the stored tag to be reported, got {stored:?}"
        );
    }
}

/// RULE (the same namespace at the create routes): a create carrying a reserved tag key is
/// refused and mints NOTHING — neither the resource nor the ordinary key beside the reserved
/// one — while the same create without it is served.
#[tokio::test]
async fn a_create_naming_a_reserved_tag_key_mints_nothing() {
    let emulator = Emulator::new();
    let reserved: &[(&str, &str)] = &[("team", "insights"), ("aws:costcenter", "x")];

    // (case, the refused create, the collection route and member that must stay empty)
    let refused = [
        (
            "CreateMediaCapturePipeline",
            emulator.create_capture_pipeline("system-tag", reserved).await,
            "/sdk-media-capture-pipelines",
            "MediaCapturePipelines",
        ),
        (
            "CreateMediaInsightsPipelineConfiguration",
            emulator
                .create_insights_configuration("system-tagged", reserved)
                .await,
            "/media-insights-pipeline-configurations",
            "MediaInsightsPipelineConfigurations",
        ),
        (
            "CreateMediaPipelineKinesisVideoStreamPool",
            emulator.create_stream_pool("system-tagged", reserved).await,
            "/media-pipeline-kinesis-video-stream-pools",
            "KinesisVideoStreamPools",
        ),
    ];
    for (case, answered, path, member) in refused {
        assert_system_tag_refused(case, &answered);
        assert_eq!(
            emulator.held(path, member).await,
            0,
            "case {case:?}: a refused create must mint nothing"
        );
    }

    // And the same creates with the reserved entry dropped are served, so what the rows above
    // refused is the namespace and not the shape of the request.
    let ordinary: &[(&str, &str)] = &[("team", "insights")];
    assert_eq!(
        emulator
            .create_capture_pipeline("system-tag", ordinary)
            .await
            .status,
        201,
        "case \"CreateMediaCapturePipeline without the reserved key\": expected the modelled 201"
    );
    assert_eq!(
        emulator
            .create_insights_configuration("system-tagged", ordinary)
            .await
            .status,
        201,
        "case \"CreateMediaInsightsPipelineConfiguration without the reserved key\": expected \
         the modelled 201"
    );
    assert_eq!(
        emulator
            .create_stream_pool("system-tagged", ordinary)
            .await
            .status,
        201,
        "case \"CreateMediaPipelineKinesisVideoStreamPool without the reserved key\": expected \
         the modelled 201"
    );
}
