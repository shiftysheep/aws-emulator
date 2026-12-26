// SPDX-License-Identifier: CC0-1.0

//! The ONE construction of the in-process Amazon Chime SDK Meetings client an emulated
//! service reaches a MEETING through, and the ONE question of whether that service still
//! holds the meeting a caller-supplied ARN names — the sibling of
//! [`crate::kinesis_video_client`] and [`crate::s3_client`] for the account's meetings.
//!
//! A service POINTED at a meeting — the Chime SDK meeting a media capture pipeline records
//! today — reaches that control plane the way any emulated service reaches another: the AWS
//! SDK driven over the emulator's own in-process transport, through the operation callback
//! ([`smithy_server_runtime::OperationContext::callback`]). The transport is what makes the
//! hop in-process: no socket is opened, no name is resolved, and nothing outside this process
//! is reachable from it. The endpoint URL below is addressing for that transport, not a host
//! this process connects to, and it is built from the Region alone — no part of a caller's
//! request is a destination.

use smithy_server_runtime::EmbeddedEmulator;

/// The `endpointPrefix` the Chime SDK Meetings endpoint is addressed by, which is what routes
/// the hop below to that member of the family rather than to one of its five siblings — all
/// six share the `chime` SigV4 signing name. Source:
/// `smithy_query(query="service_info")` on that member's model, `awsService.endpointPrefix`.
const MEETINGS_ENDPOINT_PREFIX: &str = "meetings-chime";

/// The Chime SDK Meetings client a service resolves a meeting through, addressed to `region`.
///
/// The transport is in-process, so there is nothing to retry, time out or watch for a stalled
/// stream — each of those would need a sleep implementation this client is not given — and the
/// credentials the callback hands over are used directly rather than cached. Those credentials
/// are the emulator's own: the caller's `Authorization` header is never forwarded.
#[must_use]
pub fn chime_sdk_meetings_client(
    callback: &EmbeddedEmulator,
    region: &str,
) -> ::aws_sdk_chimesdkmeetings::Client {
    let config = ::aws_sdk_chimesdkmeetings::Config::builder()
        .behavior_version(::aws_sdk_chimesdkmeetings::config::BehaviorVersion::latest())
        .http_client(callback.http_client())
        .credentials_provider(callback.aws_credentials_provider())
        .region(::aws_sdk_chimesdkmeetings::config::Region::new(
            region.to_string(),
        ))
        .endpoint_url(format!(
            "https://{MEETINGS_ENDPOINT_PREFIX}.{region}.amazonaws.com"
        ))
        .retry_config(::aws_sdk_chimesdkmeetings::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_chimesdkmeetings::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_chimesdkmeetings::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_chimesdkmeetings::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_chimesdkmeetings::Client::from_conf(config)
}

/// Whether Chime SDK Meetings ANSWERED that it holds no meeting under the identifier
/// `meeting_id`, read in `region`.
///
/// A service POINTED at a meeting it is to capture media from has to resolve that meeting
/// where Chime SDK Meetings holds it before it starts anything, or it reports a live capture
/// bound to a meeting that no longer exists. The question is put with `GetMeeting`, whose own
/// `NotFoundException` is that service saying the meeting is not there.
///
/// `false` — establish nothing — for every answer that is NOT that one: an emulator assembled
/// with no Chime SDK Meetings to ask, and an answer that could not be read. A refusal has to be
/// grounded in what the owning service said, which is the rule every cross-service
/// pre-condition in this tree follows (`services/common/src/network.rs` states which resolution
/// is which).
///
/// The hop is the in-process callback into this same emulator ([`chime_sdk_meetings_client`]),
/// so nothing here opens a socket or leaves the process. Call it with NO state guard held — it
/// awaits.
pub async fn meeting_is_absent(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    meeting_id: &str,
) -> bool {
    match chime_sdk_meetings_client(ctx.callback(), region)
        .get_meeting()
        .meeting_id(meeting_id)
        .send()
        .await
    {
        Ok(_) => false,
        Err(error)
            if error.as_service_error().is_some_and(
                ::aws_sdk_chimesdkmeetings::operation::get_meeting::GetMeetingError
                    ::is_not_found_exception,
            ) =>
        {
            true
        }
        Err(error) => {
            // Not Chime SDK Meetings reporting what it holds, so this establishes nothing about
            // the meeting — and it is worth a warning, because an emulator with no Chime SDK
            // Meetings mounted to ask is one where the pre-condition cannot be decided. The
            // caller's own value is rendered in its escaped `Debug` form, so an identifier
            // carrying a newline cannot forge a log line.
            ::tracing::warn!(
                meeting_id = ?meeting_id,
                detail = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the meeting a request names could not be resolved in this emulator's Chime SDK \
                 Meetings"
            );
            false
        }
    }
}
