// SPDX-License-Identifier: CC0-1.0

//! The SECRET an SFTP connector reads its user's credentials out of: which values the
//! member naming it admits, and the order the connector reads that secret's versions in.
//!
//! # Which values name the secret
//!
//! `SftpConnectorConfig$UserSecretId` is "the identifier for the secret (in Amazon Web
//! Services Secrets Manager) that contains the SFTP user's private key, password, or both",
//! and the member's own documentation states the FORM that identifier takes: "the identifier
//! must be the Amazon Resource Name (ARN) of the secret". The model publishes no `@pattern`
//! for it — only `len 1..2048` — so the validator in front of the connector writes holds the
//! member to a class the model does not declare, exactly as it holds those writes' role
//! members to the IAM role ARN class (`crate::service::connector_role_arns`): a value outside
//! it never reaches the service, so no connector is minted for a secret reference the service
//! could never resolve. The class is recorded here ([`USER_SECRET_ARN_PATTERN`]) because the
//! model does not carry it, and the refusal is the counted constraint envelope naming the
//! member path and quoting the expression — this service's one wording for a value outside a
//! requirement about the request.
//!
//! The sibling member documented as taking "the name or Amazon Resource Name (ARN) of a
//! secret" (`As2ConnectorConfig$BasicAuthSecretId`) is NOT held to this class: its
//! documentation admits the bare name, so a name is a value that member can hold.
//!
//! # The order the versions are read in
//!
//! `OrderedUserSecretVersionStages` is "an ordered list of Amazon Web Services Secrets
//! Manager version stages (staging labels, such as `AWSCURRENT` and `AWSPREVIOUS`) for the
//! secret identified by `UserSecretId`. When establishing a connection, the connector attempts
//! to retrieve the SFTP user's credentials from each version stage in the order listed, and
//! uses the first version it can successfully retrieve. This lets you rotate the user secret
//! without interrupting connector operations." [`ordered_version_stages`] is that order as a
//! reader walks it, and [`super::sftp_target`] is what walks it: the session is opened with the
//! first listed version it can establish one with, so a connector whose leading stage names no
//! version of the secret — or names one the remote server does not accept yet, which is what
//! rotating the secret under a running connector means — still connects through the next stage
//! in the list.

use crate::ops::types::SftpConnectorConfig;

/// The class the validator in front of a connector write holds `UserSecretId` to: the ARN of
/// a secret in Secrets Manager.
///
/// Anchored as a model writes an expression, so the clause quoting it states it the way every
/// other expression clause of this service does (`crate::service` strips the anchor pair) and
/// the evaluation is the one every `@pattern` of this tree is read by.
pub const USER_SECRET_ARN_PATTERN: &str =
    r"^arn:[\w-]+:secretsmanager:[\w-]+:[0-9]{12}:secret:[0-9a-zA-Z-\/_+=.@!]+$";

/// The member of a connector write that carries the SFTP configuration, as the model spells
/// it: the structure the secret reference lives in.
const SFTP_CONFIG_MEMBER: &str = "SftpConfig";

/// The member of that structure whose documentation requires the secret's ARN.
const USER_SECRET_MEMBER: &str = "UserSecretId";

/// The `ValidationException` message refusing the `UserSecretId` an SFTP configuration names,
/// when that value is not the ARN of a secret — and `None` for a write that names a value the
/// class admits, or no SFTP configuration or secret reference at all.
///
/// The message is the counted envelope this service states every parameter refusal in, over
/// one clause naming the member path and quoting the expression: no part of it is spelled
/// here, and the submitted value is not echoed, which is the rule every constraint clause of
/// this service follows.
#[must_use]
pub fn user_secret_arn_refusal(config: Option<&SftpConnectorConfig>) -> Option<String> {
    let value = config?.user_secret_id.as_deref()?;
    if ::service_common::unapplied_patterns::modelled_pattern_admits(USER_SECRET_ARN_PATTERN, value)
    {
        return None;
    }
    let clause = ::service_common::validation_message::valueless_clause(
        &::aws_smithy_schema_server::constraints::Violation {
            path: user_secret_member_path(),
            kind: ::aws_smithy_schema_server::constraints::ViolationKind::Pattern(
                ::service_common::validation::unanchored(USER_SECRET_ARN_PATTERN),
            ),
            value: None,
            sensitive: false,
        },
    )?;
    ::service_common::validation_message::envelope_over(&[clause])
}

