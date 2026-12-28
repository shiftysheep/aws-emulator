// SPDX-License-Identifier: CC0-1.0

//! The control-plane seams of this registry, driven through the served operation.
//!
//! [`super::register_channel`] is the ONE seam that makes a channel ingestible at all,
//! [`super::set_channel_resource_policy`] the ONE seam that carries a channel's
//! resource policy — and therefore its `externalId` requirement — into this registry, and
//! [`super::channel_ingestion`] is the ONE reader the control plane reports this data
//! plane's ingestion facts through, which answers the channel's MOST RECENT accepted
//! event. Each is exercised here against `PutAuditEvents` as a client reaches it, so the
//! seam this module documents is the seam a request actually goes through.
//!
//! The policy a channel carries is a document about ONE IAM action, and both sides of an
//! ingest read that action off the single name this crate holds for the operation
//! ([`super::ingest_action`]) — the gate in front of the operation and the channel's own
//! `externalId` decision — which is what the last case below drives through that same
//! served operation.

use std::sync::Arc;

use super::{
    channel_ingestion, parse_channel_arn, register_channel, service_state,
    set_channel_resource_policy, Channel,
};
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

    /// The registration this registry holds for `arn`, if any.
    fn registration(&self, arn: &str) -> Option<Channel> {
        let reference = super::parse_channel_ref(arn)?;
        service_state(&*self.engine)
            .expect("the shared engine holds this service's state")
            .lock()
            .channel(&reference)
            .cloned()
    }

    /// How many channels this registry holds at all, whatever ARN each is keyed by.
    fn registration_count(&self) -> usize {
        service_state(&*self.engine)
            .expect("the shared engine holds this service's state")
            .lock()
            .channels
            .len()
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

/// One case of the registration-seam table: the `channelArn` value the control plane's
/// create hands the seam, whether that value names a channel at all, and what the very
/// next ingest onto it is answered with.
struct RegistrationRow<'a> {
    case: &'a str,
    arn: String,
    registers: bool,
    /// `(HTTP status, wire error code)` the served `PutAuditEvents` answers, or `None` for
    /// a value `PutAuditEvents$channelArn`'s own `@pattern ^arn:.*$` refuses at the
    /// boundary before any handler runs.
    ingest: Option<(u16, &'a str)>,
}

/// The event source the control plane's create carries for a custom integration.
const SEAM_SOURCE: &str = "Custom";

/// Whether a value is a channel ARN is decided by ONE parse, and the registration
/// [`super::register_channel`] writes is built from exactly what that parse read: the seam
/// registers a channel for every channel ARN and for nothing else, each registration
/// carries the channel id and owner account of its own ARN, and the channel it registered
/// ingests the way one built from the ARN STRING does — the two entry points into a
/// registration answer the same.
#[tokio::test]
async fn the_registration_seam_registers_what_its_one_parse_read() {
    let served = Served::new();
    let minted = channel_arn("60718293-a4b5-c6d7-e8f9-012345678901");
    let fields = parse_channel_arn(&minted).expect("the control plane mints a channel ARN");
    // A partition other than the one this emulator serves, chosen against that same parse
    // rather than written here as the one this emulator happens to serve.
    let other_partition = if fields.partition == "aws" {
        "aws-cn"
    } else {
        "aws"
    };
    let field_by_field = |partition: &str, vendor: &str, account: &str, resource: &str| {
        format!(
            "arn:{partition}:{vendor}:{}:{account}:{resource}",
            fields.region
        )
    };

    let rows: Vec<RegistrationRow<'_>> = vec![
        RegistrationRow {
            case: "the ARN the control plane mints",
            arn: minted.clone(),
            registers: true,
            ingest: Some((200, "")),
        },
        RegistrationRow {
            case: "another Region of the same partition",
            arn: ::engine::emulator_arn(
                "cloudtrail",
                "eu-west-1",
                "channel/718293a4-b5c6-d7e8-f901-234567890123",
            ),
            registers: true,
            ingest: Some((200, "")),
        },
        RegistrationRow {
            case: "another CloudTrail resource type",
            arn: ::engine::emulator_arn(
                "cloudtrail",
                REGION,
                "trail/8293a4b5-c6d7-e8f9-0123-456789012345",
            ),
            registers: false,
            ingest: Some((400, "InvalidChannelARN")),
        },
        RegistrationRow {
            case: "another service's ARN carrying a channel resource",
            arn: ::engine::emulator_arn(
                "s3",
                REGION,
                "channel/93a4b5c6-d7e8-f901-2345-678901234567",
            ),
            registers: false,
            ingest: Some((400, "InvalidChannelARN")),
        },
        RegistrationRow {
            case: "a channel id the control plane never writes",
            arn: ::engine::emulator_arn("cloudtrail", REGION, "channel/not-a-channel-id"),
            registers: false,
            ingest: Some((400, "InvalidChannelARN")),
        },
        RegistrationRow {
            case: "a non-canonical spelling of a channel id",
            arn: ::engine::emulator_arn(
                "cloudtrail",
                REGION,
                "channel/A4B5C6D7-E8F9-0123-4567-890123456789",
            ),
            registers: false,
            ingest: Some((400, "InvalidChannelARN")),
        },
        RegistrationRow {
            case: "no channel id at all",
            arn: ::engine::emulator_arn("cloudtrail", REGION, "channel/"),
            registers: false,
            ingest: Some((400, "InvalidChannelARN")),
        },
        RegistrationRow {
            case: "an account field that is not an account id",
            arn: field_by_field(
                &fields.partition,
                "cloudtrail",
                "12345",
                "channel/b5c6d7e8-f901-2345-6789-012345678901",
            ),
            registers: false,
            ingest: Some((400, "InvalidChannelARN")),
        },
        RegistrationRow {
            case: "a partition this emulator does not serve",
            arn: field_by_field(
                other_partition,
                "cloudtrail",
                &fields.account_id,
                "channel/c6d7e8f9-0123-4567-8901-234567890123",
            ),
            registers: false,
            ingest: Some((400, "InvalidChannelARN")),
        },
        RegistrationRow {
            case: "the bare channel id rather than an ARN",
            arn: "d7e8f901-2345-6789-0123-456789012345".to_string(),
            registers: false,
            ingest: None,
        },
        RegistrationRow {
            case: "an empty value",
            arn: String::new(),
            registers: false,
            ingest: None,
        },
    ];

    let mut expected_registrations = 0_usize;
    for (index, row) in rows.iter().enumerate() {
        let registered = register_channel(&*served.engine, &row.arn, SEAM_SOURCE);
        assert_eq!(
            registered, row.registers,
            "case {:?}: expected the seam to answer {}, got {registered}",
            row.case, row.registers
        );
        if row.registers {
            expected_registrations += 1;
        }
        let held_count = served.registration_count();
        assert_eq!(
            held_count, expected_registrations,
            "case {:?}: expected {expected_registrations} registered channel(s), got {held_count}",
            row.case
        );

        if row.registers {
            let held = served
                .registration(&row.arn)
                .unwrap_or_else(|| panic!("case {:?}: the registry holds no channel", row.case));
            let built = Channel::from_arn(&row.arn, SEAM_SOURCE)
                .unwrap_or_else(|| panic!("case {:?}: the ARN parses as a channel", row.case));
            assert_eq!(
                (
                    held.arn.as_str(),
                    held.channel_id.as_str(),
                    held.owner_account_id.as_str(),
                    held.source.as_str(),
                    held.resource_policy.as_deref(),
                ),
                (
                    built.arn.as_str(),
                    built.channel_id.as_str(),
                    built.owner_account_id.as_str(),
                    built.source.as_str(),
                    built.resource_policy.as_deref(),
                ),
                "case {:?}: the seam's registration must be the one built from the ARN string, \
                 got {held:?}",
                row.case
            );
        }

        let Some((status, code)) = row.ingest else {
            continue;
        };
        // A distinct event id per row, so no row is answered for another row's event.
        let source_id = format!("evt-{index}");
        let (actual_status, body) = served
            .put(&row.arn, None, &[(source_id.as_str(), AUDIT_EVENT)])
            .await;
        assert_eq!(
            actual_status, status,
            "case {:?}: expected HTTP {status}, got {actual_status} with body {body}",
            row.case
        );
        let actual_code = error_code(&body);
        assert_eq!(
            actual_code, code,
            "case {:?}: expected error code {code:?}, got {actual_code:?}",
            row.case
        );
        if status == 200 {
            let assigned = assigned_event_id(&body, &source_id);
            assert!(
                assigned.is_some(),
                "case {:?}: the registered channel must ingest the event, got {body}",
                row.case
            );
        }
    }

    // The other entry point into a registration — a channel built from the ARN string and
    // written straight into the registry, as a caller holding only the string does —
    // ingests exactly as the seam's own registration does.
    let seeded = channel_arn("e8f90123-4567-8901-2345-678901234567");
    served.register(Channel::from_arn(&seeded, SEAM_SOURCE).expect("a channel ARN"));
    let (status, body) = served
        .put(&seeded, None, &[("evt-seeded", AUDIT_EVENT)])
        .await;
    assert_eq!(
        status, 200,
        "case \"a channel built from the ARN string\": expected HTTP 200, got {status} with \
         body {body}"
    );
    let assigned = assigned_event_id(&body, "evt-seeded");
    assert!(
        assigned.is_some(),
        "case \"a channel built from the ARN string\": it must ingest the event, got {body}"
    );

    // And the seam is idempotent over it: an ARN this registry already holds keeps its
    // registration AND its ingest log rather than being rebuilt from the ARN again.
    let repeated = register_channel(&*served.engine, &seeded, "AnotherSource");
    assert!(
        repeated,
        "case \"registering a channel the registry already holds\": expected true, got {repeated}"
    );
    let held = served
        .registration(&seeded)
        .expect("case \"registering a channel the registry already holds\": no registration");
    assert_eq!(
        held.source, SEAM_SOURCE,
        "case \"registering a channel the registry already holds\": the first registration \
         stands, got {:?}",
        held.source
    );
    assert_eq!(
        held.retained_event_count(),
        1,
        "case \"registering a channel the registry already holds\": the ingest log survives, \
         got {}",
        held.retained_event_count()
    );
    assert_eq!(
        channel_ingestion(&*served.engine, &seeded).and_then(|facts| facts.latest_success_event_id),
        assigned,
        "case \"registering a channel the registry already holds\": the channel still reports \
         the event it accepted"
    );
}

