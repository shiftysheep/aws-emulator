// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage for the ONE refusal this service answers when the signaling
//! channel a call addressed resolves to no stored record.
//!
//! RULE under test: every operation addressed to a signaling channel answers a channel that
//! resolves to no record with ONE failure — HTTP 404, `ResourceNotFoundException` and the
//! single channel sentence [`kvs::state::CHANNEL_NOT_FOUND_MESSAGE`] — whichever identifier
//! the operation takes (`ChannelARN`, `ChannelName`, or the bare `ResourceARN` of the
//! tagging operations whenever that ARN's resource segment is not a stream's), whether the
//! operation READS the record or WRITES it, and reported before any guard of that
//! operation's own (its `CurrentVersion` check, its state gate, its media-storage
//! interlock, the structures its own input documents as required), leaving the store
//! exactly as it was.
//!
//! The rows differ along HOW the addressed channel is absent — a name never held, a name
//! held at another creation instant, an ARN minted in another region, a record whose delete
//! has fallen due, an ARN naming a resource kind this service never mints, and the ARN of
//! the OTHER resource kind it does mint — and along the identifier form each operation
//! takes.
//!
//! The router harness and the refusal extractors are the sibling `stream_data_retention`
//! suite's, and the channel activation poll the `stream_configuration` suite's: every suite
//! is a module of this crate's one test target, so what those publish is shared rather than
//! copied.

use std::time::Duration;

use service_com_amazonaws_kinesisvideo_kinesisvideo_20170930 as kvs;
use smithy_server_runtime::MultiServiceRouter;

use crate::stream_configuration::poll_until_channel_active;
use crate::stream_data_retention::{call, error_code, error_message, harness};

/// The region every case of this suite is scoped to, which is the region
/// [`crate::stream_data_retention::call`] signs for.
const CASE_REGION: &str = "us-east-1";

/// A region that is NOT the one these cases are scoped to, for an ARN minted elsewhere.
const FOREIGN_REGION: &str = "us-west-2";

/// The error code a 404 of either resource kind carries, from
/// `smithy_query(query="operation", operation="DescribeSignalingChannel")`.
const NOT_FOUND_CODE: &str = "ResourceNotFoundException";

/// A `CurrentVersion` in the modelled `^[a-zA-Z0-9]+$` form that no stored record can be
/// carrying, so a mutation reaching its own version guard would answer the conflict instead
/// of the absence.
const STALE_VERSION: &str = "0000000000000000";

/// How often the deletion poll below looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// How long the deletion poll keeps looking before it gives up. Generous on purpose: the
/// deletion span is not what these cases assert, only that the record is gone once it has
/// fallen due.
const REMOVAL_DEADLINE: Duration = Duration::from_secs(60);

/// Create a signaling channel named `name` and answer its `ChannelARN`.
async fn create_channel(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = call(
        router,
        "/createSignalingChannel",
        serde_json::json!({ "ChannelName": name }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {name:?}: CreateSignalingChannel expected HTTP 200, got {status} with {body:?}"
    );
    body.get("ChannelARN")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| {
            panic!("case {name:?}: CreateSignalingChannel returned no ChannelARN: {body:?}")
        })
        .to_string()
}

/// Create a stream named `name` and answer its `StreamARN`.
async fn create_stream(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = call(
        router,
        "/createStream",
        serde_json::json!({ "StreamName": name }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {name:?}: CreateStream expected HTTP 200, got {status} with {body:?}"
    );
    body.get("StreamARN")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("case {name:?}: CreateStream returned no StreamARN: {body:?}"))
        .to_string()
}

