// SPDX-License-Identifier: CC0-1.0

//! The EXECUTION ROLE behind a Lambda@Edge association, and whether the EDGE may assume it.
//!
//! A `LambdaFunctionAssociation` names a published function version CloudFront invokes on a
//! cache behaviour's event, and CloudFront invokes it by assuming the function's own
//! execution role as the EDGE principal ([`EDGE_LAMBDA_SERVICE_PRINCIPAL`]) beside the
//! principal Lambda itself assumes it as ([`LAMBDA_SERVICE_PRINCIPAL`]). A role whose trust
//! policy withholds either of those two assumes is therefore a role the association could
//! never fire under, so the configuration is refused on the way IN —
//! `InvalidLambdaFunctionAssociation`, HTTP 400, with the sentence
//! [`edge_lambda_role_trust_message`] words it in — rather than stored as a trigger that
//! can only fail later.
//!
//! WHICH role the function runs as is Lambda's record of that function version
//! (`FunctionConfiguration$Role`, "the function's execution role"), read once per association
//! with every other fact a rule asks of that version
//! ([`super::edge_association_refusal`] drives the walk and the reads). Whether that role
//! admits a principal is IAM's record of the role's `AssumeRolePolicyDocument`, read here
//! through the one shared reading of a stored trust document
//! (`::service_common::iam_role::held_role_is_unassumable`), so no two services handed the
//! same document answer differently.
//!
//! Only what IAM ANSWERED is refused: a configuration is left alone when this account's IAM
//! holds no such role and when nothing answered the hop — a role is routinely provisioned out
//! of band, so its absence here is evidence about this emulator's stores rather than about the
//! association.

/// The service principal LAMBDA assumes a function's execution role as, which every
/// execution role trusts.
pub const LAMBDA_SERVICE_PRINCIPAL: &str = "lambda.amazonaws.com";

/// The service principal the CloudFront EDGE assumes a Lambda@Edge function's execution role
/// as. It is what makes the function invocable from an edge location, and the thing a role
/// that was only ever set up for Lambda itself is missing.
pub const EDGE_LAMBDA_SERVICE_PRINCIPAL: &str = "edgelambda.amazonaws.com";

/// The sentence `InvalidLambdaFunctionAssociation` carries for an association whose function
/// execution role does not trust both principals the edge needs: the fixed text naming the
/// two principals and the fix, and then the ARN of the role the association resolved to.
///
/// The role ARN is the only variable part, and it comes from the EMULATOR's own records —
/// the role Lambda reports for the function version the request named — because that is the
/// role whose trust policy the caller has to update.
pub fn edge_lambda_role_trust_message(role_arn: &str) -> String {
    format!(
        "The function execution role must be assumable with \
         {EDGE_LAMBDA_SERVICE_PRINCIPAL} as well as {LAMBDA_SERVICE_PRINCIPAL} principals. \
         Update the IAM role and try again. Role: {role_arn}"
    )
}

/// Whether this account's IAM ANSWERED that `role_arn` is a role the EDGE could not invoke
/// the function under: IAM holds that role, and the trust policy it carries withholds one of
/// the two assumes a Lambda@Edge invocation makes of it.
///
/// Each assume is put to the one shared reading of a stored trust document, so a role held
/// by this emulator's IAM is judged here exactly as every other service judges it; `false`
/// for every answer that is not IAM reporting such a role, for the reason the module docs
/// give.
/// IAM is partition-global, so the `region` this hop is addressed to names no records of its
/// own; it is the Region of the resources being validated.
pub(super) async fn role_withholds_edge_invocation(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    role_arn: &str,
) -> bool {
    for principal in [EDGE_LAMBDA_SERVICE_PRINCIPAL, LAMBDA_SERVICE_PRINCIPAL] {
        if ::service_common::iam_role::held_role_is_unassumable(ctx, region, role_arn, principal)
            .await
        {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The message states the rule and then the role it resolved, and the role ARN is its
    /// ONLY variable part.
    #[test]
    fn the_refusal_names_the_two_principals_and_the_resolved_role() {
        // The rows differ along what the message generalises over: the role's path, its
        // name and the partition its ARN carries.
        for role_arn in [
            "arn:aws:iam::000000000000:role/edge-greeter",
            "arn:aws:iam::000000000000:role/service-role/edge-greeter",
            "arn:aws-us-gov:iam::000000000000:role/edge.greeter_2",
        ] {
            let message = edge_lambda_role_trust_message(role_arn);
            assert_eq!(
                message,
                format!(
                    "The function execution role must be assumable with \
                     edgelambda.amazonaws.com as well as lambda.amazonaws.com principals. \
                     Update the IAM role and try again. Role: {role_arn}"
                ),
                "case {role_arn:?}: the refusal states the rule and names the role, got \
                 {message:?}"
            );
        }
    }
}
