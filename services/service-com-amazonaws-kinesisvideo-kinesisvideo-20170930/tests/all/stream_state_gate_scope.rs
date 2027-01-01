// SPDX-License-Identifier: CC0-1.0

//! How far the stream record's STATE GATE reaches across this service's write surface.
//!
//! The rule under test: a write of a stored stream record refuses a record the store
//! holds in a status other than `ACTIVE` with the modelled `ResourceInUseException`
//! (HTTP 400) and this service's one non-active sentence EXACTLY where the operation's
//! modelled error set declares that failure. An operation whose error set declares no
//! `ResourceInUseException` has no modelled way to report that condition, so it serves
//! its write whatever status the record carries — and what it wrote is what the matching
//! reader reports for as long as the record exists.
//!
//! Which side of that boundary each operation falls on is read off the model, not
//! guessed:
//! `smithy_query(query="operation",operation="TagStream,UntagStream,TagResource,UntagResource,DeleteEdgeConfiguration,UpdateStream,UpdateDataRetention,UpdateNotificationConfiguration,UpdateImageGenerationConfiguration,UpdateStreamStorageConfiguration,StartEdgeConfigurationUpdate,DeleteStream",model_path="services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/smithy-model/com-amazonaws-kinesisvideo-kinesisvideo-20170930.json")`
//! lists `ResourceInUseException` for the seven stream writes of the first table below
//! and for none of the five tag-and-edge writes beneath them.
//!
//! The rows span the whole `StreamName`/`StreamARN`-keyed write surface of a stored
//! stream record, on both sides of that boundary, rather than the one operation a report
//! names. `UpdateMediaStorageConfiguration` is the one stream-touching write left out:
//! it is keyed on the CHANNEL and words this condition with its own sentence for the pair
//! it maps, which `stream_configuration` and `media_storage_mapping_seam` already pin.
//!
//! Every case drives the real request walk (route -> deserialize -> validate -> handle ->
//! serialize) through [`MultiServiceRouter::dispatch`], so a response here is the same
//! bytes a client on the socket would see.

use std::collections::BTreeMap;
use std::sync::Arc;

use service_com_amazonaws_kinesisvideo_kinesisvideo_20170930 as kvs;
use smithy_server_runtime::MultiServiceRouter;

/// A router carrying only this service, over its own engine, with request
/// authentication off so a case can send an unsigned-but-scoped request.
fn harness() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(kvs::EmulatedService::new(engine));
    router
}

/// The emulator endpoint every case addresses.
const ENDPOINT_HOST: &str = "kinesisvideo.us-east-1.amazonaws.com";

/// The `Content-Type` `restJson1` answers with, success or failure.
const JSON_CONTENT_TYPE: &str = "application/json";

/// What this service says when the stream a mutation names is not `ACTIVE`, from
/// [`kvs::state::STREAM_NOT_ACTIVE_MESSAGE`].
const NOT_ACTIVE: &str = "The requested stream is not active.";

/// One answer from the router: HTTP status, the parsed JSON body, and the two response
/// headers the `restJson1` error envelope is made of.
struct Answer {
    status: u16,
    body: serde_json::Value,
    content_type: String,
    error_type: String,
}

impl Answer {
    /// The wire error code of a failure body (`__type`), with any Smithy namespace
    /// stripped.
    fn error_code(&self) -> String {
        self.body
            .get("__type")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .rsplit('#')
            .next()
            .unwrap_or("")
            .to_string()
    }

    /// The `Message` of a failure body, which is part of the refusal a caller reads.
    fn message(&self) -> String {
        self.body
            .get("Message")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_string()
    }
}

/// POST one restJson1 call to `path`.
async fn call(router: &MultiServiceRouter, path: &str, body: serde_json::Value) -> Answer {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{ENDPOINT_HOST}{path}"))
        .header("host", ENDPOINT_HOST)
        .header("content-type", JSON_CONTENT_TYPE)
        // The SigV4 credential scope is what routes the request to this service and
        // names its region; the signature itself is not checked here.
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/kinesisvideo/aws4_request, \
             SignedHeaders=host, Signature=0",
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string()
    };
    let content_type = header("content-type");
    let error_type = header("x-amzn-errortype");
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
    };
    Answer {
        status,
        body,
        content_type,
        error_type,
    }
}