/// The member path a clause about that value names it by: the SFTP configuration member of
/// the input, then the secret reference inside it.
///
/// Spelled through the framework's own path builder, so the lowerCamel casing and the
/// separator are the framework's rather than this module's.
fn user_secret_member_path() -> String {
    use ::aws_smithy_schema_server::constraints::path;

    path::join(&[
        path::member(SFTP_CONFIG_MEMBER),
        path::member(USER_SECRET_MEMBER),
    ])
}

/// The version stages the credentials of `config` are read from, in the order the connector
/// reads them.
///
/// The stages the configuration names, which a stored connector always carries
/// ([`super::resolve_sftp_connector_config`] materialises them), and the documented default
/// stage for one that somehow carries none: a connector reads some version of its secret
/// either way. A blank entry names no staging label, so it is left out rather than asked for.
#[must_use]
pub fn ordered_version_stages(config: &SftpConnectorConfig) -> Vec<&str> {
    let named: Vec<&str> = config
        .ordered_user_secret_version_stages
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(String::as_str)
        .filter(|stage| !stage.trim().is_empty())
        .collect();
    if named.is_empty() {
        return vec![super::DEFAULT_SECRET_VERSION_STAGE];
    }
    named
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An SFTP configuration naming `user_secret_id`.
    fn naming(user_secret_id: Option<&str>) -> SftpConnectorConfig {
        SftpConnectorConfig {
            user_secret_id: user_secret_id.map(str::to_string),
            trusted_host_keys: None,
            max_concurrent_connections: 1,
            ordered_user_secret_version_stages: None,
        }
    }

    /// RULE: the value `UserSecretId` names must be the ARN of a Secrets Manager secret, and
    /// a value outside that class is refused with one clause naming the member path and
    /// quoting the expression.
    ///
    /// The rows differ along WHICH part of the ARN a value breaks — the prefix, the service
    /// namespace, the resource type, the account id's digit count — and along the forms a
    /// secret is really named by: the bare name a caller mis-specifies, a name carrying the
    /// `/` a secret path uses, the Secrets Manager suffix a stored secret's ARN carries, and
    /// the punctuation the class admits in a secret's name.
    #[test]
    fn a_user_secret_is_named_by_the_arn_of_a_secret() {
        // (case, the value, whether the class admits it)
        let rows: &[(&str, &str, bool)] = &[
            (
                "the ARN of a secret, as Secrets Manager writes one",
                "arn:aws:secretsmanager:us-east-1:000000000000:secret:sftp-partner-AbCdEf",
                true,
            ),
            (
                "the same ARN in another partition",
                "arn:aws-us-gov:secretsmanager:us-gov-west-1:000000000000:secret:sftp-partner",
                true,
            ),
            (
                "a secret named under a path, with the punctuation the class admits",
                "arn:aws:secretsmanager:eu-west-1:000000000000:secret:aws/transfer/partner_1+2=3.4@5!",
                true,
            ),
            ("a bare secret name", "sftp-partner-login", false),
            ("a bare name carrying a path", "aws/transfer/partner", false),
            (
                "an ARN of another service",
                "arn:aws:ssm:us-east-1:000000000000:parameter/sftp-partner",
                false,
            ),
            (
                "a Secrets Manager ARN of another resource type",
                "arn:aws:secretsmanager:us-east-1:000000000000:rotation:sftp-partner",
                false,
            ),
            (
                "an account id of fewer digits",
                "arn:aws:secretsmanager:us-east-1:1:secret:sftp-partner",
                false,
            ),
            (
                "an ARN naming no secret at all",
                "arn:aws:secretsmanager:us-east-1:000000000000:secret:",
                false,
            ),
            (
                "a value only a tail of which is such an ARN",
                "secret=arn:aws:secretsmanager:us-east-1:000000000000:secret:sftp-partner",
                false,
            ),
            ("the empty value", "", false),
        ];
        let expected_clause = format!(
            "1 validation error detected: Value at 'sftpConfig.userSecretId' failed to satisfy \
             constraint: Member must satisfy regular expression pattern: {}",
            r"arn:[\w-]+:secretsmanager:[\w-]+:[0-9]{12}:secret:[0-9a-zA-Z-\/_+=.@!]+"
        );
        for (case, value, admitted) in rows {
            let refusal = user_secret_arn_refusal(Some(&naming(Some(value))));
            let expected = (!admitted).then(|| expected_clause.clone());
            assert_eq!(
                refusal, expected,
                "case {case:?}: expected {expected:?}, got {refusal:?}"
            );
        }

        // A write naming no secret reference at all breaks no requirement about one.
        for (case, config) in [
            ("no SFTP configuration", None),
            ("an SFTP configuration naming no secret", Some(naming(None))),
        ] {
            let refusal = user_secret_arn_refusal(config.as_ref());
            assert_eq!(
                refusal, None,
                "case {case:?}: expected no refusal, got {refusal:?}"
            );
        }
    }

    /// RULE: the credentials are read from the version stages the configuration lists, in
    /// that order, and from the documented default stage for a configuration that lists none.
    ///
    /// The rows differ along the NUMBER of stages (the `len 1..2` the member admits), their
    /// ORDER, which labels they name, and the forms that name no label at all.
    #[test]
    fn the_credentials_are_read_from_the_listed_stages_in_order() {
        // (case, the listed stages, the stages a reader walks)
        /// One row: the case, the stages the configuration lists, and the stages a reader
        /// walks.
        type Row = (&'static str, Option<&'static [&'static str]>, &'static [&'static str]);
        let rows: &[Row] = &[
            ("no list at all", None, &["AWSCURRENT"]),
            ("an empty list", Some(&[]), &["AWSCURRENT"]),
            ("the current stage alone", Some(&["AWSCURRENT"]), &["AWSCURRENT"]),
            (
                "the previous stage alone",
                Some(&["AWSPREVIOUS"]),
                &["AWSPREVIOUS"],
            ),
            (
                "the previous stage ahead of the current one",
                Some(&["AWSPREVIOUS", "AWSCURRENT"]),
                &["AWSPREVIOUS", "AWSCURRENT"],
            ),
            (
                "the current stage ahead of the previous one",
                Some(&["AWSCURRENT", "AWSPREVIOUS"]),
                &["AWSCURRENT", "AWSPREVIOUS"],
            ),
            (
                "a staging label of the caller's own, ahead of a built-in one",
                Some(&["partner-rotation", "AWSCURRENT"]),
                &["partner-rotation", "AWSCURRENT"],
            ),
            (
                "a blank entry, which names no staging label",
                Some(&["   ", "AWSPREVIOUS"]),
                &["AWSPREVIOUS"],
            ),
        ];
        for (case, listed, expected) in rows {
            let config = SftpConnectorConfig {
                ordered_user_secret_version_stages: listed
                    .map(|stages| stages.iter().map(|stage| (*stage).to_string()).collect()),
                ..naming(Some("arn:aws:secretsmanager:us-east-1:000000000000:secret:s"))
            };
            let walked = ordered_version_stages(&config);
            assert_eq!(
                walked, *expected,
                "case {case:?}: expected the stages {expected:?}, got {walked:?}"
            );
        }
    }
}
