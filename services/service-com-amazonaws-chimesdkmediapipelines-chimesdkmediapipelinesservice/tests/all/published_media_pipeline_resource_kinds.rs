// SPDX-License-Identifier: CC0-1.0

//! What this service PUBLISHES about the resource KINDS it mints, as the family member that
//! serves a tagging call reads it.
//!
//! The RULE pinned here: the member that owns a resource kind records in the Amazon Chime
//! family's shared, ARN-keyed directory both halves of what a tagging call needs to know about
//! one of its resources — that this service mints that KIND at all, and WHICH ARNs of it name a
//! resource it currently holds. The family's three generic tagging routes
//! (`GET /tags?arn=…`, `POST /tags?operation=tag-resource`,
//! `POST /tags?operation=untag-resource`) are bound identically by five of its members and
//! served by whichever member a request reached, and that member cannot read this store: the
//! publication is the only record that tells it an ARN of one of these kinds names nothing. So
//! an ARN of a kind this service mints earns ONE verdict — this service's own refusal, its
//! class, its `Code` and its sentence — whichever member serves the call, and a client that
//! created nothing gets that refusal from the very first call rather than a success for a
//! pipeline nothing ever created.
//!
//! The assertions are made on both sides of that one verdict for the same ARN: the record a
//! SIBLING reads out of the shared directory, and the answer this service's own three tagging
//! routes give over HTTP.
//!
//! The table spans what the rule generalises over: which of the three kinds this service mints
//! the ARN names (the media PIPELINE, the media insights pipeline CONFIGURATION and the Kinesis
//! Video Stream POOL), how it fails to name a live one (an id nothing ever minted, a live
//! resource's id under another Region or account, the other id separator, a kind segment
//! carrying no id, an id whose resource was deleted), and kinds this service does NOT mint —
//! another member's resource type and a path deeper than any resource of this service — which
//! stay taken at their word, because publishing one member's kind may not answer for another's.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmediapipelines_chimesdkmediapipelinesservice::state::{
    tag_directory, NOT_FOUND_MESSAGE,
};
use service_com_amazonaws_chimesdkmediapipelines_chimesdkmediapipelinesservice::EmulatedService;
use service_common::chime_tags::{ChimeTagDirectory, WithdrawnClass};
use smithy_server_runtime::MultiServiceRouter;

/// The region this suite signs for, as the sibling suites in this binary do.
const REGION: &str = "us-west-2";

/// The `Code` this service answers a tagging call naming an ARN it holds no resource under
/// with, which is what a client branches on. Source: the `NotFound` value of the model's
/// `ErrorCode` enum (`smithy_query(query="shape",shape="ErrorCode")`), which this service's own
/// `NotFoundException` payload carries.
const NOT_FOUND_CODE: &str = "NotFound";

/// A `ResourceAccessRoleArn` satisfying the modelled `Arn` shape, for the configuration a row
/// creates.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/media-insights-access";

/// One emulator: a shared engine with this service mounted on it, plus the engine itself, so a
/// row can read the family's shared directory the way a SIBLING member serving the call reads
/// it — this service's own API reports nothing about that record.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    async fn call(&self, method: &str, path_and_query: &str, body: Option<Value>) -> (u16, Value) {
        let payload = body.map_or_else(Vec::new, |b| {
            serde_json::to_vec(&b).expect("a JSON value serializes")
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
                    "AWS4-HMAC-SHA256 Credential=AKIDTESTSUITE/20261021/{REGION}/chime/aws4_request, \
                     SignedHeaders=host;x-amz-date, Signature=deadbeef"
                ),
            )
            .body(Bytes::from(payload))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let raw = response.into_body();
        let body = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or(Value::Null)
        };
        (status, body)
    }

    /// What a SIBLING member serving a tagging call for `resource_arn` reads out of the shared
    /// directory: the owner's refusal, or `None` when no owner says the ARN names nothing.
    fn published_refusal(&self, resource_arn: &str) -> Option<(WithdrawnClass, String, String)> {
        self.engine
            .state::<ChimeTagDirectory>()
            .lock()
            .withdrawn_refusal(resource_arn)
            .map(|withdrawal| (withdrawal.class, withdrawal.code, withdrawal.message))
    }
}

/// Percent-encode a value for a query value, the way an AWS SDK encodes one.
fn uri_encode(value: &str) -> String {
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

fn string_at(value: &Value, pointer: &str) -> String {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("no {pointer} in {value:?}"))
        .to_string()
}

