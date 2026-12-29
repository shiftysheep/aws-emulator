// SPDX-License-Identifier: CC0-1.0

//! Every verdict a channel reference takes comes from the ONE shared ARN parse, driven
//! through the served operation.
//!
//! [`super::parse_channel_arn`] is the one place this crate decides whether a value names
//! a channel, and three readers ask it: the registry seam that makes a channel ingestible
//! ([`Channel::from_arn`]), the authorization gate in front of `PutAuditEvents` — which
//! reads the account a reference names — and the handler that resolves the reference
//! against the registry. The rule asserted here is that ONE reading answers all three: a
//! value whose Region field the shared Region-label grammar admits and whose partition is
//! the one this emulator mints ARNs in is a channel ARN for every reader, and a value
//! outside either is a channel ARN for none — so which layer answers a call, and under
//! which modelled error, follows from that single verdict.
//!
//! The Region label is read off the fields that one parse produced
//! (`::service_common::arn::region_label`), and the partition this emulator serves is read
//! once ([`super::emulator_partition`]), so reading a reference costs the one parse the
//! function's doc states and nothing more. Each row therefore also pins the equivalence
//! that rests on: the label read off the parse in hand is the verdict the shared module's
//! own composition (`::service_common::arn::region_of`, which takes a parse of its own)
//! gives.

use std::sync::Arc;

use super::{Channel, service_state};
use crate::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region this emulator's own account mints channel ARNs in.
const REGION: &str = "us-east-1";

/// The access key id a case signs with: a key neither STS nor IAM holds a record for,
/// which is the position the account's own published credential is in.
const ACCESS_KEY_ID: &str = "AKIAEMULATORTEST";

/// One complete `eventData` payload carrying the content CloudTrail's open audit event
/// schema requires: `version`, `userIdentity` with its `type` and `principalId`,
/// `eventSource`, `eventTime` and `UID`.
const AUDIT_EVENT: &str = r#"{"version":"1.0.0","userIdentity":{"type":"CustomUser","principalId":"principal-1"},"eventSource":"custom.app","eventName":"Login","eventTime":"2026-01-01T00:00:00Z","UID":"8d1f8c6e-0b1a-4f3c-9a2d-5e6f70819203"}"#;

/// The channel id every row addresses, in the canonical hyphenated form the CloudTrail
/// control plane mints a channel id in, so nothing but the partition and the Region field
/// differs between the rows.
const CHANNEL_ID: &str = "7c8d9e0f-1a2b-4c3d-8e4f-5a6b7c8d9e0f";

/// An account this emulator does not serve, for the spelling the authorization gate in
/// front of the operation answers: a channel of another account is reachable from no
/// identity-based document of this one.
const FOREIGN_ACCOUNT: &str = "111122223333";

/// One row's reference: a channel ARN over the partition, Region and account the row
/// states, built from the crate's own vendor and resource-prefix constants.
fn arn_of(partition: &str, region: &str, account: &str) -> String {
    format!(
        "arn:{partition}:{}:{region}:{account}:{}{CHANNEL_ID}",
        super::CHANNEL_ARN_VENDOR,
        super::CHANNEL_RESOURCE_PREFIX
    )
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

    /// One `PutAuditEvents` call naming `channel`, as `(HTTP status, body)`.
    async fn put(&self, channel: &str) -> (u16, ::serde_json::Value) {
        let body = ::serde_json::json!({
            "auditEvents": [{ "id": "evt-1", "eventData": AUDIT_EVENT }],
        });
        let request = ::http::Request::builder()
            .method("POST")
            .uri(format!("/PutAuditEvents?channelArn={channel}"))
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
        let body = ::serde_json::from_slice(response.body()).unwrap_or(::serde_json::Value::Null);
        (status, body)
    }
}

/// The wire error code restJson1 carries in `__type`, empty on a success.
fn error_code(body: &::serde_json::Value) -> &str {
    body.get("__type")
        .and_then(::serde_json::Value::as_str)
        .unwrap_or_default()
}

/// How many `successful` pairs a reply reports.
fn successful_count(body: &::serde_json::Value) -> usize {
    body.get("successful")
        .and_then(::serde_json::Value::as_array)
        .map_or(0, Vec::len)
}

/// One case: a channel reference's partition and Region field, and whether the one shared
/// parse admits it as a channel ARN at all.
struct Row {
    case: &'static str,
    partition: &'static str,
    region: String,
    /// Whether the shared reading admits it: its partition is the one every ARN this
    /// emulator mints carries, and its Region field is a Region LABEL.
    admitted: bool,
}

