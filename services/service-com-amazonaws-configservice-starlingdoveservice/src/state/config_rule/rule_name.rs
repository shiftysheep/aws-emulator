// SPDX-License-Identifier: CC0-1.0

//! What a value naming ONE Config rule has to be, and how Config refuses a value at a
//! member carrying one that is not.
//!
//! The model states the bound and leaves the character rule implicit:
//! `smithy_query(query="shape", shape="ConfigRuleName")` gives `@length(1, 128)` and
//! `@pattern("\\S")`, so all the model asks of the value is that it holds a non-whitespace
//! character inside the bound. The WIRE asks for more: a value at such a member is refused
//! as a malformed REQUEST unless it is written with the characters Config writes rule names
//! with ([`CONFIG_RULE_NAME_EXPRESSION`]) — a value carrying a dot, a colon, a slash,
//! interior or surrounding whitespace, or any other character outside that set is answered
//! with the request-validation refusal advertising that expression and never with the
//! operation's own "no such resource". So only a value the set admits reaches a LOOKUP at
//! all, and a value the set admits that nothing is held under is that operation's own
//! not-found. A rule name carried inside a request FILTER is held to the same rule, stated at
//! the position it was carried at ([`filter_config_rule_name_refusal`]), so a value outside
//! the set is a malformed request there too rather than a filter that selects nothing.
//!
//! The refusal below is the one request-validation refusal for that character rule: the
//! request boundary judges `@length` and `@pattern` as the MODEL declares them, which leaves
//! the character rule to this module, so a handler asks it before it resolves the name. It is
//! worded as AWS words a request-validation refusal — one clause naming the member, quoting
//! the value and advertising the expression — in the same envelope, through the same
//! renderer, as the boundary's own refusal of that member.
//!
//! Which expression the request BOUNDARY advertises for such a member is a property of the
//! OPERATION (`crate::service`'s `NON_BLANK_RULE_NAME_INPUTS`): the REMEDIATION surface
//! advertises the shape's own `@pattern`, in the whole-value spelling AWS publishes for it
//! (`crate::service`'s `CONFIG_RULE_NAME_EXPRESSION`), and a value that pattern ADMITS is then
//! judged against the character set below — two layers, two expressions, and a value broken
//! both ways never reaches the second. Every OTHER operation carrying a rule name advertises
//! the character set below at the boundary too, so for those one expression answers at both
//! layers and a caller is told the same rule whichever layer refused the value.

use ::aws_smithy_schema_server::constraints::path;
use ::smithy_server_runtime::{Violation, ViolationKind};

/// The model's own name for the member a request names ONE Config rule by
/// (`smithy_query(query="operation",
/// operation="DeleteConfigRule,GetCustomRulePolicy,PutExternalEvaluation")`: every one of
/// them declares it as `ConfigRuleName`).
const CONFIG_RULE_NAME_MEMBER: &str = "ConfigRuleName";

/// The model's own name for the member a request carries a FILTER naming one Config rule
/// inside (`smithy_query(query="shape", shape="ConfigRuleComplianceFilters")` is the
/// structure it targets, declared as `Filters` on the request).
const FILTERS_MEMBER: &str = "Filters";

/// The most characters a Config rule name carries: the member's own `@length` maximum
/// (`smithy_query(query="shape", shape="ConfigRuleName")` gives `@length(1, 128)`).
///
/// It is the bound of the NAME rather than of one member carrying it, so it is also the
/// bound the wire applies at a member this model targets at a narrower alias
/// (`crate::service`'s rule-name bound seam reads it from here).
pub const CONFIG_RULE_NAME_MAX_CHARS: i64 = 128;

/// The expression Config ADVERTISES wherever a value broke the `@pattern` of the shape a
/// Config rule name is carried in: the characters Config writes rule names with.
///
/// The model's own `@pattern` for that shape (`\S`) states no character set at all, and
/// RECORDED behaviour of a name carrying a character outside this set advertises the set
/// instead — wherever such a name travels, so one expression answers for the whole shape
/// rather than one per position it travels in.
///
/// It answers for THIS layer, and for the request BOUNDARY of every operation outside the
/// remediation surface (`crate::service`'s `NON_BLANK_RULE_NAME_INPUTS`). On that surface a
/// value the shape's own `@pattern` rejects — one with no non-whitespace character at all —
/// is refused at the boundary against that pattern, advertised in the whole-value spelling
/// AWS publishes for it (`crate::service`'s `CONFIG_RULE_NAME_EXPRESSION`), and never reaches
/// the set below.
pub const CONFIG_RULE_NAME_EXPRESSION: &str = "[A-Za-z0-9_-]+";