/// The external id a conditional grant of the table below names.
const POLICY_EXTERNAL_ID: &str = "the-policy-external-id";

/// A channel policy stating `effect` about `action` on `arn` — the shape
/// [`Channel::requiring_external_id`] writes — conditioned on `external_id` when one is
/// given, so a case can vary the ACTION a channel's policy is written about and nothing
/// else.
fn channel_policy(
    arn: &str,
    action: &str,
    effect: &str,
    external_id: Option<&str>,
) -> ::serde_json::Value {
    let mut statement = ::serde_json::json!({
        "Sid": "ChannelPolicy",
        "Effect": effect,
        "Principal": "*",
        "Action": action,
        "Resource": arn,
    });
    if let Some(external_id) = external_id {
        statement["Condition"] = ::serde_json::json!({
            "StringEquals": { super::EXTERNAL_ID_CONDITION_KEY: external_id },
        });
    }
    ::serde_json::json!({ "Version": "2012-10-17", "Statement": [statement] })
}

/// One case of the policy-action table: the action a channel's attached policy states its
/// grant and its deny of, and whether a policy about that action is a policy about the
/// ingest at all.
struct ActionRow<'a> {
    case: &'a str,
    /// A channel of its own, so no case is answered on another case's policy.
    channel_id: &'a str,
    /// The action the row's policy statements name.
    action: String,
    /// Whether that action is the one the ingest is performed under. Both sides read it
    /// off the one name this crate holds for the operation, so a policy naming anything
    /// else states nothing to either of them.
    about_the_ingest: bool,
}

