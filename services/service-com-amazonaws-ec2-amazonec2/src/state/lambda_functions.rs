// SPDX-License-Identifier: CC0-1.0

//! The Lambda FUNCTIONS the account holds, as the EC2 operations that take a function ARN
//! resolve one.
//!
//! A function is Lambda's resource: `lambda:CreateFunction` is what creates one and
//! `lambda:GetFunction` is what reports it. So an EC2 operation that takes a function ARN keeps
//! no copy of the function and no second list of which ones exist — it ASKS the service that
//! owns them, over the emulator's in-process callback, exactly as a certificate ARN is resolved
//! against Certificate Manager ([`super::acm_certificates`]).
//!
//! WHICH operation takes one: the Client VPN CLIENT CONNECT HANDLER.
//! `ClientConnectOptions$LambdaFunctionArn` is "the Amazon Resource Name (ARN) of the Lambda
//! function used for connection authorization"
//! (`smithy_query(query="shape",shape="ClientConnectOptions")`), so the endpoint AUTHORIZES
//! every new client connection by invoking that function: a handler naming a function the
//! account does not hold is a connection-authorization path that can never run, and the call
//! configuring it is refused rather than stored.
//!
//! NOTHING here opens a socket or leaves the host: the transport is
//! `ctx.callback().http_client()`, the emulator's in-process channel into its own services, and
//! the endpoint is only the address that channel resolves Lambda by. The credentials are the
//! emulator's own, used to sign this read; they are never returned or logged.
//!
//! READ ONLY: nothing here writes to Lambda, and nothing here caches its answer — two reads of
//! one ARN ask that service twice, so a function created between them is seen.

use ::smithy_server_runtime::OperationContext;

/// The endpoint prefix the in-process channel resolves Lambda by, which is also the service
/// segment of every function ARN this module reads.
const ENDPOINT_PREFIX: &str = "lambda";

/// The ARN resource type a Lambda function carries
/// (`arn:aws:lambda:<region>:<account>:function:<name>`), which is what tells a function ARN
/// from an ARN of another Lambda resource.
const FUNCTION_RESOURCE_TYPE: &str = "function";

/// Whether the account holds NO Lambda function under `function_arn`.
///
/// True only when the owning service establishes the absence itself — it answers that it holds
/// no function under the ARN (`ResourceNotFoundException`) — or when the value is not a Lambda
/// function ARN at all, which this crate reads one way for every operation that takes one and
/// needs no call to settle. A dependency that did not answer establishes nothing, so its
/// silence reads as "held" rather than refusing a request for want of another service; the same
/// reading [`super::acm_certificate_is_absent`] gives a certificate it could not resolve.
///
/// WHICH function an ARN names is the owning service's reading, not this one's: the ARN is
/// handed over as the `FunctionName` of the read exactly as the request wrote it, so a value
/// that service resolves is one it holds a function for.
pub async fn lambda_function_is_absent(
    ctx: &OperationContext<'_>,
    region: &str,
    function_arn: &str,
) -> bool {
    if !lambda_function_arn_is_well_formed(function_arn) {
        return true;
    }
    let answer = client(ctx, region)
        .get_function()
        .function_name(function_arn)
        .send()
        .await;
    let error = match answer {
        Ok(_) => return false,
        Err(error) => error,
    };
    match error.as_service_error() {
        Some(service_error) => service_error.is_resource_not_found_exception(),
        None => {
            ::tracing::warn!(
                function = %function_arn,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "Lambda did not answer whether the function exists"
            );
            false
        }
    }
}

/// Whether `function_arn` is a Lambda FUNCTION ARN at all — the reading that needs no call,
/// made through the ONE shared ARN parser (`service_common::arn`) rather than a second ad-hoc
/// reader, so an untrusted value is only ever split on `:` and compared.
///
/// The member is "the Amazon Resource Name (ARN) of the Lambda function used for connection
/// authorization" (`ClientConnectOptions$LambdaFunctionArn`), so a value that is not one names
/// no function of any account — which is why it is answered exactly as an ARN the account holds
/// no function under is, rather than needing a sentence of its own.
#[must_use]
pub fn lambda_function_arn_is_well_formed(function_arn: &str) -> bool {
    ::service_common::arn::parse_of(function_arn, ENDPOINT_PREFIX).is_some()
        && ::service_common::arn::resource_id_of_type(function_arn, FUNCTION_RESOURCE_TYPE)
            .is_some_and(|name| !name.is_empty())
}

/// How EC2 words the refusal of a client connect handler naming a function the account holds
/// none of.
///
/// Fixed text apart from the ARN the REQUEST named, echoed exactly as the caller supplied it:
/// the resource that could not be found is the function, so the sentence names it and nothing
/// else — neither the member the value arrived on nor the endpoint being configured.
///
/// RECORDED behaviour: AWS answers a `ModifyClientVpnEndpoint` that enables a client connect
/// handler naming a deleted function `InvalidParameterValue` (HTTP 400) with exactly this
/// sentence.
#[must_use]
pub fn client_connect_handler_not_found_message(function_arn: &str) -> String {
    format!("Lambda function {function_arn} not found")
}