/// Create a stream that retains data — which the edge-configuration writes require — and
/// return its `StreamARN`.
async fn create_stream(router: &MultiServiceRouter, name: &str) -> String {
    let answer = call(
        router,
        "/createStream",
        serde_json::json!({ "StreamName": name, "DataRetentionInHours": 1 }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {name:?}: CreateStream expected HTTP 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer
        .body
        .get("StreamARN")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| {
            panic!(
                "case {name:?}: CreateStream returned no StreamARN: {:?}",
                answer.body
            )
        })
        .to_string()
}

/// The `Version` `DescribeStream` reports for `name` — the optimistic-concurrency token a
/// row quotes in the request it sends.
async fn stream_version(router: &MultiServiceRouter, name: &str) -> String {
    let answer = call(
        router,
        "/describeStream",
        serde_json::json!({ "StreamName": name }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {name:?}: DescribeStream expected HTTP 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer
        .body
        .get("StreamInfo")
        .and_then(|info| info.get("Version"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| {
            panic!(
                "case {name:?}: DescribeStream reported no Version: {:?}",
                answer.body
            )
        })
        .to_string()
}

/// The tags `ListTagsForStream` reports for `name`, as a sorted map.
async fn stream_tags(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
) -> BTreeMap<String, String> {
    let answer = call(
        router,
        "/listTagsForStream",
        serde_json::json!({ "StreamName": name }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: ListTagsForStream expected HTTP 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer
        .body
        .get("Tags")
        .and_then(serde_json::Value::as_object)
        .map(|tags| {
            tags.iter()
                .map(|(key, value)| {
                    (
                        key.clone(),
                        value.as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The `SyncStatus` `DescribeEdgeConfiguration` reports for the stream `name`.
async fn edge_sync_status(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let answer = call(
        router,
        "/describeEdgeConfiguration",
        serde_json::json!({ "StreamName": name }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: DescribeEdgeConfiguration expected HTTP 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer
        .body
        .get("SyncStatus")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: DescribeEdgeConfiguration reported no SyncStatus: {:?}",
                answer.body
            )
        })
        .to_string()
}

/// An `EdgeConfig` whose every value satisfies its member's modelled constraint
/// (`MediaUriSecretArn`'s Secrets Manager pattern, `MediaUriType`'s enum), so the
/// boundary validator passes the request through to the rule under test.
fn edge_config() -> serde_json::Value {
    serde_json::json!({
        "HubDeviceArn": "arn:aws:iot:us-east-1:000000000000:thing/gate-scope-hub",
        "RecorderConfig": {
            "MediaSourceConfig": {
                "MediaUriSecretArn":
                    "arn:aws:secretsmanager:us-east-1:000000000000:secret:gate-scope",
                "MediaUriType": "RTSP_URI"
            }
        }
    })
}

/// What the stream under test must already carry before the row's write is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Prerequisite {
    /// Nothing beyond the created, `ACTIVE` stream.
    None,
    /// An edge configuration, which `DeleteEdgeConfiguration` needs to have something to
    /// delete at all (its own `StreamEdgeConfigurationNotFoundException` otherwise).
    EdgeConfiguration,
    /// One stored tag, so the row's removal really writes the record rather than asking
    /// for the state the map is already in.
    StoredTag,
}

/// What the record carries after a SERVED write, read back through the record's own
/// reader so a row cannot pass against a handler that stored nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Observed {
    /// The stream's whole tag map, as `ListTagsForStream` must report it afterwards.
    Tags(&'static [(&'static str, &'static str)]),
    /// The `SyncStatus` `DescribeEdgeConfiguration` must report afterwards.
    EdgeSyncStatus(&'static str),
}

/// What the row expects back once the record is no longer `ACTIVE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// The modelled `ResourceInUseException`, which this operation declares.
    RefusedAsInUse,
    /// HTTP 200: this operation declares no `ResourceInUseException`, so the status is
    /// not a condition it can report — and the write it served is a real one, visible
    /// through the record's own reader.
    Served(Observed),
}

/// The identifiers and the token a row's request is built from.
struct Addressed {
    name: String,
    arn: String,
    version: String,
}

/// One write of a stored stream record, as the census table below drives it.
struct Write {
    case: &'static str,
    /// The operation's request path, from the model's `http` binding.
    path: &'static str,
    /// The request body, built from the stream the row created.
    request: fn(&Addressed) -> serde_json::Value,
    expected: Expected,
    prerequisite: Prerequisite,
}

/// Every `StreamName`/`StreamARN`-keyed write of a stored stream record this service
/// binds, each with the side of the gate boundary its modelled error set puts it on. The
/// seven that declare `ResourceInUseException` come first, then the five that declare
/// none.
fn stream_writes() -> Vec<Write> {
    vec![
        Write {
            case: "UpdateStream rewriting the stream's metadata",
            path: "/updateStream",
            request: |addressed| {
                serde_json::json!({
                    "StreamName": addressed.name,
                    "CurrentVersion": addressed.version,
                    "DeviceName": "camera_02"
                })
            },
            expected: Expected::RefusedAsInUse,
            prerequisite: Prerequisite::None,
        },
        Write {
            case: "UpdateDataRetention increasing the retention period",
            path: "/updateDataRetention",
            request: |addressed| {
                serde_json::json!({
                    "StreamARN": addressed.arn,
                    "CurrentVersion": addressed.version,
                    "Operation": "INCREASE_DATA_RETENTION",
                    "DataRetentionChangeInHours": 1
                })
            },
            expected: Expected::RefusedAsInUse,
            prerequisite: Prerequisite::None,
        },
        Write {
            case: "UpdateNotificationConfiguration storing a notification configuration",
            path: "/updateNotificationConfiguration",
            request: |addressed| {
                serde_json::json!({
                    "StreamName": addressed.name,
                    "NotificationConfiguration": {
                        "Status": "ENABLED",
                        "DestinationConfig": {
                            "Uri": "arn:aws:sns:us-east-1:000000000000:kvs-gate-scope"
                        }
                    }
                })
            },
            expected: Expected::RefusedAsInUse,
            prerequisite: Prerequisite::None,
        },
        Write {
            case: "UpdateImageGenerationConfiguration storing an image configuration",
            path: "/updateImageGenerationConfiguration",
            request: |addressed| {
                serde_json::json!({
                    "StreamARN": addressed.arn,
                    "ImageGenerationConfiguration": {
                        "Status": "ENABLED",
                        "ImageSelectorType": "SERVER_TIMESTAMP",
                        "DestinationConfig": {
                            "Uri": "s3://kvs-gate-scope/images",
                            "DestinationRegion": "us-east-1"
                        },
                        "SamplingInterval": 3000,
                        "Format": "JPEG"
                    }
                })
            },
            expected: Expected::RefusedAsInUse,
            prerequisite: Prerequisite::None,
        },
        Write {
            case: "UpdateStreamStorageConfiguration moving the default storage tier",
            path: "/updateStreamStorageConfiguration",
            request: |addressed| {
                serde_json::json!({
                    "StreamName": addressed.name,
                    "CurrentVersion": addressed.version,
                    "StreamStorageConfiguration": { "DefaultStorageTier": "WARM" }
                })
            },
            expected: Expected::RefusedAsInUse,
            prerequisite: Prerequisite::None,
        },
        Write {
            case: "StartEdgeConfigurationUpdate submitting an edge configuration",
            path: "/startEdgeConfigurationUpdate",
            request: |addressed| {
                serde_json::json!({
                    "StreamARN": addressed.arn,
                    "EdgeConfig": edge_config()
                })
            },
            expected: Expected::RefusedAsInUse,
            prerequisite: Prerequisite::None,
        },
        Write {
            case: "DeleteStream marking a record whose deletion is already under way",
            path: "/deleteStream",
            request: |addressed| {
                serde_json::json!({
                    "StreamARN": addressed.arn,
                    "CurrentVersion": addressed.version
                })
            },
            expected: Expected::RefusedAsInUse,
            prerequisite: Prerequisite::None,
        },
        Write {
            case: "TagStream merging a tag into the stream's map",
            path: "/tagStream",
            request: |addressed| {
                serde_json::json!({
                    "StreamARN": addressed.arn,
                    "Tags": { "owner": "gate-scope" }
                })
            },
            expected: Expected::Served(Observed::Tags(&[("owner", "gate-scope")])),
            prerequisite: Prerequisite::None,
        },
        Write {
            case: "UntagStream removing a key the stream carries",
            path: "/untagStream",
            request: |addressed| {
                serde_json::json!({
                    "StreamName": addressed.name,
                    "TagKeyList": ["owner"]
                })
            },
            expected: Expected::Served(Observed::Tags(&[])),
            prerequisite: Prerequisite::StoredTag,
        },
        Write {
            case: "TagResource merging a tag through the ResourceARN surface",
            path: "/TagResource",
            request: |addressed| {
                serde_json::json!({
                    "ResourceARN": addressed.arn,
                    "Tags": [{ "Key": "owner", "Value": "gate-scope" }]
                })
            },
            expected: Expected::Served(Observed::Tags(&[("owner", "gate-scope")])),
            prerequisite: Prerequisite::None,
        },
        Write {
            case: "UntagResource removing a key through the ResourceARN surface",
            path: "/UntagResource",
            request: |addressed| {
                serde_json::json!({
                    "ResourceARN": addressed.arn,
                    "TagKeyList": ["owner"]
                })
            },
            expected: Expected::Served(Observed::Tags(&[])),
            prerequisite: Prerequisite::StoredTag,
        },
        Write {
            case: "DeleteEdgeConfiguration starting the configuration's removal",
            path: "/deleteEdgeConfiguration",
            request: |addressed| serde_json::json!({ "StreamARN": addressed.arn }),
            // The non-terminal `SyncStatus` the delete writes, from
            // [`kvs::state::SYNC_STATUS_DELETING`] via
            // `smithy_query(query="shape", shape="SyncStatus")`.
            expected: Expected::Served(Observed::EdgeSyncStatus("DELETING")),
            prerequisite: Prerequisite::EdgeConfiguration,
        },
    ]
}

/// Assert `answer` is the refusal a stream mutation of a non-`ACTIVE` stream gets from
/// the operations that declare it: HTTP 400, `ResourceInUseException`, this service's one
/// fixed sentence for the class, in the `restJson1` error envelope.
fn assert_refused_as_in_use(answer: &Answer, case: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        "ResourceInUseException",
        "case {case:?}: expected error code ResourceInUseException, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.message(),
        NOT_ACTIVE,
        "case {case:?}: expected Message {NOT_ACTIVE:?}, got {:?}",
        answer.body
    );
    assert_eq!(
        (answer.content_type.as_str(), answer.error_type.as_str()),
        (JSON_CONTENT_TYPE, "ResourceInUseException"),
        "case {case:?}: expected the restJson1 error envelope, got ({:?}, {:?})",
        answer.content_type,
        answer.error_type
    );
}

/// RULE: a write of a stored stream record reads the record's status before it writes
/// EXACTLY where the operation's modelled error set declares `ResourceInUseException` —
/// those writes answer HTTP 400 with that code and this service's one non-active sentence
/// for a record the store no longer holds `ACTIVE`, and the writes whose error set
/// declares no such failure are served, because the status is not a condition they can
/// report to the caller at all.
///
/// The rows are every `StreamName`/`StreamARN`-keyed write of a stored stream record,
/// addressed by either half of that identifier pair, each probed in the `DELETING` status
/// its own `DeleteStream` left the record in — the one non-terminal status a record holds
/// without the clock moving it back to `ACTIVE` underneath the probe.
#[tokio::test]
async fn a_stream_write_gates_on_the_record_status_exactly_where_the_model_declares_it() {
    let router = harness();

    for (index, write) in stream_writes().into_iter().enumerate() {
        let case = write.case;
        let name = format!("gate-scope-{index}");
        let arn = create_stream(&router, &name).await;
        crate::stream_configuration::poll_until_active(&router, &name).await;

        match write.prerequisite {
            Prerequisite::None => {}
            Prerequisite::EdgeConfiguration => {
                let answer = call(
                    &router,
                    "/startEdgeConfigurationUpdate",
                    serde_json::json!({ "StreamName": &name, "EdgeConfig": edge_config() }),
                )
                .await;
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: the prerequisite StartEdgeConfigurationUpdate expected \
                     HTTP 200, got {} with {:?}",
                    answer.status, answer.body
                );
            }
            Prerequisite::StoredTag => {
                let answer = call(
                    &router,
                    "/tagStream",
                    serde_json::json!({
                        "StreamName": &name,
                        "Tags": { "owner": "gate-scope" }
                    }),
                )
                .await;
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: the prerequisite TagStream expected HTTP 200, got {} \
                     with {:?}",
                    answer.status, answer.body
                );
            }
        }

        let addressed = Addressed {
            version: stream_version(&router, &name).await,
            name: name.clone(),
            arn: arn.clone(),
        };
        let request = (write.request)(&addressed);

        // The record leaves this call in `DELETING`: "This method marks the stream for
        // deletion", and the removal itself is owed by the clock, so the probe below
        // reaches a record the store still holds in a status that is not `ACTIVE`.
        let marked = call(
            &router,
            "/deleteStream",
            serde_json::json!({ "StreamARN": &arn }),
        )
        .await;
        assert_eq!(
            marked.status, 200,
            "case {case:?}: DeleteStream expected HTTP 200, got {} with {:?}",
            marked.status, marked.body
        );

        let answer = call(&router, write.path, request).await;
        match write.expected {
            Expected::RefusedAsInUse => assert_refused_as_in_use(&answer, case),
            Expected::Served(observed) => {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: an operation whose model declares no \
                     ResourceInUseException has no way to report the record's status, so \
                     it is served: expected HTTP 200, got {} with {:?}",
                    answer.status, answer.body
                );
                // And the write it served is a REAL one: the record's own reader reports
                // what it wrote while the store still holds the record.
                match observed {
                    Observed::Tags(expected) => {
                        let stored = stream_tags(&router, case, &name).await;
                        let expected: BTreeMap<String, String> = expected
                            .iter()
                            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                            .collect();
                        assert_eq!(
                            stored, expected,
                            "case {case:?}: expected the tag reader to report \
                             {expected:?}, got {stored:?}"
                        );
                    }
                    Observed::EdgeSyncStatus(expected) => {
                        let reported = edge_sync_status(&router, case, &name).await;
                        assert_eq!(
                            reported, expected,
                            "case {case:?}: expected the edge configuration to report \
                             SyncStatus {expected:?}, got {reported:?}"
                        );
                    }
                }
            }
        }
    }
}

/// Which non-terminal status the record is in when the tag write reaches it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Transient {
    /// The status a created record carries until the clock owes it `ACTIVE`.
    Creating,
    /// The status a marked record carries until the clock owes its removal.
    Deleting,
}

/// RULE: a tag write, whose model declares no `ResourceInUseException`, is served against
/// a stream record the store holds in a non-terminal status, and it is a REAL write — the
/// tag reader of the same record reports exactly what it wrote, for as long as the store
/// holds the record.
///
/// The rows are the two non-terminal statuses a stream record carries, reached through
/// both tagging surfaces (`StreamARN`-keyed and `ResourceARN`-keyed) so the rule is shown
/// to hold for either, and each row reads the map back through `ListTagsForStream`.
#[tokio::test]
async fn a_tag_write_to_a_non_active_record_is_served_and_reads_back() {
    let router = harness();

    // A row in [`Transient::Creating`] sends its write straight after the create, inside
    // the span the record reports `CREATING` for. Whether the clock has already settled
    // that move when the write lands changes nothing a row asserts: the expected answer
    // for a write whose model declares no `ResourceInUseException` is HTTP 200 in either
    // status, so the case does not depend on how fast the host runs.
    for (index, (case, transient, through_resource_arn)) in [
        (
            "a record whose creation is still under way",
            Transient::Creating,
            false,
        ),
        (
            "a record already marked for deletion",
            Transient::Deleting,
            false,
        ),
        (
            "a creating record tagged through the ResourceARN surface",
            Transient::Creating,
            true,
        ),
        (
            "a deleting record tagged through the ResourceARN surface",
            Transient::Deleting,
            true,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("tag-transient-{index}");
        let arn = create_stream(&router, &name).await;

        if transient == Transient::Deleting {
            crate::stream_configuration::poll_until_active(&router, &name).await;
            let marked = call(
                &router,
                "/deleteStream",
                serde_json::json!({ "StreamARN": &arn }),
            )
            .await;
            assert_eq!(
                marked.status, 200,
                "case {case:?}: DeleteStream expected HTTP 200, got {} with {:?}",
                marked.status, marked.body
            );
        }

        let (path, body) = if through_resource_arn {
            (
                "/TagResource",
                serde_json::json!({
                    "ResourceARN": &arn,
                    "Tags": [{ "Key": "owner", "Value": "gate-scope" }]
                }),
            )
        } else {
            (
                "/tagStream",
                serde_json::json!({ "StreamARN": &arn, "Tags": { "owner": "gate-scope" } }),
            )
        };
        let answer = call(&router, path, body).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: {path} expected HTTP 200, got {} with {:?}",
            answer.status, answer.body
        );

        let stored = stream_tags(&router, case, &name).await;
        assert_eq!(
            stored,
            BTreeMap::from([("owner".to_string(), "gate-scope".to_string())]),
            "case {case:?}: the accepted tag must be the tag the reader reports, got \
             {stored:?}"
        );
    }
}

/// RULE: a tag a served write stored on a record whose deletion is under way lives
/// exactly as long as the record does — the tags are part of the record, so the clock's
/// removal of the record takes them with it, and the reader then answers the
/// missing-resource refusal rather than an empty map.
#[tokio::test]
async fn tags_written_to_a_deleting_record_go_with_the_record() {
    let router = harness();

    let name = "tag-outlives-nothing";
    let arn = create_stream(&router, name).await;
    crate::stream_configuration::poll_until_active(&router, name).await;

    let marked = call(
        &router,
        "/deleteStream",
        serde_json::json!({ "StreamARN": &arn }),
    )
    .await;
    assert_eq!(
        marked.status, 200,
        "DeleteStream expected HTTP 200, got {} with {:?}",
        marked.status, marked.body
    );

    let answer = call(
        &router,
        "/tagStream",
        serde_json::json!({ "StreamARN": &arn, "Tags": { "owner": "gate-scope" } }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case \"tagging a deleting record\": expected HTTP 200, got {} with {:?}",
        answer.status, answer.body
    );

    // The CONDITION the case waits on is the record's removal, not a stretch of the
    // clock, so a loaded host only takes longer rather than failing.
    crate::stream_configuration::poll_until_removed(&router, name).await;

    let answer = call(
        &router,
        "/listTagsForStream",
        serde_json::json!({ "StreamName": name }),
    )
    .await;
    assert_eq!(
        (answer.status, answer.error_code().as_str()),
        (404, "ResourceNotFoundException"),
        "case \"reading the tags of a removed record\": expected HTTP 404 \
         ResourceNotFoundException, got {} with {:?}",
        answer.status,
        answer.body
    );
}