/// What each of this service's own three tagging routes answers for `resource_arn`, as
/// `(route, status, body)`.
async fn tagging_routes(emulator: &Emulator, resource_arn: &str) -> Vec<(&'static str, u16, Value)> {
    let routes: Vec<(&'static str, &'static str, String, Option<Value>)> = vec![
        (
            "ListTagsForResource",
            "GET",
            format!("/tags?arn={}", uri_encode(resource_arn)),
            None,
        ),
        (
            "TagResource",
            "POST",
            "/tags?operation=tag-resource".to_string(),
            Some(json!({
                "ResourceARN": resource_arn,
                "Tags": [{ "Key": "env", "Value": "dev" }],
            })),
        ),
        (
            "UntagResource",
            "POST",
            "/tags?operation=untag-resource".to_string(),
            Some(json!({ "ResourceARN": resource_arn, "TagKeys": ["env"] })),
        ),
    ];
    let mut answers = Vec::with_capacity(routes.len());
    for (route, method, path, body) in routes {
        let (status, parsed) = emulator.call(method, &path, body).await;
        answers.push((route, status, parsed));
    }
    answers
}

/// Assert that `resource_arn` earns this service's refusal on BOTH sides of the one verdict:
/// the record a sibling reads out of the shared directory, and this service's own tagging
/// routes.
async fn assert_refused_everywhere(emulator: &Emulator, case: &str, resource_arn: &str) {
    assert_eq!(
        emulator.published_refusal(resource_arn),
        Some((
            WithdrawnClass::NotFound,
            NOT_FOUND_CODE.to_string(),
            NOT_FOUND_MESSAGE.to_string(),
        )),
        "case {case:?} ({resource_arn}): a sibling serving the tagging call must read this \
         service's own refusal for an ARN of a kind it mints that names none of its resources, \
         or it reports a resource nothing holds as a live, untagged one; got {:?}",
        emulator.published_refusal(resource_arn)
    );
    for (route, status, body) in tagging_routes(emulator, resource_arn).await {
        assert_eq!(
            (status, body["Code"].as_str(), body["Message"].as_str()),
            (404, Some(NOT_FOUND_CODE), Some(NOT_FOUND_MESSAGE)),
            "case {case:?} ({route} on {resource_arn}): expected this service's own refusal to \
             be the one it published, got {status} {body:?}"
        );
    }
}

/// Assert that `resource_arn` names a resource no owner contradicts: the directory carries no
/// refusal for it, and this service serves every tagging route for it.
async fn assert_served_and_unrefused(emulator: &Emulator, case: &str, resource_arn: &str) {
    assert_eq!(
        emulator.published_refusal(resource_arn),
        None,
        "case {case:?} ({resource_arn}): expected no refusal for an ARN that names a live \
         resource, got {:?}",
        emulator.published_refusal(resource_arn)
    );
    for (route, status, body) in tagging_routes(emulator, resource_arn).await {
        assert!(
            status < 300,
            "case {case:?} ({route} on {resource_arn}): expected it served, got {status} {body:?}"
        );
    }
}

/// Create a media capture pipeline and return its `(MediaPipelineId, ARN)`.
async fn capture_pipeline(emulator: &Emulator) -> (String, String) {
    let (status, body) = emulator
        .call(
            "POST",
            "/sdk-media-capture-pipelines",
            Some(json!({
                "SourceType": "ChimeSdkMeeting",
                "SourceArn": format!("arn:aws:chime:{REGION}:000000000000:meeting/m-published"),
                "SinkType": "S3Bucket",
                "SinkArn": "arn:aws:s3:::bucket-published/captures",
            })),
        )
        .await;
    assert_eq!(
        status, 201,
        "CreateMediaCapturePipeline must answer 201, got {status} {body:?}"
    );
    (
        string_at(&body, "/MediaCapturePipeline/MediaPipelineId"),
        string_at(&body, "/MediaCapturePipeline/MediaPipelineArn"),
    )
}

/// Create a media insights pipeline configuration and return its `(name, ARN)`.
async fn insights_configuration(emulator: &Emulator, name: &str) -> (String, String) {
    let (status, body) = emulator
        .call(
            "POST",
            "/media-insights-pipeline-configurations",
            Some(json!({
                "MediaInsightsPipelineConfigurationName": name,
                "ResourceAccessRoleArn": ROLE_ARN,
                "Elements": [
                    {
                        "Type": "AmazonTranscribeProcessor",
                        "AmazonTranscribeProcessorConfiguration": { "LanguageCode": "en-US" },
                    },
                    {
                        "Type": "KinesisDataStreamSink",
                        "KinesisDataStreamSinkConfiguration": {
                            "InsightsTarget":
                                "arn:aws:kinesis:us-west-2:000000000000:stream/insights",
                        },
                    },
                ],
            })),
        )
        .await;
    assert_eq!(
        status, 201,
        "CreateMediaInsightsPipelineConfiguration must answer 201, got {status} {body:?}"
    );
    let configuration = "/MediaInsightsPipelineConfiguration";
    (
        string_at(
            &body,
            &format!("{configuration}/MediaInsightsPipelineConfigurationName"),
        ),
        string_at(
            &body,
            &format!("{configuration}/MediaInsightsPipelineConfigurationArn"),
        ),
    )
}

