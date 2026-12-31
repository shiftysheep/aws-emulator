// SPDX-License-Identifier: CC0-1.0

//! WHERE a user pool's Lambda triggers may live: the Region the functions a
//! pool's `LambdaConfig` names have to be in, and the sentence a configuration
//! naming another Region is refused with.
//!
//! A user pool invokes its triggers in its OWN Region — "Amazon Cognito invokes
//! triggers at several possible stages of user pool operations"
//! (`LambdaConfigType` in this service's model) and a pool reaches no function
//! outside the Region it runs in — so a trigger ARN whose Region field names
//! another Region describes a function no stage of that pool could ever invoke,
//! and the write that named it is refused rather than stored.
//!
//! Every operation that writes a pool's trigger configuration asks the one
//! question here, so the create and the update cannot admit different ARNs.

use super::*;

/// The sentence a pool write naming a trigger function outside the pool's own
/// Region is refused with.
///
/// Fixed text: it states the condition and names neither the member, the ARN nor
/// either Region, so every such refusal carries it in full.
pub const CROSS_REGION_LAMBDA_MESSAGE: &str = "Cross-region lambda functions are not supported";

/// Every Lambda FUNCTION `lambda_config` names, in the order the trigger
/// members are declared.
///
/// The ARN-valued members of `LambdaConfigType` are the ten trigger members and
/// the `LambdaArn` of the four versioned trigger configurations beside them
/// (`smithy_query(query="shape",shape="LambdaConfigType")`); `KMSKeyID` is the
/// key a custom sender's code is encrypted under rather than a function, so it
/// is not one of them. An empty value names no function.
#[must_use]
pub fn configured_trigger_functions(lambda_config: &LambdaConfigType) -> Vec<&str> {
    let versioned = [
        lambda_config
            .pre_token_generation_config
            .as_ref()
            .map(|config| config.lambda_arn.as_str()),
        lambda_config
            .custom_sms_sender
            .as_ref()
            .map(|config| config.lambda_arn.as_str()),
        lambda_config
            .custom_email_sender
            .as_ref()
            .map(|config| config.lambda_arn.as_str()),
        lambda_config
            .inbound_federation
            .as_ref()
            .map(|config| config.lambda_arn.as_str()),
    ];
    [
        lambda_config.pre_sign_up.as_deref(),
        lambda_config.custom_message.as_deref(),
        lambda_config.post_confirmation.as_deref(),
        lambda_config.pre_authentication.as_deref(),
        lambda_config.post_authentication.as_deref(),
        lambda_config.define_auth_challenge.as_deref(),
        lambda_config.create_auth_challenge.as_deref(),
        lambda_config.verify_auth_challenge_response.as_deref(),
        lambda_config.pre_token_generation.as_deref(),
        lambda_config.user_migration.as_deref(),
    ]
    .into_iter()
    .chain(versioned)
    .flatten()
    .filter(|function| !function.is_empty())
    .collect()
}

