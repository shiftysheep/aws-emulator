// SPDX-License-Identifier: CC0-1.0

//! The two control-plane seams of this registry, driven through the served operation.
//!
//! [`super::set_channel_resource_policy`] is the ONE seam that carries a channel's
//! resource policy — and therefore its `externalId` requirement — into this registry, and
//! [`super::channel_ingestion`] is the ONE reader the control plane reports this data
//! plane's ingestion facts through, which answers the channel's MOST RECENT accepted
//! event. Both are exercised here against `PutAuditEvents` as a client reaches it, so the
//! seam this module documents is the seam a request actually goes through.

use std::sync::Arc;

use super::{channel_ingestion, service_state, set_channel_resource_policy, Channel};
use crate::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region the emulator's own account mints channel ARNs in for these cases.
const REGION: &str = "us-east-1";

/// The access key id a case signs with: a key neither STS nor IAM holds a record for,
/// which is the position the account's own published credential is in.
const ACCESS_KEY_ID: &str = "AKIAEMULATORTEST";

/// One complete `eventData` payload carrying the content CloudTrail's open audit event
/// schema requires: `version`, `userIdentity` with its `type` and `principalId`,
/// `eventSource`, `eventTime` and `UID`.
const AUDIT_EVENT: &str = r#"{"version":"1.0.0","userIdentity":{"type":"CustomUser","principalId":"principal-1"},"eventSource":"custom.app","eventName":"Login","eventTime":"2026-01-01T00:00:00Z","UID":"8d1f8c6e-0b1a-4f3c-9a2d-5e6f70819203"}"#;

/// A channel ARN in the emulator's own account, as `cloudtrail:CreateChannel` mints one.
fn channel_arn(channel_id: &str) -> String {
    ::engine::emulator_arn("cloudtrail", REGION, &format!("channel/{channel_id}"))
}

/// This service mounted on an engine of its own, reached the way a client reaches it.
struct Served {
    engine: Arc<::engine::InMemoryEngine>,
    router: MultiServiceRouter,
}

impl Served {
    fn new() -> Self {
        let engine = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { engine, router }
    }

    /// Seed a channel the way the control plane's create does.
    fn register(&self, channel: Channel) {
        service_state(&*self.engine)
            .expect("the shared engine holds this service's state")
            .lock()
            .register_channel(channel);
    }

