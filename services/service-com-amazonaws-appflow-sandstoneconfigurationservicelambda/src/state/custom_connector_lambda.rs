// SPDX-License-Identifier: CC0-1.0

//! The LAMBDA a custom connector is deployed as: whether the ARN a registration names denotes
//! a function at all, and whether that function is there to be called.
//!
//! # The rule this module implements
//!
//! "Before you can register the connector, you must deploy the associated AWS lambda function
//! in your account" (`smithy_query(query="doc", shape="RegisterConnector")`), and
//! `LambdaConnectorProvisioningConfig$lambdaArn` is "Lambda ARN of the connector being
//! registered" (`smithy_query(query="doc", shape="LambdaConnectorProvisioningConfig",
//! member="lambdaArn")`). A custom connector therefore IS that function: AppFlow calls it to
//! learn what the connector publishes about itself, so a registration is accepted only when
//! the value it names is a Lambda function ARN AND that function exists.
//!
//! The two failures are different classes, because the remediation differs:
//!
//! * a value the service cannot read as a Lambda function ARN at all is a bad REQUEST
//!   parameter, refused with the modelled `ValidationException`
//!   ([`LAMBDA_ARN_FORMAT_INVALID`]). The modelled `@pattern` on `ARN`
//!   (`^arn:aws:.*:.*:[0-9]+:`) admits any vendor and any resource, so it is satisfied by
//!   values that name no function; this check is the semantic one beyond it
//!   ([`names_a_lambda_function`]);
//! * a well-formed ARN naming a function that is NOT there is what the connector endpoint
//!   answered, reported with the modelled `ConnectorServerException` carrying the connector
//!   error code ([`CONNECTOR_ERROR_CODE`]) and the sentence AppFlow words for the answer
//!   Lambda gave it ([`connector_lambda_not_found`]).
//!
//! Lambda is reached the way this service reaches every other service in the emulator: the
//! AWS SDK driven over the in-process callback
//! ([`smithy_server_runtime::OperationContext::callback`]), at the endpoint of the ARN's OWN
//! Region, which is the endpoint a function of that Region lives behind. Nothing is assumed:
//! only Lambda ANSWERING that this account holds no such function refuses a registration, so
//! an emulator with no Lambda to ask registers what it is given rather than refusing a
//! registration AWS serves.
//!
//! What the connector then PUBLISHES about itself is the next question, put to that same
//! function through that same client ([`super::published_connector_configuration`]): this
//! module settles whether there is a function to call at all, that one asks it what the
//! connector is.

/// The ARN vendor (service namespace) of a Lambda function — `aws.api#service$arnNamespace`
/// of the Lambda model, and the first label of its endpoint host.
const LAMBDA_VENDOR: &str = "lambda";

/// The resource TYPE a Lambda FUNCTION's ARN names:
/// `arn:aws:lambda:<region>:<account>:function:<name>`. An ARN of the same vendor naming
/// another resource (a layer, an event source mapping, a code-signing configuration) names no
/// function to call.
const LAMBDA_FUNCTION_RESOURCE_TYPE: &str = "function";

/// The message of the `ValidationException` a `RegisterConnector` whose `lambdaArn` names no
/// Lambda function is refused with.
///
/// FIXED text from end to end: it quotes neither the rejected value, nor the member it was
/// stated under, nor the form that was expected — which is what makes it distinct from the
/// generic constraint refusal a value failing the modelled `@pattern` is answered with.
pub const LAMBDA_ARN_FORMAT_INVALID: &str = "The format of the Lambda ARN is not valid.";

/// Whether `lambda_arn` denotes a Lambda FUNCTION.
///
/// Read through `service_common`'s one caller-supplied-ARN parse, so this service cannot
/// disagree with any other about what an ARN is. Beyond being a well-formed ARN of the Lambda
/// vendor, a function ARN names the Region its endpoint is reached through (a Region LABEL,
/// since this service puts it in an endpoint URL's authority), the id of the account that
/// holds the function, and a non-empty function name under the function resource type.
#[must_use]
pub fn names_a_lambda_function(lambda_arn: &str) -> bool {
    let Some(arn) = ::service_common::arn::parse_of(lambda_arn, LAMBDA_VENDOR) else {
        return false;
    };
    ::service_common::arn::region_label(arn.region).is_some()
        && ::service_common::arn::is_account_id(arn.account)
        && ::service_common::arn::resource_id_of_type(lambda_arn, LAMBDA_FUNCTION_RESOURCE_TYPE)
            .is_some_and(|name| !name.is_empty())
}