/// Both sides of an ingest read ONE action: the gate in front of the operation and the
/// channel's own `externalId` decision each judge the action this crate builds from the
/// single name it holds for the operation, so a policy written about that action decides
/// BOTH (its deny refuses the call, its conditional grant holds the request's
/// `externalId` to the id it names) and a policy written about any other action decides
/// NEITHER.
#[tokio::test]
async fn one_action_decides_both_the_gate_and_the_channels_external_id() {
    let served = Served::new();
    let action = crate::service::authorization::action_for(
        crate::ops::put_audit_events::OPERATION_NAME,
    );

    // The document the state API's own policy builder writes is a grant of exactly that
    // action, so the rows below write the production document's shape and vary only the
    // action it is about.
    let built_for = channel_arn("f1e2d3c4-b5a6-4978-8a9b-0c1d2e3f4a5b");
    let built = Channel::from_arn(&built_for, SEAM_SOURCE)
        .expect("a channel ARN")
        .requiring_external_id(POLICY_EXTERNAL_ID)
        .resource_policy
        .expect("the policy builder attaches a document");
    let built: ::serde_json::Value =
        ::serde_json::from_str(&built).expect("the builder writes a JSON document");
    assert_eq!(
        built,
        channel_policy(&built_for, &action, "Allow", Some(POLICY_EXTERNAL_ID)),
        "case \"the builder's own document\": expected a grant of {action:?}, got {built}"
    );

    let rows: Vec<ActionRow<'_>> = vec![
        ActionRow {
            case: "the action the ingest is performed under",
            channel_id: "a1b2c3d4-e5f6-4071-8293-a4b5c6d7e8f9",
            action: action.clone(),
            about_the_ingest: true,
        },
        ActionRow {
            case: "every action of this service's namespace",
            channel_id: "b2c3d4e5-f607-4182-93a4-b5c6d7e8f901",
            action: format!("{}:*", crate::service::authorization::ACTION_PREFIX),
            about_the_ingest: true,
        },
        ActionRow {
            case: "this operation's name under the control plane's namespace",
            channel_id: "c3d4e5f6-0718-4293-a4b5-c6d7e8f90123",
            action: format!(
                "cloudtrail:{}",
                crate::ops::put_audit_events::OPERATION_NAME
            ),
            about_the_ingest: false,
        },
        ActionRow {
            case: "another operation name under this service's namespace",
            channel_id: "d4e5f607-1829-43a4-b5c6-d7e8f9012345",
            action: crate::service::authorization::action_for("PutAuditEvent"),
            about_the_ingest: false,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let ActionRow {
            case,
            channel_id,
            action: stated,
            about_the_ingest,
        } = row;
        let arn = channel_arn(channel_id);
        served.register(Channel::from_arn(&arn, SEAM_SOURCE).expect("a channel ARN"));

        // What the GATE in front of the operation reads the policy for: an explicit deny
        // of the action the ingest is performed under refuses the call outright, and a
        // deny of any other action leaves the call to the service.
        let denying = channel_policy(&arn, stated, "Deny", None).to_string();
        assert_eq!(
            set_channel_resource_policy(&*served.engine, &arn, Some(denying.as_str())),
            Some(true),
            "case {case:?}: the seam must write the policy of a registered channel"
        );
        let denied_source = format!("evt-deny-{index}");
        let (status, body) = served
            .put(&arn, None, &[(denied_source.as_str(), AUDIT_EVENT)])
            .await;
        let (expected_status, expected_code) = if *about_the_ingest {
            (403, "AccessDeniedException")
        } else {
            (200, "")
        };
        assert_eq!(
            status, expected_status,
            "case {case:?} denying {stated:?}: expected HTTP {expected_status}, got {status} \
             with body {body}"
        );
        let actual_code = error_code(&body);
        assert_eq!(
            actual_code, expected_code,
            "case {case:?} denying {stated:?}: expected error code {expected_code:?}, got \
             {actual_code:?}"
        );

        // What the CHANNEL's own decision reads the same policy for: a grant of that same
        // action, conditioned on an external id, holds the request's `externalId` to the
        // id it names — and a grant of any other action asks nothing of it.
        let granting =
            channel_policy(&arn, stated, "Allow", Some(POLICY_EXTERNAL_ID)).to_string();
        assert_eq!(
            set_channel_resource_policy(&*served.engine, &arn, Some(granting.as_str())),
            Some(true),
            "case {case:?}: the seam must write the policy of a registered channel"
        );
        // (what the request carries for the external id, whether the grant's condition
        // admits it)
        let supplied: [(Option<&str>, bool); 3] = [
            (Some(POLICY_EXTERNAL_ID), true),
            (Some("another-external-id"), false),
            (None, false),
        ];
        for (carried, admitted) in supplied {
            let source_id = format!("evt-grant-{index}-{}", carried.unwrap_or("none"));
            let (status, body) = served
                .put(&arn, carried, &[(source_id.as_str(), AUDIT_EVENT)])
                .await;
            let (expected_status, expected_code) = if admitted || !*about_the_ingest {
                (200, "")
            } else {
                (400, "ChannelInsufficientPermission")
            };
            assert_eq!(
                status, expected_status,
                "case {case:?} granting {stated:?} to {carried:?}: expected HTTP \
                 {expected_status}, got {status} with body {body}"
            );
            let actual_code = error_code(&body);
            assert_eq!(
                actual_code, expected_code,
                "case {case:?} granting {stated:?} to {carried:?}: expected error code \
                 {expected_code:?}, got {actual_code:?}"
            );
            if expected_status == 200 {
                let assigned = assigned_event_id(&body, &source_id);
                assert!(
                    assigned.is_some(),
                    "case {case:?} granting {stated:?} to {carried:?}: the admitted ingest \
                     must be accepted, got {body}"
                );
            }
        }
    }
}