    /// One `PutAuditEvents` call, as `(HTTP status, body)`.
    async fn put(
        &self,
        channel: &str,
        external_id: Option<&str>,
        events: &[(&str, &str)],
    ) -> (u16, ::serde_json::Value) {
        let mut uri = format!("/PutAuditEvents?channelArn={channel}");
        if let Some(external_id) = external_id {
            uri.push_str("&externalId=");
            uri.push_str(external_id);
        }
        let body = ::serde_json::json!({
            "auditEvents": events
                .iter()
                .map(|(id, data)| ::serde_json::json!({ "id": id, "eventData": data }))
                .collect::<Vec<_>>(),
        });
        let request = ::http::Request::builder()
            .method("POST")
            .uri(uri)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential={ACCESS_KEY_ID}/20260101/{REGION}/cloudtrail-data/aws4_request, \
                     SignedHeaders=host, Signature=0"
                ),
            )
            .header("content-type", "application/json")
            .body(::bytes::Bytes::from(
                ::serde_json::to_vec(&body).expect("serialize the request body"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body =
            ::serde_json::from_slice(response.body()).unwrap_or(::serde_json::Value::Null);
        (status, body)
    }

    /// The event id the channel assigned to the OLDEST retained entry carrying
    /// `source_id`, read straight off the ingest log.
    fn oldest_event_id_for(&self, channel: &str, source_id: &str) -> Option<String> {
        let reference = super::parse_channel_ref(channel).expect("a channel reference");
        service_state(&*self.engine)
            .expect("the shared engine holds this service's state")
            .lock()
            .channel(&reference)
            .and_then(|c| {
                c.events()
                    .find(|e| e.source_id == source_id)
                    .map(|e| e.event_id.clone())
            })
    }
}

/// The wire error code restJson1 carries in `__type` (empty on a success).
fn error_code(body: &::serde_json::Value) -> String {
    body.get("__type")
        .and_then(::serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The `eventID` the response reports for `source_id`, if any.
fn assigned_event_id(body: &::serde_json::Value, source_id: &str) -> Option<String> {
    body.get("successful")?
        .as_array()?
        .iter()
        .find(|entry| entry.get("id").and_then(::serde_json::Value::as_str) == Some(source_id))
        .and_then(|entry| entry.get("eventID").and_then(::serde_json::Value::as_str))
        .map(ToString::to_string)
}

/// One case of the policy-seam table: the policy the control plane writes through the
/// seam, the `externalId` the next ingest then carries, and the answer it earns.
struct Row<'a> {
    case: &'a str,
    policy: Option<&'a str>,
    external_id: Option<&'a str>,
    status: u16,
    code: &'a str,
}

/// A channel's `externalId` requirement comes from the resource policy the control plane
/// carries in through [`super::set_channel_resource_policy`], and from nowhere else: what
/// that seam last wrote is what the next ingest is held to, whether it attached a policy
/// stating a requirement, replaced it, or detached it again.
#[tokio::test]
async fn the_policy_seam_decides_the_external_id_an_ingest_is_held_to() {
    let served = Served::new();
    let arn = channel_arn("3d4e5f60-7182-93a4-b5c6-d7e8f9012345");
    served.register(Channel::from_arn(&arn, "Custom").expect("a channel ARN"));

    // The resource policy AWS documents for a custom integration, conditional on an
    // external id — the document the control plane's policy write carries.
    let requiring = Channel::from_arn(&arn, "Custom")
        .expect("a channel ARN")
        .requiring_external_id("seam-external-id")
        .resource_policy
        .expect("the policy builder attaches a document");
    let requiring_other = Channel::from_arn(&arn, "Custom")
        .expect("a channel ARN")
        .requiring_external_id("rotated-external-id")
        .resource_policy
        .expect("the policy builder attaches a document");

    let rows: Vec<Row<'_>> = vec![
        Row {
            case: "no policy attached, none sent",
            policy: None,
            external_id: None,
            status: 200,
            code: "",
        },
        Row {
            case: "no policy attached, one sent anyway",
            policy: None,
            external_id: Some("ignored-value"),
            status: 200,
            code: "",
        },
        Row {
            case: "policy stating a requirement, matching",
            policy: Some(requiring.as_str()),
            external_id: Some("seam-external-id"),
            status: 200,
            code: "",
        },
        Row {
            case: "policy stating a requirement, absent",
            policy: Some(requiring.as_str()),
            external_id: None,
            status: 400,
            code: "ChannelInsufficientPermission",
        },
        Row {
            case: "policy stating a requirement, different",
            policy: Some(requiring.as_str()),
            external_id: Some("some-other-value"),
            status: 400,
            code: "ChannelInsufficientPermission",
        },
        Row {
            case: "policy replaced, the value it now states",
            policy: Some(requiring_other.as_str()),
            external_id: Some("rotated-external-id"),
            status: 200,
            code: "",
        },
        Row {
            case: "policy replaced, the value it used to state",
            policy: Some(requiring_other.as_str()),
            external_id: Some("seam-external-id"),
            status: 400,
            code: "ChannelInsufficientPermission",
        },
        Row {
            case: "policy detached again, none sent",
            policy: None,
            external_id: None,
            status: 200,
            code: "",
        },
    ];

    for (
        index,
        Row {
            case,
            policy,
            external_id,
            status,
            code,
        },
    ) in rows.iter().enumerate()
    {
        assert_eq!(
            set_channel_resource_policy(&*served.engine, &arn, *policy),
            Some(true),
            "case {case:?}: the seam must write the policy of a registered channel"
        );
        // A distinct event id per row, so no row is answered for another row's event.
        let source_id = format!("evt-{index}");
        let (actual_status, body) = served
            .put(&arn, *external_id, &[(source_id.as_str(), AUDIT_EVENT)])
            .await;
        assert_eq!(
            actual_status, *status,
            "case {case:?}: expected HTTP {status}, got {actual_status:?} with body {body}"
        );
        let actual_code = error_code(&body);
        assert_eq!(
            actual_code, *code,
            "case {case:?}: expected error code {code:?}, got {actual_code:?}"
        );
    }

    // The same seam answers about a channel it does not hold, and about an ARN that names
    // no channel at all, rather than reporting a write it did not make.
    let unregistered = channel_arn("4e5f6071-8293-a4b5-c6d7-e8f901234567");
    assert_eq!(
        set_channel_resource_policy(&*served.engine, &unregistered, Some(requiring.as_str())),
        Some(false),
        "case \"an unregistered channel\": expected Some(false), got a different verdict"
    );
    let not_a_channel = ::engine::emulator_arn("cloudtrail", REGION, "trail/not-a-channel");
    assert_eq!(
        set_channel_resource_policy(&*served.engine, &not_a_channel, Some(requiring.as_str())),
        None,
        "case \"an ARN that names no channel\": expected None, got a different verdict"
    );
}

/// Every fact this registry reports about an assigned event id is the NEWEST one: the
/// control-plane reader answers the event id of the most recent accepted event, even when
/// older retained entries carry the same `AuditEvent$id`.
#[tokio::test]
async fn the_channel_reports_the_newest_event_id_it_assigned() {
    let served = Served::new();
    let arn = channel_arn("5f607182-93a4-b5c6-d7e8-f90123456789");
    served.register(Channel::from_arn(&arn, "Custom").expect("a channel ARN"));

    // One `AuditEvent$id` re-used across calls — accepted, since a repeated id fails only
    // within ONE request — so the oldest retained entry carrying it and the newest one
    // carry different assigned event ids.
    let source_id = "evt-reused";
    let mut assigned: Vec<String> = Vec::new();
    for call in 1..=3_usize {
        let (status, body) = served.put(&arn, None, &[(source_id, AUDIT_EVENT)]).await;
        assert_eq!(
            status, 200,
            "case \"call {call}\": expected HTTP 200, got {status:?} with body {body}"
        );
        let event_id = assigned_event_id(&body, source_id)
            .unwrap_or_else(|| panic!("case \"call {call}\": the response assigned no eventID"));
        assigned.push(event_id.clone());

        let reported = channel_ingestion(&*served.engine, &arn)
            .unwrap_or_else(|| panic!("case \"call {call}\": the channel reported no ingestion"));
        assert_eq!(
            reported.latest_success_event_id.as_deref(),
            Some(event_id.as_str()),
            "case \"call {call}\": expected the event id this call assigned, got {:?}",
            reported.latest_success_event_id
        );
        assert_eq!(
            reported.latest_attempt_event_id.as_deref(),
            Some(event_id.as_str()),
            "case \"call {call}\": expected the event id this call assigned, got {:?}",
            reported.latest_attempt_event_id
        );
        assert_eq!(
            reported.latest_error_code, None,
            "case \"call {call}\": an accepted ingest leaves no error code, got {:?}",
            reported.latest_error_code
        );
    }

    // Each call minted its own event id, so reading from the OLDEST retained entry would
    // answer a different id from the one this registry reports.
    let oldest = served.oldest_event_id_for(&arn, source_id);
    assert_eq!(
        oldest.as_deref(),
        assigned.first().map(String::as_str),
        "case \"the oldest retained entry\": expected the first call's event id, got {oldest:?}"
    );
    assert_ne!(
        oldest.as_deref(),
        assigned.last().map(String::as_str),
        "case \"the oldest retained entry\": it must differ from the reported newest id, \
         got {oldest:?}"
    );

    // And a refused attempt on the same channel is reported beside the accepted one,
    // through the same reader: the newest accepted event id stays readable, while the
    // newest ATTEMPT is the refusal and carries no event id of its own.
    let (status, body) = served
        .put(&arn, None, &[("evt-refused", "not an audit event")])
        .await;
    assert_eq!(
        status, 200,
        "case \"a refused attempt\": expected HTTP 200, got {status:?} with body {body}"
    );
    let reported = channel_ingestion(&*served.engine, &arn)
        .expect("case \"a refused attempt\": the channel reported no ingestion");
    assert_eq!(
        reported.latest_success_event_id.as_deref(),
        assigned.last().map(String::as_str),
        "case \"a refused attempt\": the newest accepted event id must stay reported, got {:?}",
        reported.latest_success_event_id
    );
    assert_eq!(
        reported.latest_attempt_event_id, None,
        "case \"a refused attempt\": a refusal is assigned no event id, got {:?}",
        reported.latest_attempt_event_id
    );
    assert_eq!(
        reported.latest_error_code.as_deref(),
        Some("InvalidData"),
        "case \"a refused attempt\": expected the per-event error code the response reported, \
         got {:?}",
        reported.latest_error_code
    );
}