/// The `errorCode` AppFlow reports beside a `ConnectorServerException` raised because the
/// CONNECTOR could not be reached or did not answer: the one code that classifies the whole
/// class for a client branching on it rather than on the sentence.
pub const CONNECTOR_ERROR_CODE: &str = "ConnectorError";

/// The qualifier AppFlow's call names on the function: the unpublished version, which is what
/// an invocation that states none reaches.
const UNPUBLISHED_VERSION: &str = "$LATEST";

/// The sentence AppFlow words when the Lambda a registration names is not there.
///
/// AppFlow calls the connector's function while registering it, so what a client is told is
/// the answer LAMBDA gave, wrapped in the connector-communication opening every such failure
/// of this service opens with ([`super::connector_communication_failure`]). The fixed text is
/// AppFlow's own, down to the two spaces it leaves before the service it names; the variable
/// parts are the connector label the request stated, the function ARN it named — at the
/// version the call reached — and the id Lambda gave that one call, which differs per call and
/// is minted here rather than taken from anything the request carried
/// ([`super::new_execution_id`]). The status and the error code are Lambda's own answer for a
/// function it does not hold, which this sentence quotes.
#[must_use]
pub fn connector_lambda_not_found(
    connector_label: &str,
    lambda_arn: &str,
    request_id: &str,
) -> String {
    let function = match lambda_arn.ends_with(UNPUBLISHED_VERSION) {
        true => lambda_arn.to_string(),
        false => format!("{lambda_arn}:{UNPUBLISHED_VERSION}"),
    };
    super::connector_communication_failure(&format!(
        "The request failed because the service  {connector_label} returned the following \
         error: Details: Function not found: {function} (Service: AWSLambdaInternal; Status \
         Code: 404; Error Code: ResourceNotFoundException; Request ID: {request_id}; Proxy: \
         null)."
    ))
}

/// Whether Lambda reports that this account holds no function at `lambda_arn`.
///
/// `false` means the registration may proceed. That includes every answer that is NOT Lambda
/// reporting an absent function — a call that did not reach Lambda at all, because no Lambda
/// is mounted beside this service — since a refusal has to be grounded in what Lambda
/// answered rather than in what this emulator failed to ask.
pub async fn lambda_function_is_absent(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    lambda_arn: &str,
) -> bool {
    // `FunctionName` takes the full ARN, which is what the registration carries.
    let answer = lambda_client(ctx, lambda_arn)
        .get_function()
        .function_name(lambda_arn)
        .send()
        .await;
    match answer {
        Ok(_) => false,
        Err(error) => {
            if function_is_absent(&error) {
                return true;
            }
            ::tracing::warn!(
                %lambda_arn,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the Lambda a custom connector names could not be resolved against Lambda"
            );
            false
        }
    }
}

/// Whether a `GetFunction` failure is Lambda reporting that the function does not exist, as
/// opposed to the call not reaching Lambda at all.
fn function_is_absent(
    error: &::aws_sdk_lambda::error::SdkError<
        ::aws_sdk_lambda::operation::get_function::GetFunctionError,
        ::aws_smithy_runtime_api::http::Response,
    >,
) -> bool {
    error.as_service_error().is_some_and(
        ::aws_sdk_lambda::operation::get_function::GetFunctionError::is_resource_not_found_exception,
    )
}

