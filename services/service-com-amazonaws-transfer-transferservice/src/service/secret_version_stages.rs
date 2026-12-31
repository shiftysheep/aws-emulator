// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a REPEATED staging label in the ordered list of secret version
//! stages an SFTP connector reads its credentials from.
//!
//! # The rule
//!
//! `SftpConnectorConfig$OrderedUserSecretVersionStages` is "an ordered list of Amazon Web
//! Services Secrets Manager version stages ... for the secret identified by `UserSecretId`",
//! declared `@length 1..2` with `uniqueItems`, and a list naming one staging label twice names
//! one version twice: there is no second version for the connector to fall back to, so the
//! request describes an order the service cannot establish a connection with. That is the
//! SERVICE's own judgement of the request rather than a parameter the validator in front of it
//! rejects, so it travels as the modelled `InvalidRequestException` (`@error("client")`,
//! `@httpError(400)`) both connector writes declare, worded as the rule itself —
//! [`DUPLICATE_VERSION_STAGES`] — and the connector keeps the stage list it already had.
//!
//! # Why here, and not in the handler
//!
//! The constraint is one the model DECLARES, so the framework's own validating walk finds it
//! and refuses the request before any handler of this service runs: a handler cannot state
//! this rule, because a request breaking it never reaches one. The walk hands the violations
//! it found to [`smithy_server_runtime::Service::override_refusal`], which is where this
//! service words them ([`super::stated_refusal`]) — so the rule is stated there, over the
//! violation the walk reports, rather than as a second check in front of it.
//!
//! The member is identified by the PATH a clause names it at, the way
//! [`super::clause_order`] identifies the members whose clauses it orders: one member of one
//! nested structure, reached identically by both connector writes, and recorded here because
//! no key derivable from the model separates the service's own judgement of this rule from
//! the parameter constraints stated in the counted envelope beside it.

use smithy_server_runtime::{Refused, Violation, ViolationKind};

/// The sentence this service refuses a repeated staging label with: the whole of it is fixed
/// text about the member's own rule, with no part of the request in it.
pub(super) const DUPLICATE_VERSION_STAGES: &str =
    "OrderedUserSecretVersionStages must not contain duplicate values";

/// The path a clause names that list at, in both connector writes: the SFTP configuration
/// member of the input, then the ordered stage list inside it.
const ORDERED_VERSION_STAGES_PATH: &str = "sftpConfig.orderedUserSecretVersionStages";

/// The refusal for a set of violations that is ALL the repeated-staging-label one: this
/// service's own modelled client error, under the sentence the rule is worded in.
///
/// `None` declines the whole refusal — including a set that MIXES this violation with another
/// class, which keeps the counted constraint envelope beside it: a message states one rule,
/// and a request that also broke a parameter constraint is refused for that parameter.
pub(super) fn repeated_version_stage_refusal(violations: &[Violation]) -> Option<Refused> {
    let repeated = violations.iter().all(|violation| {
        violation.kind == ViolationKind::UniqueItems
            && violation.path == ORDERED_VERSION_STAGES_PATH
    });
    (repeated && !violations.is_empty()).then(|| Refused {
        code: super::INVALID_REQUEST_EXCEPTION.to_string(),
        message: DUPLICATE_VERSION_STAGES.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A violation of the `uniqueItems` constraint on `path`.
    fn repeated(path: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::UniqueItems,
            value: None,
            sensitive: false,
        }
    }

    /// A violation of another constraint class on `path`.
    fn too_long(path: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::MaxLength(2),
            value: None,
            sensitive: false,
        }
    }

    /// RULE: a repeated staging label in the ordered stage list is the service's own modelled
    /// client error, worded as the rule; every other violation set keeps the counted
    /// constraint envelope.
    ///
    /// The rows differ along the CLASS of the violation, the member it is about, and whether
    /// the set mixes classes — the three things that decide which refusal a request earns.
    #[test]
    fn only_a_repeated_staging_label_is_the_services_own_refusal() {
        // (case, the violations the walk found, the message this layer states)
        let rows: Vec<(&str, Vec<Violation>, Option<&str>)> = vec![
            (
                "a repeated staging label",
                vec![repeated(ORDERED_VERSION_STAGES_PATH)],
                Some(DUPLICATE_VERSION_STAGES),
            ),
            (
                "a repeated element of another collection member",
                vec![repeated("tags")],
                None,
            ),
            (
                "another constraint on the same member",
                vec![too_long(ORDERED_VERSION_STAGES_PATH)],
                None,
            ),
            (
                "a repeated staging label beside another constraint",
                vec![
                    repeated(ORDERED_VERSION_STAGES_PATH),
                    too_long("sftpConfig.userSecretId"),
                ],
                None,
            ),
            ("no violation at all", Vec::new(), None),
        ];
        for (case, violations, expected) in rows {
            let stated = repeated_version_stage_refusal(&violations);
            let message = stated.as_ref().map(|refused| refused.message.as_str());
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
            if let Some(refused) = stated {
                assert_eq!(
                    refused.code,
                    super::super::INVALID_REQUEST_EXCEPTION,
                    "case {case:?}: expected the service's own error code, got {:?}",
                    refused.code
                );
            }
        }
    }
}