/// The refusal a pool in `pool_region` owes the trigger configuration
/// `lambda_config`, or `None` where every function it names is one that pool
/// could invoke.
///
/// What is read is the ARN's Region FIELD: a field naming another Region names a
/// function in another Region, and a field naming no Region at all — an ARN
/// whose Region is empty, as a function ARN never is — names no function of this
/// pool's Region either, so it is refused the same way. A value this parser
/// cannot read as an ARN at all states no Region to judge and is left to the
/// constraints its member declares.
#[must_use]
pub fn cross_region_trigger_refusal(
    pool_region: &str,
    lambda_config: Option<&LambdaConfigType>,
) -> Option<&'static str> {
    let lambda_config = lambda_config?;
    configured_trigger_functions(lambda_config)
        .into_iter()
        .filter_map(::service_common::arn::parse)
        .any(|arn| !arn.region.eq_ignore_ascii_case(pool_region))
        .then_some(CROSS_REGION_LAMBDA_MESSAGE)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A function ARN of `region`, in the form `ArnType`'s pattern admits.
    fn function(region: &str) -> String {
        format!("arn:aws:lambda:{region}:123456789012:function:pool-trigger")
    }

    /// RULE: a pool invokes its triggers in its own Region, so a trigger ARN
    /// naming any other Region is refused and one naming the pool's Region is
    /// admitted.
    ///
    /// The rows differ along WHICH trigger member carries the ARN (a plain
    /// trigger member, a versioned configuration's `LambdaArn`), the Region it
    /// names (the pool's own, another Region, the same Region in another case,
    /// an empty Region field), how MANY members are named at once, and whether
    /// the configuration carries a function at all.
    #[test]
    fn a_trigger_function_outside_the_pools_region_is_refused() {
        let pool_region = "us-west-2";
        let rows: Vec<(&str, LambdaConfigType, bool)> = vec![
            (
                "no trigger configured at all",
                LambdaConfigType::default(),
                true,
            ),
            (
                "a trigger in the pool's own Region",
                LambdaConfigType {
                    define_auth_challenge: Some(function(pool_region)),
                    ..LambdaConfigType::default()
                },
                true,
            ),
            (
                "a trigger in another Region",
                LambdaConfigType {
                    define_auth_challenge: Some(function("us-east-1")),
                    ..LambdaConfigType::default()
                },
                false,
            ),
            (
                "another trigger member, in another Region",
                LambdaConfigType {
                    pre_sign_up: Some(function("eu-west-1")),
                    ..LambdaConfigType::default()
                },
                false,
            ),
            (
                "a versioned configuration's function, in another Region",
                LambdaConfigType {
                    custom_email_sender: Some(crate::ops::types::CustomEmailLambdaVersionConfigType {
                        lambda_version: "V1_0".to_string(),
                        lambda_arn: function("eu-central-1"),
                    }),
                    ..LambdaConfigType::default()
                },
                false,
            ),
            (
                "several triggers, all in the pool's own Region",
                LambdaConfigType {
                    pre_sign_up: Some(function(pool_region)),
                    post_confirmation: Some(function(pool_region)),
                    user_migration: Some(function(pool_region)),
                    ..LambdaConfigType::default()
                },
                true,
            ),
            (
                "several triggers, one of them elsewhere",
                LambdaConfigType {
                    pre_sign_up: Some(function(pool_region)),
                    post_confirmation: Some(function("ap-northeast-1")),
                    ..LambdaConfigType::default()
                },
                false,
            ),
            (
                "a trigger whose Region is spelled in upper case",
                LambdaConfigType {
                    pre_sign_up: Some(function("US-WEST-2")),
                    ..LambdaConfigType::default()
                },
                true,
            ),
            (
                "a trigger ARN with an empty Region field",
                LambdaConfigType {
                    pre_sign_up: Some("arn:aws:lambda::123456789012:function:f".to_string()),
                    ..LambdaConfigType::default()
                },
                false,
            ),
            (
                "an encryption key in another Region, which names no function",
                LambdaConfigType {
                    kms_key_id: Some(
                        "arn:aws:kms:us-east-1:123456789012:key/abcd".to_string(),
                    ),
                    ..LambdaConfigType::default()
                },
                true,
            ),
        ];
        for (case, lambda_config, admitted) in rows {
            let actual = cross_region_trigger_refusal(pool_region, Some(&lambda_config));
            assert_eq!(
                actual.is_none(),
                admitted,
                "case {case:?}: expected admitted = {admitted}, got {actual:?}"
            );
            if let Some(message) = actual {
                assert_eq!(
                    message, CROSS_REGION_LAMBDA_MESSAGE,
                    "case {case:?}: every such refusal carries the one sentence"
                );
            }
        }
        // A write that carries no trigger configuration asks nothing.
        let none = cross_region_trigger_refusal(pool_region, None);
        assert!(
            none.is_none(),
            "case \"no configuration at all\": expected None, got {none:?}"
        );
    }
}