/// The Lambda client this service resolves a function through: the in-process callback into
/// this same emulator, at the endpoint of the function's OWN Region.
///
/// Shared with the ask that reads what the connector publishes
/// ([`super::published_connector_configuration`]), so the two questions this service puts to a
/// connector's function cannot reach different endpoints.
///
/// The Region comes off the ARN rather than off the request, because that is the endpoint the
/// function lives behind, and it is read as a Region LABEL
/// (`service_common::arn::region_label`, through `region_of`) because the value lands in the
/// authority of an endpoint URL. Anything else falls back to this emulator's default Region.
/// The transport is in-process, so retries, timeouts, stalled-stream protection and identity
/// caching — each of which needs a sleep implementation this client is not given — are
/// disabled, exactly as this service's Secrets Manager client disables them.
pub(crate) fn lambda_client(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    lambda_arn: &str,
) -> ::aws_sdk_lambda::Client {
    let region =
        ::service_common::arn::region_of(lambda_arn, LAMBDA_VENDOR).unwrap_or(super::DEFAULT_REGION);
    let config = ::aws_sdk_lambda::Config::builder()
        .behavior_version(::aws_sdk_lambda::config::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(::aws_sdk_lambda::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://lambda.{region}.amazonaws.com"))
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

    /// The one rule: a value denotes a Lambda function when it is a well-formed ARN of the
    /// Lambda vendor naming a function of a Region and an account. The rows differ along what
    /// the rule generalises over — the vendor, the resource type, the Region field, the
    /// account field, the function name and the qualifier — and every one of them satisfies
    /// the modelled `@pattern` `^arn:aws:.*:.*:[0-9]+:`, so the pattern cannot be what
    /// decides them.
    #[test]
    fn only_an_arn_naming_a_function_is_a_lambda_function_arn() {
        let rows: [(&str, &str, bool); 12] = [
            (
                "a function of this account and Region",
                "arn:aws:lambda:us-east-1:000000000000:function:acme-crm-connector",
                true,
            ),
            (
                "a function of another Region",
                "arn:aws:lambda:eu-west-1:123456789012:function:acme",
                true,
            ),
            (
                "a function named at the unpublished version",
                "arn:aws:lambda:us-east-1:000000000000:function:acme:$LATEST",
                true,
            ),
            (
                "a function named at a published version",
                "arn:aws:lambda:us-east-1:000000000000:function:acme:7",
                true,
            ),
            (
                "an ARN of another service",
                "arn:aws:appflow:us-east-1:000000000000:connector/acme",
                false,
            ),
            (
                "an ARN of another Lambda resource",
                "arn:aws:lambda:us-east-1:000000000000:layer:acme",
                false,
            ),
            (
                "a resource type the function type is a prefix of",
                "arn:aws:lambda:us-east-1:000000000000:functions:acme",
                false,
            ),
            (
                "a function ARN naming no function",
                "arn:aws:lambda:us-east-1:000000000000:function:",
                false,
            ),
            (
                "a function ARN carrying no Region",
                "arn:aws:lambda::000000000000:function:acme",
                false,
            ),
            (
                "a Region field that is no Region label",
                "arn:aws:lambda:us east 1:000000000000:function:acme",
                false,
            ),
            (
                "an account field shorter than an account id",
                "arn:aws:lambda:us-east-1:12345:function:acme",
                false,
            ),
            (
                "the function resource type alone",
                "arn:aws:lambda:us-east-1:000000000000:function",
                false,
            ),
        ];
        for (case, value, expected) in rows {
            assert_eq!(
                names_a_lambda_function(value),
                expected,
                "case {case:?}: expected {expected} for {value:?}, got {:?}",
                names_a_lambda_function(value)
            );
        }
    }

    /// The sentence names the function at the version the call reached, and names it once for
    /// a value that already carries that qualifier.
    #[test]
    fn the_absent_function_sentence_names_the_version_the_call_reached() {
        let unqualified = connector_lambda_not_found(
            "AcmeCrm",
            "arn:aws:lambda:us-east-1:000000000000:function:acme",
            "11111111-2222-3333-4444-555555555555",
        );
        assert!(
            unqualified.contains(
                "Function not found: arn:aws:lambda:us-east-1:000000000000:function:acme:$LATEST "
            ),
            "case {:?}: expected the function at the unpublished version, got {unqualified:?}",
            "an unqualified function ARN"
        );
        let qualified = connector_lambda_not_found(
            "AcmeCrm",
            "arn:aws:lambda:us-east-1:000000000000:function:acme:$LATEST",
            "11111111-2222-3333-4444-555555555555",
        );
        assert!(
            !qualified.contains("$LATEST:$LATEST"),
            "case {:?}: expected the qualifier to be named once, got {qualified:?}",
            "a function ARN already at the unpublished version"
        );
    }
}
