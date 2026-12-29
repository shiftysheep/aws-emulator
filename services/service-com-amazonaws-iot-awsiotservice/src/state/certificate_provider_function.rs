// SPDX-License-Identifier: CC0-1.0

//! Whether the LAMBDA FUNCTION a certificate provider names is one this service could
//! call to sign a certificate.
//!
//! A certificate provider IS a Lambda function AWS IoT invokes instead of signing a
//! certificate itself: "all API calls to CreateCertificateFromCsr will invoke the
//! certificate provider to create the certificates" (`CreateCertificateProvider`). The
//! invocation is made BY THIS SERVICE PRINCIPAL rather than under a role the provider
//! carries, so what admits it is the FUNCTION's own resource-based policy, read with the
//! PROVIDER's own ARN as the `aws:SourceArn` such a grant is narrowed by. That reading is
//! the one this service takes of every function it invokes — the function a topic rule
//! names and the function a custom authorizer authorizes with alike — so it lives once, in
//! [`super::lambda_invoke_grant`], and this module only says which resource the invocation
//! would be made for and how the refusal of a provider is worded.
//!
//! The function is resolved BEFORE the provider record is written, because a provider
//! reported ready over a function that cannot be called is a provider whose certificate
//! issuance fails later with no diagnosable cause. The value's own FORM is read first
//! ([`PROVIDER_FUNCTION`]): text that is not the ARN of a Lambda function names no function
//! to resolve at all, in this account or any other, so it is refused on the value alone
//! ([`invalid_provider_function_message`]) rather than on anything a reading of Lambda
//! established.
//!
//! A read that establishes NOTHING (no AWS Lambda is mounted to ask, or the call could not
//! be dispatched) refuses nothing: this is where this reading PARTS from the rules engine's
//! — a rule action that cannot read a grant must not be performed, while a create must not
//! be refused on evidence this emulator does not have.

use super::lambda_invoke_grant::invocation_grant;

/// What resolving a certificate provider's Lambda function established — the three
/// outcomes every reading of a function's grant has
/// ([`super::lambda_invoke_grant::InvocationGrant`]), under the name this plane's handlers
/// already match on.
pub use super::lambda_invoke_grant::InvocationGrant as FunctionValidation;

/// What a certificate provider's `lambdaFunctionArn` has to NAME: a function of AWS Lambda.
///
/// "The ARN of the Lambda function that defines the authentication logic"
/// (`smithy_query(query="doc",shape="CreateCertificateProviderRequest",member="lambdaFunctionArn")`)
/// — and the model targets the member at a type whose `@pattern` is `^[\s\S]*$`, which admits
/// any text at all, so reading the ARN form is this service's own job. A value that is not the
/// ARN of a Lambda function names no function, in this account or any other: there is nothing
/// for `CreateCertificateFromCsr` to invoke, so a provider over it could never sign a
/// certificate. The requirement is the shared one
/// ([`::service_common::arn::Requirement`]), so what counts as a function ARN here is what
/// counts as one everywhere in this tree.
pub const PROVIDER_FUNCTION: ::service_common::arn::Requirement =
    ::service_common::arn::Requirement {
        vendor: super::custom_authorizer::LAMBDA_ARN_NAMESPACE,
        resource_type: Some("function"),
        label: "a Lambda function",
    };

/// How this service refuses a `lambdaFunctionArn` that is not the ARN of a Lambda function
/// ([`PROVIDER_FUNCTION`]), or `None` for a value that is one.
///
/// The sentence OPENS with the value the request sent — the one variable part, and the one
/// thing the caller has to change — and states that it is no ARN, which is the form the whole
/// member is read for. The family's other sentences live beside the record they are about
/// ([`super::certificate_providers`]) or beside the reading they come from
/// ([`lambda_validation_denied_message`], for a function this emulator's own AWS Lambda
/// ANSWERED about).
pub fn invalid_provider_function_message(lambda_function_arn: &str) -> Option<String> {
    (!PROVIDER_FUNCTION.admits(lambda_function_arn))
        .then(|| format!("{lambda_function_arn} is not a valid ARN"))
}

/// How this service refuses a certificate provider whose Lambda function it could not
/// validate.
///
/// The fixed text is the one AWS IoT words this refusal with, and the single variable part
/// is the `lambdaFunctionArn` the REQUEST named — the one thing the caller has to change.
/// The family's other sentences live beside the record they are about
/// ([`super::certificate_providers`]).
pub fn lambda_validation_denied_message(lambda_function_arn: &str) -> String {
    format!("Access denied during lambda validation: {lambda_function_arn}")
}

/// Resolve the function `lambda_function_arn` for the provider whose ARN is `provider_arn`,
/// and report what AWS Lambda answered about it.
///
/// Call it with this service's state lock RELEASED, for the reason
/// [`invocation_grant`] documents.
pub async fn validate_provider_function(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    request_region: &str,
    provider_arn: &str,
    lambda_function_arn: &str,
) -> FunctionValidation {
    invocation_grant(ctx, request_region, lambda_function_arn, provider_arn).await
}