/// Look at `DescribeSignalingChannel` until `name` names no record at all.
///
/// The CONDITION is what this waits on, never a stretch of the clock: a delete only puts
/// the clock in debt for the removal, so a loaded host takes longer rather than failing,
/// and the deadline is a hung-store bound rather than a timing assertion.
async fn poll_until_channel_removed(router: &MultiServiceRouter, name: &str) {
    let deadline = std::time::Instant::now() + REMOVAL_DEADLINE;
    loop {
        let (status, body) = call(
            router,
            "/describeSignalingChannel",
            serde_json::json!({ "ChannelName": name }),
        )
        .await;
        if status == 404 {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "channel {name:?} was never removed: last answer {status} with {body:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The same ARN with another creation instant in its trailing segment, which is a
/// well-formed `ChannelARN` of a record the store does not hold.
fn with_creation_instant(arn: &str, instant: i64) -> String {
    let (prefix, _) = arn
        .rsplit_once('/')
        .unwrap_or_else(|| panic!("{arn:?} carries a creation instant"));
    format!("{prefix}/{instant}")
}

/// Every request form this service serves that is ADDRESSED TO a signaling channel by ARN,
/// as a function of the ARN: the three readers of a stored channel and the three writers of
/// one, each in the forms whose other members would otherwise decide the answer.
///
/// `absent_stream_arn` is the stream the enabling media-storage form names, which this
/// store does not hold either — so a request that got past the channel it addresses would
/// answer about the stream instead.
fn channel_addressed_forms(
    arn: &str,
    absent_stream_arn: &str,
) -> Vec<(String, &'static str, serde_json::Value)> {
    vec![
        (
            "DescribeSignalingChannel".to_string(),
            "/describeSignalingChannel",
            serde_json::json!({ "ChannelARN": arn }),
        ),
        (
            "DescribeMediaStorageConfiguration".to_string(),
            "/describeMediaStorageConfiguration",
            serde_json::json!({ "ChannelARN": arn }),
        ),
        (
            "GetSignalingChannelEndpoint".to_string(),
            "/getSignalingChannelEndpoint",
            serde_json::json!({
                "ChannelARN": arn,
                "SingleMasterChannelEndpointConfiguration": {
                    "Protocols": ["HTTPS"],
                    "Role": "MASTER",
                },
            }),
        ),
        (
            "GetSignalingChannelEndpoint naming no endpoint configuration".to_string(),
            "/getSignalingChannelEndpoint",
            serde_json::json!({ "ChannelARN": arn }),
        ),
        (
            "UpdateSignalingChannel".to_string(),
            "/updateSignalingChannel",
            serde_json::json!({
                "ChannelARN": arn,
                "CurrentVersion": STALE_VERSION,
                "SingleMasterConfiguration": { "MessageTtlSeconds": 60 },
            }),
        ),
        (
            "UpdateSignalingChannel naming no configuration".to_string(),
            "/updateSignalingChannel",
            serde_json::json!({ "ChannelARN": arn, "CurrentVersion": STALE_VERSION }),
        ),
        (
            "UpdateMediaStorageConfiguration disabling".to_string(),
            "/updateMediaStorageConfiguration",
            serde_json::json!({
                "ChannelARN": arn,
                "MediaStorageConfiguration": { "Status": "DISABLED" },
            }),
        ),
        (
            "UpdateMediaStorageConfiguration enabling into an absent stream".to_string(),
            "/updateMediaStorageConfiguration",
            serde_json::json!({
                "ChannelARN": arn,
                "MediaStorageConfiguration": {
                    "Status": "ENABLED",
                    "StreamARN": absent_stream_arn,
                },
            }),
        ),
        (
            "DeleteSignalingChannel".to_string(),
            "/deleteSignalingChannel",
            serde_json::json!({ "ChannelARN": arn, "CurrentVersion": STALE_VERSION }),
        ),
        (
            "DeleteSignalingChannel quoting no version".to_string(),
            "/deleteSignalingChannel",
            serde_json::json!({ "ChannelARN": arn }),
        ),
    ]
}

/// Every request form addressed by a bare `ResourceARN`, which names whichever of this
/// service's two resource kinds the ARN's own resource segment names.
fn arn_keyed_forms(arn: &str) -> Vec<(String, &'static str, serde_json::Value)> {
    vec![
        (
            "ListTagsForResource".to_string(),
            "/ListTagsForResource",
            serde_json::json!({ "ResourceARN": arn }),
        ),
        (
            "TagResource".to_string(),
            "/TagResource",
            serde_json::json!({
                "ResourceARN": arn,
                "Tags": [{ "Key": "owner", "Value": "fleet" }],
            }),
        ),
        (
            "UntagResource".to_string(),
            "/UntagResource",
            serde_json::json!({ "ResourceARN": arn, "TagKeyList": ["owner"] }),
        ),
    ]
}

/// Assert one answer is the channel-absence refusal: HTTP 404, the not-found code, and the
/// one channel sentence.
fn assert_channel_not_found(case: &str, status: u16, body: &serde_json::Value) {
    assert_eq!(
        (status, error_code(body).as_str(), error_message(body).as_str()),
        (404, NOT_FOUND_CODE, kvs::state::CHANNEL_NOT_FOUND_MESSAGE),
        "case {case}: an unresolvable channel is one refusal, got {status} with {body:?}"
    );
}

/// RULE: every operation addressed to a signaling channel that resolves to no stored record
/// — reader or writer, by `ChannelARN` or by the bare `ResourceARN` whose resource segment
/// is not a stream's — answers HTTP 404, `ResourceNotFoundException` and the one channel
/// sentence, before any guard of its own and without touching the store.
///
/// The rows differ along how the addressed channel is absent: a name the store never held,
/// a stored name at another creation instant, an ARN minted in another region, a record
/// whose delete has fallen due, an ARN naming a resource kind this service never mints, and
/// the ARN of the other resource kind it does mint.
#[tokio::test]
async fn an_absent_channel_is_one_refusal_on_every_surface_addressed_to_it() {
    /// One row: how the addressed channel is absent, and whether the ARN names no stored
    /// resource of EITHER kind — only then do the ARN-keyed tagging operations address the
    /// channel surface too.
    struct Row {
        label: String,
        identifier: String,
        names_no_resource: bool,
    }

    let router = harness();

    // One stored channel and one stored stream, so a row can address what the store does
    // hold with an identifier that still names no channel.
    let kept = "kept-channel";
    let kept_arn = create_channel(&router, kept).await;
    let stream_arn = create_stream(&router, "kept-stream").await;

    // A channel created, activated and deleted, so its removal has fallen due: an ARN that
    // once resolved and now names nothing.
    let gone = "retired-channel";
    let gone_arn = create_channel(&router, gone).await;
    poll_until_channel_active(&router, gone).await;
    let (status, body) = call(
        &router,
        "/deleteSignalingChannel",
        serde_json::json!({ "ChannelARN": gone_arn }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {gone:?}: DeleteSignalingChannel expected HTTP 200, got {status} with {body:?}"
    );
    poll_until_channel_removed(&router, gone).await;

    // A stream this store does not hold, named by the enabling media-storage form: the
    // channel the call addresses is what the refusal is about, not the stream.
    let absent_stream_arn = kvs::state::stream_arn(CASE_REGION, "stream-never-created", 1_700_000);

    let rows = [
        Row {
            label: "a channel ARN under a name the store never held".to_string(),
            identifier: kvs::state::channel_arn(CASE_REGION, "channel-never-created", 1_700_000),
            names_no_resource: true,
        },
        Row {
            label: "a stored channel's name at another creation instant".to_string(),
            identifier: with_creation_instant(&kept_arn, 1),
            names_no_resource: true,
        },
        Row {
            label: "a channel ARN minted in another region".to_string(),
            identifier: kvs::state::channel_arn(FOREIGN_REGION, kept, 1_700_000),
            names_no_resource: true,
        },
        Row {
            label: "the ARN of a channel whose delete has fallen due".to_string(),
            identifier: gone_arn.clone(),
            names_no_resource: true,
        },
        Row {
            label: "an ARN naming a resource kind this service never mints".to_string(),
            identifier: kept_arn.replacen(
                &format!(":{}/", kvs::state::RESOURCE_KIND_CHANNEL),
                ":widget/",
                1,
            ),
            names_no_resource: true,
        },
        Row {
            // The tagging trio DOES serve this one — it names a stored stream — so it is
            // driven over the channel-addressed operations only.
            label: "the ARN of a stream this region does hold".to_string(),
            identifier: stream_arn.clone(),
            names_no_resource: false,
        },
    ];

    assert_ne!(
        with_creation_instant(&kept_arn, 1),
        kept_arn,
        "the creation instant is what the second row varies, got {kept_arn:?}"
    );

    for row in &rows {
        let forms = channel_addressed_forms(&row.identifier, &absent_stream_arn)
            .into_iter()
            .chain(if row.names_no_resource {
                arn_keyed_forms(&row.identifier)
            } else {
                Vec::new()
            });
        for (operation, path, request) in forms {
            let case = format!("{operation} on {}: {}", row.label, row.identifier);
            let (status, body) = call(&router, path, request).await;
            assert_channel_not_found(&case, status, &body);
        }
    }

    // Nothing above reached a guard that writes: the stored channel is exactly as its
    // create left it, and the store still holds it.
    let (status, body) = call(
        &router,
        "/describeSignalingChannel",
        serde_json::json!({ "ChannelName": kept }),
    )
    .await;
    assert_eq!(
        (
            status,
            body.pointer("/ChannelInfo/ChannelARN")
                .and_then(serde_json::Value::as_str),
        ),
        (200, Some(kept_arn.as_str())),
        "case {kept:?}: a refusal about another channel leaves this one readable, got \
         {status} with {body:?}"
    );
    let (status, tags) = call(
        &router,
        "/ListTagsForResource",
        serde_json::json!({ "ResourceARN": kept_arn }),
    )
    .await;
    assert_eq!(
        (
            status,
            tags.get("Tags")
                .and_then(serde_json::Value::as_object)
                .map(serde_json::Map::len),
        ),
        (200, Some(0)),
        "case {kept:?}: a refused TagResource about another ARN tags nothing here, got \
         {status} with {tags:?}"
    );
    let (status, listed) = call(&router, "/listSignalingChannels", serde_json::json!({})).await;
    assert_eq!(
        (
            status,
            listed
                .get("ChannelInfoList")
                .and_then(serde_json::Value::as_array)
                .map(Vec::len),
        ),
        (200, Some(1)),
        "case {kept:?}: the store holds only the channel that was not deleted, got {status} \
         with {listed:?}"
    );
}

/// RULE, on the identifier form the two channel READERS also take: a `ChannelName` that
/// names no stored record answers the same one refusal as an ARN that names none.
///
/// The rows differ along how the name misses: never held, held by a record whose delete has
/// fallen due, and differing from a stored name only in case — names are matched as the
/// modelled `^[a-zA-Z0-9_.-]+$` writes them.
#[tokio::test]
async fn an_absent_channel_name_is_the_same_refusal() {
    let router = harness();
    let kept = "Cased-Channel";
    create_channel(&router, kept).await;

    let gone = "named-and-retired";
    let gone_arn = create_channel(&router, gone).await;
    poll_until_channel_active(&router, gone).await;
    let (status, body) = call(
        &router,
        "/deleteSignalingChannel",
        serde_json::json!({ "ChannelARN": gone_arn }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {gone:?}: DeleteSignalingChannel expected HTTP 200, got {status} with {body:?}"
    );
    poll_until_channel_removed(&router, gone).await;

    let names = [
        ("a name the store never held", "name-never-created"),
        ("a name whose record was removed", gone),
        ("a stored name in another case", "cased-channel"),
    ];
    // The two operations of the channel surface whose input models the `ChannelName` half
    // of the identifier pair, from `smithy_query(query="operation",
    // operation="DescribeSignalingChannel,DescribeMediaStorageConfiguration")`.
    let readers = [
        "/describeSignalingChannel",
        "/describeMediaStorageConfiguration",
    ];

    for (label, name) in names {
        for path in readers {
            let case = format!("{path} on {label}: {name:?}");
            let (status, body) = call(
                &router,
                path,
                serde_json::json!({ "ChannelName": name }),
            )
            .await;
            assert_channel_not_found(&case, status, &body);
        }
    }
}

/// RULE, on the other half of the shared resolution: the operations addressed by a bare
/// `ResourceARN` word the refusal of whichever resource kind the ARN names, so a STREAM ARN
/// that resolves to no stored stream carries the stream sentence rather than the channel
/// one.
#[tokio::test]
async fn an_absent_stream_arn_is_the_stream_sentence() {
    let router = harness();
    let absent = kvs::state::stream_arn(CASE_REGION, "stream-never-created", 1_700_000);

    for (operation, path, request) in arn_keyed_forms(&absent) {
        let (status, body) = call(&router, path, request).await;
        assert_eq!(
            (
                status,
                error_code(&body).as_str(),
                error_message(&body).as_str()
            ),
            (404, NOT_FOUND_CODE, kvs::state::STREAM_NOT_FOUND_MESSAGE),
            "case {operation} on {absent}: an ARN naming a stream is refused as a stream, \
             got {status} with {body:?}"
        );
    }
}
