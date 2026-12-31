// SPDX-License-Identifier: CC0-1.0

//! The TRUSTED EXECUTION configuration a task definition is registered with, and the refusal an
//! isolation Amazon ECS does not serve earns.
//!
//! `TrustedExecutionConfiguration$isolationMode` is "the isolation mode for tasks that use this
//! task definition. The isolation mode determines how a task is isolated from other tasks on the
//! same Amazon EC2 instance", a required member of a configuration set "when you register a task
//! definition" — so a value naming no isolation Amazon ECS runs a task under names nothing the
//! registration could be stored with.
//!
//! RECORDED behaviour of `RegisterTaskDefinition`: that condition is answered as the client error
//! it is, in a sentence about the ISOLATION MODE — the value the request named and the modes this
//! API serves — rather than in the model's generic clause about a member's value set
//! ([`super::enum_value_message`]).
//!
//! WHICH launch type such a revision is validated against is the other half of this member's rule,
//! read where the launch types are derived ([`TaskDefinitionRecord::needs_trusted_execution`]).

use super::*;

/// The member a validation path steps into a trusted execution configuration at.
const TRUSTED_EXECUTION_MEMBER: &str = "trustedExecutionConfiguration";

/// The member of that configuration whose value is a closed set, as the API spells it — which is
/// also the name the sentence below states it under.
const ISOLATION_MODE_MEMBER: &str = "isolationMode";

/// The isolation modes Amazon ECS states as supported when it refuses one it does not serve, in
/// the order the recorded sentence lists them.
///
/// RECORDED behaviour: the sentence a refused `RegisterTaskDefinition` carries for this member
/// lists exactly these six, in this order — MORE modes than this service's own model publishes for
/// it (`smithy_query(query="shape", shape="com.amazonaws.ecs#IsolationMode")`: `SHARED`,
/// `ISOLATED_SANDBOX`, `CONFIDENTIAL_SANDBOX`, which are each among these). The generated value set
/// (`crate::ops::types::ISOLATION_MODE_VALUES`) is therefore not what the sentence states: a mode
/// this API serves and the model has yet to publish is still one the refusal names, and the test
/// below holds every published mode to be among them so the two cannot come to disagree.
const STATED_ISOLATION_MODES: [&str; 6] = [
    "SHARED",
    "EXCLUSIVE",
    "ISOLATED_PARTITION",
    "CONFIDENTIAL_PARTITION",
    "ISOLATED_SANDBOX",
    "CONFIDENTIAL_SANDBOX",
];

/// `ClientException$message` for a `trustedExecutionConfiguration` naming an isolation Amazon ECS
/// does not serve, or `None` when `member_path` names any other member.
///
/// The variable parts are the VALUE the request named, quoted back so the caller can see which of
/// its values was refused, and the modes this API serves ([`STATED_ISOLATION_MODES`]); everything
/// else is fixed text.
pub fn isolation_mode_value_message(member_path: &str, value: &str) -> Option<String> {
    let steps: Vec<&str> = member_path.split('.').collect();
    if !steps.contains(&TRUSTED_EXECUTION_MEMBER)
        || member_named(member_path) != ISOLATION_MODE_MEMBER
    {
        return None;
    }
    Some(format!(
        "An unsupported {ISOLATION_MODE_MEMBER} '{value}' was specified. Supported values for \
         {ISOLATION_MODE_MEMBER} are: [{}].",
        STATED_ISOLATION_MODES.join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the sentence is the isolation mode's own — it quotes the value the request named and
    /// states the modes this API serves — and no other member earns it.
    #[test]
    fn an_unsupported_isolation_is_stated_with_the_modes_the_api_serves() {
        // (case, the validation path, the value it carried, earns the sentence)
        let rows: &[(&str, &str, &str, bool)] = &[
            (
                "the isolation mode of a registration",
                "trustedExecutionConfiguration.isolationMode",
                "PRIVATE_SANDBOX",
                true,
            ),
            (
                "a mode spelled in another case",
                "trustedExecutionConfiguration.isolationMode",
                "shared",
                true,
            ),
            (
                "another member of the same configuration",
                "trustedExecutionConfiguration.attestationPolicy",
                "policy",
                false,
            ),
            (
                "a member of no trusted execution configuration",
                "networkMode",
                "awsvpc",
                false,
            ),
        ];
        for (case, path, value, stated) in rows {
            let actual = isolation_mode_value_message(path, value);
            let expected = stated.then(|| {
                format!(
                    "An unsupported isolationMode '{value}' was specified. Supported values for \
                     isolationMode are: [SHARED, EXCLUSIVE, ISOLATED_PARTITION, \
                     CONFIDENTIAL_PARTITION, ISOLATED_SANDBOX, CONFIDENTIAL_SANDBOX]."
                )
            });
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: every mode the MODEL publishes for the member is among the modes the sentence states,
    /// so the two cannot come to disagree about what the member serves.
    #[test]
    fn every_published_isolation_mode_is_stated() {
        let stated = isolation_mode_value_message(
            "trustedExecutionConfiguration.isolationMode",
            "PRIVATE_SANDBOX",
        )
        .expect("the isolation mode earns the sentence");
        for mode in crate::ops::types::ISOLATION_MODE_VALUES {
            assert!(
                STATED_ISOLATION_MODES.contains(mode),
                "case {mode:?}: expected the sentence to state the published mode, got {stated:?}"
            );
        }
    }
}