/// Create a Kinesis Video Stream pool and return its `(PoolName, ARN)`.
async fn stream_pool(emulator: &Emulator, name: &str) -> (String, String) {
    let (status, body) = emulator
        .call(
            "POST",
            "/media-pipeline-kinesis-video-stream-pools",
            Some(json!({
                "PoolName": name,
                "StreamConfiguration": { "Region": REGION, "DataRetentionInHours": 1 },
            })),
        )
        .await;
    assert_eq!(
        status, 201,
        "CreateMediaPipelineKinesisVideoStreamPool must answer 201, got {status} {body:?}"
    );
    let pool = "/KinesisVideoStreamPoolConfiguration";
    (
        string_at(&body, &format!("{pool}/PoolName")),
        string_at(&body, &format!("{pool}/PoolArn")),
    )
}

/// The ARN space a live resource's ARN sits in, and the id under it: `(prefix, id)` of
/// `<prefix>/<id>`.
fn space_and_id(arn: &str) -> (&str, &str) {
    arn.rsplit_once('/')
        .expect("every ARN this service mints carries its id under its resource type")
}

/// RULE: before anything is created, an ARN of EVERY kind this service mints already earns its
/// refusal — the kinds it owns are published as it is mounted, not by the first create — and a
/// kind it does not mint is taken at its word.
#[tokio::test]
async fn an_arn_of_a_kind_this_service_mints_is_refused_before_anything_is_created() {
    let emulator = Emulator::new();

    // Rows: one ARN of each kind this service mints, none of them ever created.
    let never_created: [(&str, String); 3] = [
        (
            "a media pipeline id nothing ever minted",
            format!("arn:aws:chime:{REGION}:000000000000:media-pipeline/8f14e45f-ceea-467a-9ba1-3d1e2b3c4d5e"),
        ),
        (
            "an insights configuration name nothing ever minted",
            format!(
                "arn:aws:chime:{REGION}:000000000000:media-insights-pipeline-configuration/absent"
            ),
        ),
        (
            "a stream pool id nothing ever minted",
            format!(
                "arn:aws:chime:{REGION}:000000000000:media-pipeline-kinesis-video-stream-pool/\
                 absent-pool"
            ),
        ),
    ];
    for (case, absent) in never_created {
        assert_refused_everywhere(&emulator, case, &absent).await;
    }

    // And a kind this service does not mint carries no refusal of this service's: the member
    // that owns it answers for it.
    for (case, other) in [
        (
            "another family member's resource type",
            format!("arn:aws:chime:{REGION}:000000000000:meeting/00000000-0000-4000-8000-000000000000"),
        ),
        (
            "another family member's app instance",
            format!("arn:aws:chime:{REGION}:000000000000:app-instance/ai1"),
        ),
    ] {
        assert_eq!(
            emulator.published_refusal(&other),
            None,
            "case {case:?} ({other}): expected a kind this service does not mint to carry no \
             refusal of this service's, got {:?}",
            emulator.published_refusal(&other)
        );
    }
}

