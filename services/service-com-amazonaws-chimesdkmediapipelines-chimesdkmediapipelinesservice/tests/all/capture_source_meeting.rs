// SPDX-License-Identifier: CC0-1.0

//! What `CreateMediaCapturePipeline` RESOLVES before it mints a pipeline: the Chime SDK
//! MEETING its source ARN names, where Chime SDK Meetings holds it.
//!
//! The RULE under test, one level above the recorded case (one meeting, deleted once):
//!
//! > A media capture pipeline is minted only for a source meeting the owning control plane
//! > still holds: `SourceArn` is resolved there — with `GetMeeting`, the owner's own read —
//! > before anything is written, and a create naming a meeting that service answers it holds
//! > none of (one deleted, one never created) is refused `400 BadRequestException` with the
//! > message "Requested meeting not found" and leaves no pipeline behind, while a create
//! > naming a meeting it holds is served whatever else the request carries.
//!
//! The rows span what the rule generalises over: what the owner holds at the identifier the
//! source names (a meeting created a moment ago, one whose delete has completed, an
//! identifier nothing was ever created under), the OTHER members the create carries beside the
//! source (none, tags, the meeting configuration, the encryption parameters), and the
//! idempotency token, which does not get a refused create past the resolution.
//!
//! Two services over ONE engine, dispatched through the real `MultiServiceRouter`, so what is
//! pinned is the emulator's HTTP behaviour across the hop and not an internal helper. It lives
//! in this crate rather than in the router's test binary, which stands at the link-size ceiling
//! the merge gate enforces.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmediapipelines_chimesdkmediapipelinesservice::state::source_meeting::REQUESTED_MEETING_NOT_FOUND_MESSAGE;
use service_com_amazonaws_chimesdkmediapipelines_chimesdkmediapipelinesservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for, and so the Region the meeting ARNs the owner
/// mints carry. Deliberately not the emulator's `us-east-1` default.
const REGION: &str = "us-west-2";

/// The collection route the capture pipelines hang off, from `smithy_query(query="digest")`.
const CAPTURE_PIPELINES: &str = "/sdk-media-capture-pipelines";

/// The error shape a create naming an unheld meeting carries, and the `ErrorCode` that shape
/// carries beside its message. Source:
/// `smithy_query(query="operation",operation="CreateMediaCapturePipeline")` and
/// `smithy_query(query="shape",shape="ErrorCode")`.
const BAD_REQUEST_EXCEPTION: &str = "BadRequestException";
const ERROR_CODE_BAD_REQUEST: &str = "BadRequest";

/// One emulator carrying the Chime SDK Meetings service beside this one over ONE shared engine,
/// exactly as the production router builds them.
struct Harness {
    router: MultiServiceRouter,
}

/// One request/response round trip.
struct Answer {
    status: u16,
    error_type: Option<String>,
    body: Value,
}

impl Answer {
    /// The wire error shape name, from `x-amzn-errortype` and falling back to `__type`.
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

