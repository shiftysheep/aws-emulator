// SPDX-License-Identifier: CC0-1.0

//! The ONE construction of the in-process Kinesis client an emulated service reaches a data
//! stream through, so no two services configure that hop differently.
//!
//! A service that DELIVERS to a stream — the AWS IoT rules engine's `kinesis` topic-rule
//! action today — or that RESOLVES one a caller named against the streams Kinesis itself
//! holds — Aurora DSQL's CDC stream target today — reaches Kinesis the way any emulated
//! service reaches another: the AWS SDK driven over the emulator's own in-process transport,
//! through the operation callback
//! ([`smithy_server_runtime::OperationContext::callback`]). The transport is what makes the
//! hop in-process: no socket is opened, no name is resolved, and nothing outside this
//! process is reachable from it. The endpoint URL below is addressing for that transport, not
//! a host this process connects to, and it is built from the Region alone — no part of a
//! caller's request is a destination.
//!
//! The copies that predate this module — the `callback_client!` macro in
//! `service-com-amazonaws-eventbridge-awsevents`'s `ops::put_events`, which builds this and
//! four sibling clients the same way, and the clients in
//! `service-com-amazonaws-lambda-awsgirapiservice`'s `state::event_source_poller` and
//! `service-com-amazonaws-cloudwatchlogs-logs-20140328`'s `state::subscription_delivery` —
//! are to be MIGRATED onto it, each in the change that owns its service. Nothing new should
//! build the client by hand.

/// The ARN vendor a data stream's ARN carries, which is also the service namespace this client
/// addresses — read to resolve a stream in the Region its own ARN names ([`stream_is_absent`]).
const KINESIS_VENDOR: &str = "kinesis";

/// The Kinesis client a service reaches a data stream through, addressed to `region`.
///
/// The transport is in-process, so there is nothing to retry, time out or watch for a stalled
/// stream — each of those would need a sleep implementation this client is not given — and
/// the credentials the callback hands over are used directly rather than cached. Those
/// credentials are the emulator's own: the caller's `Authorization` header is never forwarded.
#[must_use]
pub fn kinesis_client(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> ::aws_sdk_kinesis::Client {
    let config = ::aws_sdk_kinesis::Config::builder()
        .behavior_version(::aws_sdk_kinesis::config::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(::aws_sdk_kinesis::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://kinesis.{region}.amazonaws.com"))
        .retry_config(::aws_sdk_kinesis::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_kinesis::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_kinesis::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_kinesis::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_kinesis::Client::from_conf(config)
}

/// Whether Amazon Kinesis ANSWERED that `region` holds no data stream under the ARN
/// `stream_arn`.
///
/// A service POINTED at a data stream — one it will deliver records to, or one a caller named
/// as a destination — has to resolve that stream where Kinesis holds it before it stores
/// anything that depends on it, or it reports a destination no record can ever reach. The
/// question is put with `DescribeStreamSummary`, whose own `ResourceNotFoundException` is that
/// service saying the stream is not there.
///
/// `false` — establish nothing — for every answer that is NOT that one: an emulator assembled
/// with no Kinesis to ask, and an answer that could not be read. A refusal has to be grounded
/// in what the owning service said, which is the rule every cross-service pre-condition in this
/// tree follows (`services/common/src/network.rs` states which resolution is which).
///
/// The hop is the in-process callback into this same emulator ([`kinesis_client`]), so nothing
/// here opens a socket or leaves the process. Call it with NO state guard held — it awaits.
pub async fn stream_is_absent(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    stream_arn: &str,
) -> bool {
    // The stream is resolved where Kinesis HOLDS it, which is the Region its own ARN names: a
    // data stream "is also scoped by Amazon Web Services Region" and an endpoint serves one
    // Region, so an endpoint handed an ARN of another Region refuses it for that Region instead
    // of looking it up — and an answer about the stream is only had from the Region the ARN
    // names. `region` is what an ARN naming no Region at all is asked at, which is the caller's
    // own.
    let region = crate::arn::region_of(stream_arn, KINESIS_VENDOR).unwrap_or(region);
    match kinesis_client(ctx, region)
        .describe_stream_summary()
        .stream_arn(stream_arn)
        .send()
        .await
    {
        Ok(_) => false,
        Err(error)
            if error.as_service_error().is_some_and(
                ::aws_sdk_kinesis::operation::describe_stream_summary::DescribeStreamSummaryError
                    ::is_resource_not_found_exception,
            ) =>
        {
            true
        }
        Err(error) => {
            // Not Kinesis reporting what it holds, so this establishes nothing about the
            // stream — and it is worth a warning, because an emulator with no Kinesis mounted
            // to ask is one where the pre-condition cannot be decided. The ARN itself is NOT
            // written: a service reaches this with a member of its own model, which that model
            // may mark sensitive, so the Region is what locates the question instead.
            ::tracing::warn!(
                region = %region,
                detail = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "a data stream a request names could not be resolved in this emulator's \
                 Amazon Kinesis"
            );
            false
        }
    }
}