/// RULE: a resource this service holds is published as a LIVE one of its kind, so a tagging
/// call naming it is served; an ARN of the same kind that names none of the resources it holds
/// — however it fails to — earns this service's own refusal; and a delete puts the ARN back
/// among the refused ones.
#[tokio::test]
async fn a_live_resource_is_published_and_every_other_arn_of_its_kind_is_refused() {
    let emulator = Emulator::new();
    let (pipeline_id, pipeline) = capture_pipeline(&emulator).await;
    let (configuration_name, configuration) =
        insights_configuration(&emulator, "published-config").await;
    let (pool_name, pool) = stream_pool(&emulator, "published-pool").await;

    // The live resources' OWN ARNs are published as live, so neither a sibling nor this service
    // refuses them: every refusal below is about the ARN, not about the kind being published.
    for (case, arn) in [
        ("the live media capture pipeline", pipeline.as_str()),
        ("the live insights configuration", configuration.as_str()),
        ("the live stream pool", pool.as_str()),
    ] {
        assert_served_and_unrefused(&emulator, case, arn).await;
    }

    // Rows: for each kind, the ways an ARN fails to name a live resource of it.
    let (pipeline_space, pipeline_minted) = space_and_id(&pipeline);
    let (configuration_space, _) = space_and_id(&configuration);
    let (pool_space, pool_minted) = space_and_id(&pool);
    let absent: Vec<(&str, String)> = vec![
        (
            "another id under the live pipeline's own space",
            format!("{pipeline_space}/00000000-0000-4000-8000-000000000000"),
        ),
        (
            "the live pipeline's id under another Region",
            format!("arn:aws:chime:ap-northeast-1:000000000000:media-pipeline/{pipeline_minted}"),
        ),
        (
            "the live pipeline's id under another account",
            format!("arn:aws:chime:{REGION}:111122223333:media-pipeline/{pipeline_minted}"),
        ),
        (
            "the live pipeline's id after the colon separator",
            format!("{pipeline_space}:{pipeline_minted}"),
        ),
        (
            "the media-pipeline resource type with no id segment at all",
            pipeline_space.to_string(),
        ),
        (
            "another name under the live configuration's own space",
            format!("{configuration_space}/not-this-one"),
        ),
        (
            "the configuration resource type with no id segment at all",
            configuration_space.to_string(),
        ),
        (
            "another id under the live pool's own space",
            format!("{pool_space}/not-this-pool"),
        ),
        (
            "the live pool's id under another Region",
            format!(
                "arn:aws:chime:eu-west-2:000000000000:\
                 media-pipeline-kinesis-video-stream-pool/{pool_minted}"
            ),
        ),
    ];
    for (case, arn) in absent {
        assert_refused_everywhere(&emulator, case, &arn).await;
    }

    // A delete takes the ARN back: the resource is gone, so a tagging call naming it earns the
    // same refusal every other absent ARN of its kind earns.
    let deletes = [
        (
            "the deleted capture pipeline",
            format!("/sdk-media-capture-pipelines/{pipeline_id}"),
            pipeline.clone(),
        ),
        (
            "the deleted insights configuration",
            format!("/media-insights-pipeline-configurations/{configuration_name}"),
            configuration.clone(),
        ),
        (
            "the deleted stream pool",
            format!("/media-pipeline-kinesis-video-stream-pools/{pool_name}"),
            pool.clone(),
        ),
    ];
    for (case, path, arn) in deletes {
        let (status, body) = emulator.call("DELETE", &path, None).await;
        assert_eq!(
            status, 204,
            "case {case:?}: expected the delete to answer 204, got {status} {body:?}"
        );
        assert_refused_everywhere(&emulator, case, &arn).await;
    }
}

/// RULE: the publication is the ARN the resource carries, so a create that mints the SAME ARN
/// again readmits it — a kind's refusal speaks for the ARNs of the kind that are absent, never
/// for one that exists again.
#[tokio::test]
async fn an_arn_minted_again_after_a_delete_is_published_live_again() {
    let emulator = Emulator::new();
    // A configuration's ARN carries the caller's NAME, so deleting and re-creating under that
    // name hands the same ARN out again — the one case where an ARN can come back.
    let (name, arn) = insights_configuration(&emulator, "readmitted-config").await;
    assert_served_and_unrefused(&emulator, "the freshly created configuration", &arn).await;

    let (status, body) = emulator
        .call(
            "DELETE",
            &format!("/media-insights-pipeline-configurations/{name}"),
            None,
        )
        .await;
    assert_eq!(
        status, 204,
        "expected the delete to answer 204, got {status} {body:?}"
    );
    assert_refused_everywhere(&emulator, "the deleted configuration", &arn).await;

    let (_, again) = insights_configuration(&emulator, &name).await;
    assert_eq!(
        again, arn,
        "expected the re-created configuration to carry the same ARN, got {again}"
    );
    assert_served_and_unrefused(&emulator, "the re-created configuration", &arn).await;
}

/// RULE: the refusal this service publishes for an absent resource of its kinds is the one it
/// answers itself — the same class, the same `Code` and the same sentence — stated once in
/// `crate::state::tag_directory` so the two cannot drift apart.
#[test]
fn the_published_refusal_is_this_services_own_not_found_refusal() {
    // Rows: ARNs of each kind, to show the refusal names nothing of the request — this
    // service's not-found sentence is fixed text for every operation and every resource kind.
    for (case, arn) in [
        (
            "a media pipeline",
            format!("arn:aws:chime:{REGION}:000000000000:media-pipeline/p1"),
        ),
        (
            "an insights configuration",
            format!(
                "arn:aws:chime:{REGION}:000000000000:media-insights-pipeline-configuration/c1"
            ),
        ),
        (
            "a stream pool",
            format!(
                "arn:aws:chime:{REGION}:000000000000:\
                 media-pipeline-kinesis-video-stream-pool/p1"
            ),
        ),
    ] {
        let published = tag_directory::absent_resource_refusal(&arn);
        assert_eq!(
            (
                published.class,
                published.code.as_str(),
                published.message.as_str()
            ),
            (WithdrawnClass::NotFound, NOT_FOUND_CODE, NOT_FOUND_MESSAGE),
            "case {case:?} ({arn}): expected the published refusal to be this service's own \
             not-found refusal, got {published:?}"
        );
    }
}