    /// The refusal's sentence, whichever casing the layer that produced it spells.
    fn message(&self) -> String {
        self.body
            .pointer("/Message")
            .or_else(|| self.body.pointer("/message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_chimesdkmeetings_chimemeetingssdkservice::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// One call addressed to the family endpoint `endpoint_prefix`, which is what routes it to
    /// one of the two members: all six Chime services share the `chime` signing name.
    async fn call(
        &self,
        endpoint_prefix: &str,
        method: &str,
        path_and_query: &str,
        body: Option<Value>,
    ) -> Answer {
        let host = format!("{endpoint_prefix}.{REGION}.amazonaws.com");
        let payload = body.map_or_else(Vec::new, |value| {
            serde_json::to_vec(&value).expect("a JSON value serializes")
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{path_and_query}"))
            .header("host", &host)
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261216/{REGION}/chime/aws4_request, \
                     SignedHeaders=host;x-amz-date, Signature=0000"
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

    /// `CreateMeeting` in the owning control plane, answered with the `MeetingId` and the
    /// `MeetingArn` that service minted — the value a capture source then names.
    async fn create_meeting(&self, external_id: &str) -> (String, String) {
        let created = self
            .call(
                "meetings-chime",
                "POST",
                "/meetings",
                Some(json!({
                    "ClientRequestToken": format!("token-{external_id}"),
                    "ExternalMeetingId": external_id,
                    "MediaRegion": REGION,
                })),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case setup {external_id:?}: expected the meeting to be created, got {} with {}",
            created.status, created.body
        );
        let id = created.body.pointer("/Meeting/MeetingId").and_then(Value::as_str);
        let arn = created.body.pointer("/Meeting/MeetingArn").and_then(Value::as_str);
        match (id, arn) {
            (Some(id), Some(arn)) => (id.to_string(), arn.to_string()),
            _ => panic!(
                "case setup {external_id:?}: a created meeting carries an id and an ARN: {}",
                created.body
            ),
        }
    }

    /// `DeleteMeeting` in the owning control plane, then wait until its own read reports the
    /// meeting gone — the CONDITION the create's resolution reads, polled for under a deadline
    /// generous enough that a loaded host does not decide the outcome.
    async fn delete_meeting_and_wait(&self, meeting_id: &str) {
        let deleted = self
            .call(
                "meetings-chime",
                "DELETE",
                &format!("/meetings/{meeting_id}"),
                None,
            )
            .await;
        assert_eq!(
            deleted.status, 204,
            "case setup: expected the meeting to be deleted, got {} with {}",
            deleted.status, deleted.body
        );
        let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
        loop {
            let read = self
                .call(
                    "meetings-chime",
                    "GET",
                    &format!("/meetings/{meeting_id}"),
                    None,
                )
                .await;
            if read.status == 404 {
                return;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "case setup: the deleted meeting is still reported by its own control plane: \
                 {} with {}",
                read.status,
                read.body
            );
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    /// `CreateMediaCapturePipeline` with `body`.
    async fn create_capture_pipeline(&self, body: Value) -> Answer {
        self.call("media-pipelines-chime", "POST", CAPTURE_PIPELINES, Some(body))
            .await
    }

    /// Every media capture pipeline id this emulator holds, in order.
    async fn listed_pipeline_ids(&self) -> Vec<String> {
        let listed = self
            .call("media-pipelines-chime", "GET", CAPTURE_PIPELINES, None)
            .await;
        assert_eq!(
            listed.status, 200,
            "ListMediaCapturePipelines must serve: {}",
            listed.body
        );
        let mut ids: Vec<String> = listed.body["MediaCapturePipelines"]
            .as_array()
            .map(|pipelines| {
                pipelines
                    .iter()
                    .map(|pipeline| {
                        pipeline["MediaPipelineId"]
                            .as_str()
                            .unwrap_or_default()
                            .to_string()
                    })
                    .collect()
            })
            .unwrap_or_default();
        ids.sort();
        ids
    }
}

/// The create body naming `source_arn`, with the sink members the model requires beside it and
/// the idempotency token `token`.
fn capture_body(source_arn: &str, token: &str) -> Value {
    json!({
        "SourceType": "ChimeSdkMeeting",
        "SourceArn": source_arn,
        "SinkType": "S3Bucket",
        "SinkArn": "arn:aws:s3:::captures/meetings",
        "ClientRequestToken": token,
    })
}

/// Assert `answer` is the modelled refusal of a source meeting the owner holds none of.
fn assert_meeting_not_found(case: &str, answer: &Answer) {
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
        REQUESTED_MEETING_NOT_FOUND_MESSAGE,
        "case {case:?}: expected this service's source-meeting sentence, got {:?}",
        answer.message()
    );
}

/// RULE: the source meeting is resolved where Chime SDK Meetings holds it — a meeting it holds
/// is served, one it answers it holds none of is the modelled 400 with no pipeline left
/// behind, and a fresh idempotency token does not get such a create past the resolution.
#[tokio::test]
async fn a_capture_pipeline_is_minted_only_for_a_meeting_its_owner_still_holds() {
    let harness = Harness::new();
    let (_live_id, live) = harness.create_meeting("capture-live").await;
    let (doomed_id, doomed) = harness.create_meeting("capture-doomed").await;
    harness.delete_meeting_and_wait(&doomed_id).await;
    // A well-formed meeting ARN of this Region and account whose identifier nothing was ever
    // created under: the owner's own `GuidString` grammar, so the read reaches its store.
    let never_created = format!(
        "arn:aws:chime:{REGION}:{}:meeting/11111111-2222-4333-8444-555555555555",
        engine::EMULATOR_ACCOUNT_ID
    );

    // (case, the source ARN, whether the create is served)
    let rows: Vec<(&str, String, bool)> = vec![
        ("a meeting the owner holds", live.clone(), true),
        (
            "the ARN of a meeting whose delete has completed",
            doomed.clone(),
            false,
        ),
        (
            "an identifier nothing was ever created under",
            never_created.clone(),
            false,
        ),
        (
            "the deleted meeting again, under another token",
            doomed.clone(),
            false,
        ),
    ];

    let mut served: Vec<String> = Vec::new();
    for (index, (case, source_arn, admitted)) in rows.iter().enumerate() {
        let answered = harness
            .create_capture_pipeline(capture_body(source_arn, &format!("source-row-{index}")))
            .await;
        if *admitted {
            assert_eq!(
                answered.status, 201,
                "case {case:?}: expected the modelled 201, got {} with {}",
                answered.status, answered.body
            );
            assert_eq!(
                answered
                    .body
                    .pointer("/MediaCapturePipeline/SourceArn")
                    .and_then(Value::as_str),
                Some(source_arn.as_str()),
                "case {case:?}: expected the stored source to be reported, got {}",
                answered.body
            );
            served.push(
                answered
                    .body
                    .pointer("/MediaCapturePipeline/MediaPipelineId")
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: a minted pipeline carries an id: {}",
                            answered.body
                        )
                    })
                    .to_string(),
            );
        } else {
            assert_meeting_not_found(case, &answered);
        }
    }

    // A refused create leaves nothing behind: the pipelines the emulator holds are exactly the
    // ones the served rows minted.
    served.sort();
    let held = harness.listed_pipeline_ids().await;
    assert_eq!(
        held, served,
        "only the served creates may have left a pipeline behind, got {held:?}"
    );
}

/// RULE (the same resolution, whatever else the request carries): the members a create may
/// carry beside its source change nothing about the resolution — each is served for a meeting
/// the owner holds and refused for one it does not.
#[tokio::test]
async fn the_source_resolution_holds_whatever_else_the_create_carries() {
    let harness = Harness::new();
    let (_live_id, live) = harness.create_meeting("capture-extras-live").await;
    let (doomed_id, doomed) = harness.create_meeting("capture-extras-doomed").await;
    harness.delete_meeting_and_wait(&doomed_id).await;

    // (case, the extra members the create carries)
    let extras: Vec<(&str, Value)> = vec![
        ("the required members alone", json!({})),
        ("tags", json!({ "Tags": [{ "Key": "team", "Value": "capture" }] })),
        (
            "the Chime SDK meeting configuration",
            json!({
                "ChimeSdkMeetingConfiguration": {
                    "SourceConfiguration": {
                        "SelectedVideoStreams": {
                            "AttendeeIds": ["99999999-8888-4777-8666-555555555555"],
                        },
                    },
                    "ArtifactsConfiguration": {
                        "Audio": { "MuxType": "AudioOnly" },
                        "Video": { "State": "Enabled", "MuxType": "VideoOnly" },
                        "Content": { "State": "Disabled" },
                    },
                },
            }),
        ),
        (
            "the server-side encryption parameters",
            json!({
                "SseAwsKeyManagementParams": {
                    "AwsKmsKeyId": "alias/aws/chime",
                },
            }),
        ),
    ];

    for (index, (case, extra)) in extras.iter().enumerate() {
        for (source_case, source_arn, admitted) in [
            ("a meeting the owner holds", &live, true),
            ("a meeting whose delete has completed", &doomed, false),
        ] {
            let case = format!("{case} / {source_case}");
            let mut body = capture_body(source_arn, &format!("extras-{index}-{admitted}"));
            if let (Some(body), Some(extra)) = (body.as_object_mut(), extra.as_object()) {
                for (member, value) in extra {
                    body.insert(member.clone(), value.clone());
                }
            }
            let answered = harness.create_capture_pipeline(body).await;
            if admitted {
                assert_eq!(
                    answered.status, 201,
                    "case {case:?}: expected the modelled 201, got {} with {}",
                    answered.status, answered.body
                );
            } else {
                assert_meeting_not_found(&case, &answered);
            }
        }
    }
}