/// The requirement `name` breaks, or `None` when it breaks none of them: longer than the
/// `@length` maximum, or written with a character outside the set Config writes rule names
/// with ([`CONFIG_RULE_NAME_EXPRESSION`]).
///
/// The expression is read here rather than compiled: `[A-Za-z0-9_-]+` admits exactly the
/// ASCII letters, the ASCII digits, the underscore and the hyphen, one or more of them, which
/// IS this reading of it — so no expression has to be compiled per request to say so, and an
/// EMPTY value satisfies no such run. A value past the bound is stated for its LENGTH alone:
/// the bound is a measure of the value the character rule is then read over.
fn broken_requirement(name: &str) -> Option<ViolationKind> {
    let held = i64::try_from(name.chars().count()).unwrap_or(i64::MAX);
    if held > CONFIG_RULE_NAME_MAX_CHARS {
        return Some(ViolationKind::MaxLength(CONFIG_RULE_NAME_MAX_CHARS));
    }
    if name.is_empty() || !name.chars().all(is_a_rule_name_character) {
        return Some(ViolationKind::Pattern(
            CONFIG_RULE_NAME_EXPRESSION.to_string(),
        ));
    }
    None
}

/// Whether `character` is one of the characters a Config rule name is written with: the set
/// [`CONFIG_RULE_NAME_EXPRESSION`] states.
fn is_a_rule_name_character(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '_' || character == '-'
}

/// Whether `name` is a value that names a Config rule: written with the characters Config
/// writes rule names with, inside the member's `@length` maximum.
pub fn is_config_rule_name(name: &str) -> bool {
    broken_requirement(name).is_none()
}

/// The refusal a member carrying a Config rule name answers `name` with, or `None` when
/// `name` names a rule ([`is_config_rule_name`]) — which every value the request boundary
/// admitted does.
///
/// AWS's envelope over the clauses the value broke: the value the request carried, the
/// member it carried it at — the lowerCamel path the protocol boundary reports that member
/// by ([`path::member`]) — and the requirement it failed. Both the clauses and the envelope
/// are rendered by the framework and `services/common`, the two places that own that
/// wording, so this refusal reads exactly like the boundary's refusal of the same member.
///
/// The quoted value is the one the caller sent, VERBATIM, padding and all: that quoted
/// text is the only place the refusal reports the rejected input back.
pub fn config_rule_name_refusal(name: &str) -> Option<String> {
    refusal_at(&path::member(CONFIG_RULE_NAME_MEMBER), name)
}

/// The refusal the rule-name member of a request FILTER answers `name` with, or `None` when
/// `name` names a rule ([`is_config_rule_name`]).
///
/// The same rule and the same wording as [`config_rule_name_refusal`] — a rule name is held to
/// the characters Config writes one with wherever it travels — stated at the position the
/// value was carried at: the filter member, then the name inside it, as the protocol boundary
/// spells that position for the very same member ([`path::join`] over [`path::member`]).
pub fn filter_config_rule_name_refusal(name: &str) -> Option<String> {
    let position = path::join(&[
        path::member(FILTERS_MEMBER),
        path::member(CONFIG_RULE_NAME_MEMBER),
    ]);
    refusal_at(&position, name)
}