/// RULE: a channel reference is a channel ARN exactly when the one shared ARN parse reads
/// its partition as the one this emulator mints ARNs in and its Region field as a Region
/// label, and that single verdict answers every reader of a reference — the registry seam,
/// the authorization gate in front of the operation and the handler.
///
/// The rows differ along what the rule generalises over: the Region field (the served
/// Region, another Region of the same partition, a label exactly as long as the shared
/// parse admits, one character past that bound, an empty field, an upper-case field, and a
/// field carrying a character the label grammar excludes) and the partition (the served
/// one, two partitions AWS publishes beside it, and the served one spelled in upper case).
#[tokio::test]
async fn one_arn_parse_decides_every_reader_of_a_channel_reference() {
    // The longest label the shared parse admits is its own figure
    // (`::service_common::arn::MAX_REGION_LENGTH`, the bound every model's ARN pattern
    // states for the field), read from it rather than restated here, so one row sits
    // exactly at the bound and one exactly past it.
    let at_bound = format!(
        "eu-west-{}",
        "9".repeat(::service_common::arn::MAX_REGION_LENGTH - "eu-west-".len())
    );
    let past_bound = format!("{at_bound}0");

    let rows = vec![
        Row {
            case: "the Region this emulator mints channels in",
            partition: "aws",
            region: REGION.to_string(),
            admitted: true,
        },
        Row {
            case: "another Region of the served partition",
            partition: "aws",
            region: "ap-southeast-2".to_string(),
            admitted: true,
        },
        Row {
            case: "a Region label exactly as long as the shared parse admits",
            partition: "aws",
            region: at_bound.clone(),
            admitted: true,
        },
        Row {
            case: "a Region label one character past that bound",
            partition: "aws",
            region: past_bound,
            admitted: false,
        },
        Row {
            case: "an empty Region field",
            partition: "aws",
            region: String::new(),
            admitted: false,
        },
        Row {
            case: "a Region field in upper case",
            partition: "aws",
            region: "US-EAST-1".to_string(),
            admitted: false,
        },
        Row {
            case: "a Region field carrying a character the label grammar excludes",
            partition: "aws",
            region: "us_east_1".to_string(),
            admitted: false,
        },
        Row {
            case: "the China partition",
            partition: "aws-cn",
            region: "cn-north-1".to_string(),
            admitted: false,
        },
        Row {
            case: "the GovCloud partition",
            partition: "aws-us-gov",
            region: "us-gov-west-1".to_string(),
            admitted: false,
        },
        Row {
            case: "the served partition spelled in upper case",
            partition: "AWS",
            region: REGION.to_string(),
            admitted: false,
        },
    ];

    let served = Served::new();
    for row in &rows {
        let case = row.case;
        let own = arn_of(row.partition, &row.region, ::engine::emulator_account_id());
        let foreign = arn_of(row.partition, &row.region, FOREIGN_ACCOUNT);

        // The Region label read off the fields the one parse produced is the verdict the
        // shared module's own composition gives, which is what lets this reader take it
        // from the parse it already holds instead of splitting the value again.
        let off_the_parse = ::service_common::arn::parse_of(&own, super::CHANNEL_ARN_VENDOR)
            .and_then(|arn| ::service_common::arn::region_label(arn.region));
        let composed = ::service_common::arn::region_of(&own, super::CHANNEL_ARN_VENDOR);
        assert_eq!(
            off_the_parse, composed,
            "case {case:?}: the label off the parse in hand is {off_the_parse:?}, the \
             shared composition says {composed:?}"
        );

        // The registry seam: a reference this reading does not admit names no channel to
        // register at all.
        let registration = Channel::from_arn(&own, "Custom");
        assert_eq!(
            registration.is_some(),
            row.admitted,
            "case {case:?}: expected the registry seam to read {own:?} as a channel ARN: \
             {}, got {:?}",
            row.admitted,
            registration.is_some()
        );
        if let Some(channel) = registration {
            served.register(channel);
        }

        // The handler: a reference the reading admits resolves to that registration and is
        // ingested; one it does not is the modelled refusal for a value naming no channel.
        let (status, body) = served.put(&own).await;
        let (expected_status, expected_code) = if row.admitted {
            (200, "")
        } else {
            (400, "InvalidChannelARN")
        };
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected HTTP {expected_status} for {own:?}, got {status} with \
             body {body}"
        );
        assert_eq!(
            error_code(&body),
            expected_code,
            "case {case:?}: expected error code {expected_code:?} for {own:?}, got body \
             {body}"
        );
        if row.admitted {
            assert_eq!(
                successful_count(&body),
                1,
                "case {case:?}: expected one ingested event for {own:?}, got body {body}"
            );
        }

        // The authorization gate: the SAME spelling in another account is refused on the
        // account that one reading read out of it, and a value the reading does not admit
        // names no account, so the service's own refusal answers it instead.
        let (status, body) = served.put(&foreign).await;
        let (expected_status, expected_code) = if row.admitted {
            (403, "AccessDeniedException")
        } else {
            (400, "InvalidChannelARN")
        };
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected HTTP {expected_status} for {foreign:?}, got {status} \
             with body {body}"
        );
        assert_eq!(
            error_code(&body),
            expected_code,
            "case {case:?}: expected error code {expected_code:?} for {foreign:?}, got body \
             {body}"
        );
    }
}