/// The refusal a call configuring a client connect handler whose function the account does not
/// hold earns: EC2's `InvalidParameterValue` (HTTP 400) in the sentence above.
///
/// One builder for both calls that configure the handler — the create and the modify — so the
/// two cannot word the same refusal differently.
#[must_use]
pub fn invalid_client_connect_handler<E>(
    function_arn: &str,
) -> crate::scaffolded::Scaffolded<E> {
    super::invalid_parameter_value(client_connect_handler_not_found_message(function_arn))
}

/// Why the client connect options `options` cannot be configured on an endpoint, or `None` when
/// they can — which includes the case where this emulator has no Lambda to ask, because a
/// refusal has to be grounded in what that service answered rather than assumed from silence.
///
/// The ONE gate both calls that take `ClientConnectOptions` go through. Options that name no
/// function at all configure no handler and are never refused for one: the member is optional
/// and an empty value names nothing.
pub async fn client_connect_handler_refusal<E>(
    ctx: &OperationContext<'_>,
    region: &str,
    options: Option<&crate::ops::types::ClientConnectOptions>,
) -> Option<crate::scaffolded::Scaffolded<E>> {
    let function_arn = options?
        .lambda_function_arn
        .as_deref()
        .filter(|arn| !arn.is_empty())?;
    lambda_function_is_absent(ctx, region, function_arn)
        .await
        .then(|| invalid_client_connect_handler(function_arn))
}

/// The Lambda client this service reads that service through: the AWS SDK driven over the
/// emulator's own in-process transport, signing in the emulator's name — EC2 reads the function
/// a request named with its own service principal.
fn client(ctx: &OperationContext<'_>, region: &str) -> ::aws_sdk_lambda::Client {
    let config = ::aws_sdk_lambda::Config::builder()
        .behavior_version(::aws_sdk_lambda::config::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(::aws_sdk_lambda::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://{ENDPOINT_PREFIX}.{region}.amazonaws.com"))
        // The transport is in-process: there is nothing to retry, time out or watch for a
        // stalled stream, and each of those would need a sleep implementation this client is
        // not given. The same goes for caching the identity: the credentials are handed over
        // directly.
        .retry_config(::aws_sdk_lambda::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_lambda::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_lambda::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_lambda::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_lambda::Client::from_conf(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: only a Lambda FUNCTION ARN names a function at all, so a value outside that form
    /// needs no call to settle.
    #[test]
    fn only_a_function_arn_names_a_function() {
        // (case, the value, whether it is a function ARN)
        let rows: &[(&str, &str, bool)] = &[
            (
                "a function ARN",
                "arn:aws:lambda:us-west-2:000000000000:function:AWSClientVPN-authorize",
                true,
            ),
            (
                "a function ARN of another partition",
                "arn:aws-us-gov:lambda:us-gov-west-1:000000000000:function:AWSClientVPN-authorize",
                true,
            ),
            (
                "a function ARN carrying a version qualifier",
                "arn:aws:lambda:us-west-2:000000000000:function:AWSClientVPN-authorize:3",
                true,
            ),
            (
                "an ARN of another Lambda resource",
                "arn:aws:lambda:us-west-2:000000000000:layer:shared:1",
                false,
            ),
            (
                "an ARN of another service",
                "arn:aws:states:us-west-2:000000000000:stateMachine:authorize",
                false,
            ),
            (
                "a function ARN with no name after the resource type",
                "arn:aws:lambda:us-west-2:000000000000:function:",
                false,
            ),
            ("a bare function name", "AWSClientVPN-authorize", false),
            ("the empty value", "", false),
            ("a value that is not an ARN", "not-an-arn", false),
        ];
        for (case, value, expected) in rows {
            let well_formed = lambda_function_arn_is_well_formed(value);
            assert_eq!(
                well_formed, *expected,
                "case {case:?}: expected {value:?} to {}name a function, got {well_formed}",
                if *expected { "" } else { "not " }
            );
        }
    }

    /// RULE: the refusal names the function the request asked for and nothing else, with the ARN
    /// the request sent as its only variable part.
    #[test]
    fn the_refusal_names_the_function_arn_the_request_sent() {
        for arn in [
            "arn:aws:lambda:us-west-2:000000000000:function:AWSClientVPN-authorize",
            "arn:aws:lambda:eu-west-1:000000000000:function:AWSClientVPN-deleted",
        ] {
            let message = client_connect_handler_not_found_message(arn);
            assert_eq!(
                message,
                format!("Lambda function {arn} not found"),
                "case {arn:?}: unexpected refusal sentence {message:?}"
            );
        }
    }
}