/// AWS's envelope over the one clause `name` broke at `position`, or `None` when it broke
/// none: the one wording both positions a rule name is judged at state it with.
fn refusal_at(position: &str, name: &str) -> Option<String> {
    let clause = Violation {
        path: position.to_string(),
        kind: broken_requirement(name)?,
        value: Some(name.to_string()),
        sensitive: false,
    }
    .message();
    ::service_common::validation_message::envelope_over(&[clause])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A value names a Config rule exactly when it is written with the characters Config
    /// writes rule names with, inside the member's `@length` maximum.
    #[test]
    fn a_rule_name_is_written_with_the_characters_config_writes_one_with() {
        // Admitted rows differ along WHAT the value is written with: letters, both cases,
        // digits, the underscore, the hyphen, one character of each kind, and the longest
        // name the member's own `@length` admits (128).
        let longest = "x".repeat(128);
        for value in [
            "rule",
            "Rule",
            "RULE1",
            "s3-bucket-versioning-enabled",
            "rule_with_underscores",
            "0",
            "a-b_c-1",
            "-",
            "_",
            longest.as_str(),
        ] {
            assert!(
                is_config_rule_name(value),
                "case {value:?}: expected a value the character rule admits"
            );
            let refusal = config_rule_name_refusal(value);
            assert!(
                refusal.is_none(),
                "case {value:?}: a value the character rule admits is not refused, got \
                 {refusal:?}"
            );
        }

        // Refused rows differ along HOW the value misses the rule: no character at all,
        // whitespace only, interior and surrounding whitespace, a dot, a slash, the ARN of a
        // rule sent where its name belongs, a non-ASCII letter, and one character past the
        // `@length` maximum — which is stated for its length rather than its characters.
        let past_the_bound = "y".repeat(129);
        let off_the_set = format!(
            "Member must satisfy regular expression pattern: {CONFIG_RULE_NAME_EXPRESSION}"
        );
        for (value, requirement) in [
            ("", off_the_set.clone()),
            (" ", off_the_set.clone()),
            ("   ", off_the_set.clone()),
            ("\t\n", off_the_set.clone()),
            ("my rule", off_the_set.clone()),
            (" rule ", off_the_set.clone()),
            ("norule.dotted", off_the_set.clone()),
            ("rule/one", off_the_set.clone()),
            (
                "arn:aws:config:us-west-2:000000000000:config-rule/config-rule-abc123",
                off_the_set.clone(),
            ),
            ("r\u{e8}gle", off_the_set.clone()),
            (
                past_the_bound.as_str(),
                format!("Member must have length less than or equal to {CONFIG_RULE_NAME_MAX_CHARS}"),
            ),
        ] {
            assert!(
                !is_config_rule_name(value),
                "case {value:?}: expected no rule name"
            );
            let refusal = config_rule_name_refusal(value)
                .unwrap_or_else(|| panic!("case {value:?}: expected a refusal"));
            assert_eq!(
                refusal,
                format!(
                    "1 validation error detected: Value '{value}' at 'configRuleName' failed \
                     to satisfy constraint: {requirement}"
                ),
                "case {value:?}: expected AWS's envelope over the one clause, got {refusal:?}"
            );
        }
    }

    /// The clause names the member by the lowerCamel path the boundary reports, read off
    /// the model's own member name rather than spelled a second time.
    #[test]
    fn the_clause_names_the_member_the_boundary_reports() {
        assert_eq!(
            path::member(CONFIG_RULE_NAME_MEMBER),
            "configRuleName",
            "expected the lowerCamel path spelling of {CONFIG_RULE_NAME_MEMBER:?}"
        );
    }

    /// A rule name carried inside a request FILTER is held to the same character rule, and
    /// the clause names the position it was carried at.
    #[test]
    fn a_rule_name_inside_a_filter_is_held_to_the_same_rule() {
        // Rows differ along HOW the value leaves the set, as above, plus the values the set
        // admits — which earn no refusal at the filter either.
        for value in [" ", "my rule", " rule ", "norule.dotted", "rule/one"] {
            let refusal = filter_config_rule_name_refusal(value)
                .unwrap_or_else(|| panic!("case {value:?}: expected a refusal"));
            assert_eq!(
                refusal,
                format!(
                    "1 validation error detected: Value '{value}' at 'filters.configRuleName' \
                     failed to satisfy constraint: Member must satisfy regular expression \
                     pattern: {CONFIG_RULE_NAME_EXPRESSION}"
                ),
                "case {value:?}: expected the clause to name the filter position, got \
                 {refusal:?}"
            );
        }
        for value in ["rule", "a-b_c-1", "RULE1"] {
            let refusal = filter_config_rule_name_refusal(value);
            assert!(
                refusal.is_none(),
                "case {value:?}: a value the character rule admits is not refused at the \
                 filter either, got {refusal:?}"
            );
        }
    }
}
