// SPDX-License-Identifier: CC0-1.0

//! The identifier the monitor-side URIs of this service address a monitor by: its place in
//! the path, how the model constrains it, and the sentence this service refuses a name no
//! monitor can carry with.
//!
//! The rule that applies it — and what it means for a request — lives in
//! [`super::addressed_resource`], which this module states one half of.

use ::aws_smithy_schema_server::constraints::{validate, Violation};

use super::addressed_resource::AddressedIdentifier;

/// The first two path segments of every modelled URI that addresses one monitor by name:
/// this service's version segment and its monitor collection
/// (`/v20210603/Monitors/{MonitorName}`, from each such operation's `http.uri`).
const MONITOR_PATH: [&str; 2] = ["v20210603", "Monitors"];

/// The validation path of the `MonitorName` member, as the framework's constraint walk
/// spells one: the lowerCamel of the Smithy member name.
const MONITOR_NAME_PATH: &str = "monitorName";

/// Every constraint the model declares on a monitor's name that `name` fails.
///
/// The rule is read off the model rather than restated here: `MonitorName` targets
/// `ResourceName` wherever it appears in this model, so one member's schema carries the
/// constraints of all of them, and the framework's own constraint walk is what checks them.
fn monitor_name_violations(name: &str) -> Vec<Violation> {
    let addressed = crate::ops::types::GetMonitorInput {
        monitor_name: name.to_string(),
        linked_account_id: None,
    };
    validate(&addressed, crate::ops::types::GET_MONITOR_INPUT_SCHEMA)
}

/// The monitor's half of [`super::addressed_resource::RULES`].
pub const RULE: AddressedIdentifier = AddressedIdentifier {
    prefix: &MONITOR_PATH,
    member_path: MONITOR_NAME_PATH,
    violations: monitor_name_violations,
    message: crate::state::INVALID_MONITOR_NAME_MESSAGE,
};

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a name is unaddressable exactly when it carries a character the model's
    /// monitor-name pattern does not admit. The rows span the pattern's own character
    /// classes and a sample of what it excludes; a length bound is deliberately NOT this
    /// refusal, so a name past the modelled maximum is addressable here.
    #[test]
    fn only_a_character_outside_the_pattern_makes_a_name_unaddressable() {
        for (case, name, refused) in [
            ("lower-case letters", "probe", false),
            ("every admitted class", "Probe_9.a-b", false),
            ("one character", "x", false),
            ("at the modelled maximum length", &"m".repeat(255), false),
            (
                "one past the modelled maximum length",
                &"m".repeat(256),
                false,
            ),
            ("a tilde", "probe~x", true),
            ("a space", "probe x", true),
            ("a slash", "probe/x", true),
            ("a colon", "probe:x", true),
            ("a non-ASCII letter", "probé", true),
        ] {
            let violations = super::super::addressed_resource::unaddressable(&RULE, name);
            assert_eq!(
                !violations.is_empty(),
                refused,
                "case {case:?}: expected unaddressable={refused}, got {violations:?}"
            );
        }
    }
}
