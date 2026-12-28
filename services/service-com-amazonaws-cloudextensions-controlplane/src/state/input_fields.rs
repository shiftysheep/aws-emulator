// SPDX-License-Identifier: CC0-1.0

//! The constraints this service judges a request's own FIELDS against, and the refusal a
//! field that breaks one earns.
//!
//! The model states two different kinds of constraint, and this service answers them in two
//! different ways:
//!
//! * a constraint on a member the REQUEST NAMES — a label, a query parameter, a body member,
//!   a member of a structure inside one — is this service's own to judge, and it states the
//!   modelled `ValidationException` for it: the constant summary, the `reason` the shape
//!   requires, and one `fieldConstraint` naming the member's dotted path, the bound as this
//!   service writes it ([`LENGTH_NOTATION`], [`PATTERN_NOTATION`], [`RANGE_NOTATION`]) and
//!   the value the constraint evaluated. Each such member therefore carries
//!   `skip_validation` on its input shape in `crate::ops::types`, which takes the
//!   centralized request walk off it, and the operation applies the rule below instead.
//! * a constraint on the member shape INSIDE A COLLECTION (a map's values, a list's
//!   elements) stays with that walk, which reports it ahead of any handler;
//!   `crate::service` only re-words the clause it renders.
//!
//! Every rule here carries the bounds the model declares for that member's target shape, read
//! from the model with
//! `smithy_query(query="shape",shape="<Target>",model_path="services/service-com-amazonaws-cloudextensions-controlplane/smithy-model/com-amazonaws-cloudextensions-controlplane.json")`,
//! and the operations that apply it name it rather than spelling a bound of their own, so two
//! operations cannot judge one member differently. They are RESTATED here rather than read off
//! the generated schemas because `skip_validation` is what takes the walk off those members:
//! it drops exactly these constraint traits from the schema, so there is nothing left there to
//! read them from.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use crate::ops::types::*;

use super::{constraint_violation, validation_failure};

/// How a refusal writes a `@length` bound: `len(<min>,<max>)`, with the minimum a `@length`
/// without one declares (`0`, the smallest length Smithy's `@length` can bound).
const LENGTH_NOTATION: &str = "len";

/// How a refusal writes a `@pattern`: `regexp(<expression>)`, the expression exactly as the
/// model declares it, anchors included — a client that lifts it out of the refusal
/// re-validates against the expression the check itself used.
const PATTERN_NOTATION: &str = "regexp";

/// How a refusal writes a `@range` bound: `range(<min>,<max>)`, the counterpart of
/// [`LENGTH_NOTATION`] for a numeric member.
const RANGE_NOTATION: &str = "range";

/// A `@length` bound as the model declares it, with the minimum a declaration without one
/// states (`0`, the smallest length Smithy's `@length` can bound).
#[derive(Debug, Clone, Copy)]
pub struct LengthBound {
    /// The fewest characters the member admits.
    pub min: i64,
    /// The most characters it admits.
    pub max: i64,
}

/// The constraints the model declares on ONE member a request names, and the member path a
/// refusal states them at.
///
/// `@length` counts characters, as the model's `@length` does on a string.
#[derive(Debug, Clone, Copy)]
pub struct FieldRule {
    /// "The path of the field that failed validation, with nested members joined by dots."
    pub field: &'static str,
    /// The `@length` the member's target shape declares, or `None` where it declares none.
    pub length: Option<LengthBound>,
    /// The `@pattern` expression as the model writes it, or `None` where it declares none.
    pub pattern: Option<&'static str>,
    /// Whether the EMPTY string satisfies this member whatever [`Self::length`] and
    /// [`Self::pattern`] state.
    ///
    /// The model spells a CLEARABLE member as its own shape widened to admit the empty
    /// string (`ClearableDescription_256` beside `Description_256`), because that string is
    /// how a caller says "remove the value" rather than a value of its own. A refusal states
    /// the bound of the VALUE — the recorded refusal of an over-long description on an update
    /// names `len(1,256)`, the description's own bound and not the widened one — so the
    /// sentinel is admitted here instead of widening what the refusal states.
    pub admits_empty: bool,
    /// Whether a refusal about this member's PATTERN echoes the value it refused. False for
    /// a member whose value tells the caller nothing it does not already hold.
    pub echoes_value: bool,
}

impl FieldRule {
    /// A rule stating the bounds the model declares on this member's target shape.
    const fn new(
        field: &'static str,
        length: Option<LengthBound>,
        pattern: Option<&'static str>,
    ) -> Self {
        Self {
            field,
            length,
            pattern,
            admits_empty: false,
            echoes_value: true,
        }
    }

    /// This rule with the empty string admitted as the sentinel that CLEARS the member.
    const fn clearable(self) -> Self {
        Self {
            admits_empty: true,
            ..self
        }
    }

    /// This rule with the value half of its refusal withheld.
    const fn withholding(self) -> Self {
        Self {
            echoes_value: false,
            ..self
        }
    }

    /// The `fieldConstraint` `value` breaks, or `None` when it satisfies every bound.
    ///
    /// The bounds are applied in the order the request walk applies them — the length
    /// first, then the pattern — so one member reports the same constraint whichever layer
    /// judged it. A length refusal reports the LENGTH the check counted ("or its length when
    /// the constraint is len"); a pattern refusal reports the value itself.
    pub fn violation(&self, value: &str) -> Option<FieldConstraint> {
        if self.admits_empty && value.is_empty() {
            return None;
        }
        let counted = i64::try_from(value.chars().count()).unwrap_or(i64::MAX);
        if let Some(LengthBound { min, max }) = self.length {
            if counted < min || counted > max {
                return Some(constraint_violation(
                    self.field,
                    Some(&counted.to_string()),
                    &format!("{LENGTH_NOTATION}({min},{max})"),
                ));
            }
        }
        match self.pattern {
            Some(pattern) if !matches(pattern, value) => Some(constraint_violation(
                self.field,
                self.echoes_value.then_some(value),
                &format!("{PATTERN_NOTATION}({pattern})"),
            )),
            _ => None,
        }
    }

    /// [`Self::violation`] for a member the request may omit: an absent member breaks no
    /// constraint of its own.
    pub fn violation_in(&self, value: Option<&str>) -> Option<FieldConstraint> {
        self.violation(value?)
    }
}

/// The `@range` the model declares on ONE numeric member a request names.
#[derive(Debug, Clone, Copy)]
pub struct RangeRule {
    /// The member path a refusal states the range at.
    pub field: &'static str,
    /// The `@range` minimum.
    pub min: i32,
    /// The `@range` maximum.
    pub max: i32,
}

impl RangeRule {
    /// The `fieldConstraint` `value` breaks, or `None` when it is inside the range or the
    /// request omitted the member.
    pub fn violation_in(&self, value: Option<i32>) -> Option<FieldConstraint> {
        let value = value?;
        (value < self.min || value > self.max).then(|| {
            constraint_violation(
                self.field,
                Some(&value.to_string()),
                &format!("{RANGE_NOTATION}({},{})", self.min, self.max),
            )
        })
    }
}

/// The modelled `ValidationException` reporting every constraint `violations` holds, or
/// `None` when the request broke none.
///
/// A request breaking several of them is ONE refusal carrying one `fieldConstraint` per
/// member, which is what `errors` is ("A list of specific field-level validation errors").
pub fn field_refusal(violations: Vec<Option<FieldConstraint>>) -> Option<ValidationException> {
    let errors: Vec<ValidationError> = violations
        .into_iter()
        .flatten()
        .map(ValidationError::fieldConstraint)
        .collect();
    (!errors.is_empty()).then(|| validation_failure(errors))
}

/// Whether `value` satisfies the Smithy `@pattern` `expression`.
///
/// Smithy pattern semantics are a find rather than an anchored match, which is
/// `::regex::Regex::is_match`; every expression this module names is anchored by the model
/// itself. Compiled expressions are cached, so each compiles at most once per process, and
/// an expression that does not compile is treated as matching — a model this service cannot
/// read is never a reason to refuse a value a caller was entitled to send.
fn matches(expression: &'static str, value: &str) -> bool {
    static COMPILED: LazyLock<Mutex<HashMap<&'static str, ::regex::Regex>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));

    /// The cache, taken for a lookup and for an insert and never held across a compile or a
    /// match; poisoning is recovered from rather than propagated, since a compiled
    /// expression cannot be corrupted by a panic elsewhere.
    fn locked() -> std::sync::MutexGuard<'static, HashMap<&'static str, ::regex::Regex>> {
        COMPILED
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    let cached = locked().get(expression).cloned();
    if let Some(compiled) = cached {
        return compiled.is_match(value);
    }
    let Ok(compiled) = ::regex::Regex::new(expression) else {
        return true;
    };
    locked().entry(expression).or_insert_with(|| compiled.clone());
    compiled.is_match(value)
}

// The expressions the model declares, named once each because several members share one.

/// `Identifier`: "A value used to look up a resource. Accepts either the resource's id or
/// name", so its pattern is the union of the `Id` and `Name` productions.
const IDENTIFIER_PATTERN: &str = r"^([a-z0-9]{10,63}|[a-z][a-z0-9]+([_-][a-z0-9]+)*)$";

/// `Name`: a lowercase name with single separators between its parts.
const NAME_PATTERN: &str = r"^[a-z][a-z0-9]+([_-][a-z0-9]+)*$";

/// `Description_256`: text that "must not start with a space or contain control
/// characters".
const DESCRIPTION_PATTERN: &str = r"^[^ \p{Cc}][^\p{Cc}]*$";

/// `RoleArn`: the ARN of an IAM role.
const ROLE_ARN_PATTERN: &str = r"^arn:[a-z0-9-]+:iam:[a-z0-9-]*:[0-9]{0,12}:role/[a-zA-Z0-9/_+=,.@-]+$";

/// `ExtensionId`: "its namespace and name joined by a colon".
const EXTENSION_ID_PATTERN: &str = r"^[a-z0-9]{3,16}:[a-z][a-z0-9]+([_-][a-z0-9]+)*$";

/// `ClientToken`: printable ASCII.
const CLIENT_TOKEN_PATTERN: &str = r"^[!-~]+$";

/// `NextToken`: the alphabet this service's own tokens are written in.
const NEXT_TOKEN_PATTERN: &str = r"^[A-Za-z0-9_-]+$";

/// `SemanticVersion`: major.minor.patch, each segment without leading zeros.
const SEMANTIC_VERSION_PATTERN: &str =
    r"^(0|[1-9]\d{0,7})\.(0|[1-9]\d{0,7})\.(0|[1-9]\d{0,7})$";

/// `SemanticVersionSelector`: a version prefix, with the segments it leaves out spelled `x`,
/// `X`, `*` or omitted.
const VERSION_SELECTOR_PATTERN: &str =
    r"^(0|[1-9]\d{0,7})(\.[xX*](\.[xX*])?|\.(0|[1-9]\d{0,7})(\.([xX*]|0|[1-9]\d{0,7}))?)?$";

// The rules themselves, one per member path, each stating the bounds of the shape that
// member targets.

/// The `identifier` label of the profile- and entry-addressed operations (`Identifier`,
/// len 1..1011).
pub const IDENTIFIER: FieldRule = FieldRule::new(
    "identifier",
    Some(LengthBound { min: 1, max: 1011 }),
    Some(IDENTIFIER_PATTERN),
);

/// The `profileIdentifier` label of the entry operations (`Identifier`, len 1..1011).
pub const PROFILE_IDENTIFIER: FieldRule = FieldRule::new(
    "profileIdentifier",
    Some(LengthBound { min: 1, max: 1011 }),
    Some(IDENTIFIER_PATTERN),
);

/// The `name` a profile or an entry is created or renamed with (`Name`, len 2..32).
pub const NAME: FieldRule = FieldRule::new(
    "name",
    Some(LengthBound { min: 2, max: 32 }),
    Some(NAME_PATTERN),
);

/// The `name` a listing filters on (`String_1_32`, len 1..32, no pattern): a filter is
/// matched against stored names rather than being one.
pub const NAME_FILTER: FieldRule =
    FieldRule::new("name", Some(LengthBound { min: 1, max: 32 }), None);

/// The `description` of a create (`Description_256`, len 1..256).
pub const DESCRIPTION: FieldRule = FieldRule::new(
    "description",
    Some(LengthBound { min: 1, max: 256 }),
    Some(DESCRIPTION_PATTERN),
);

/// The `description` of an update (`ClearableDescription_256`), which admits the empty
/// string that removes the stored one and otherwise holds a description's own bound.
pub const CLEARABLE_DESCRIPTION: FieldRule = FieldRule::new(
    "description",
    Some(LengthBound { min: 1, max: 256 }),
    Some(DESCRIPTION_PATTERN),
)
.clearable();

/// The `clientToken` of a create (`ClientToken`, len 1..64).
pub const CLIENT_TOKEN: FieldRule = FieldRule::new(
    "clientToken",
    Some(LengthBound { min: 1, max: 64 }),
    Some(CLIENT_TOKEN_PATTERN),
);

/// The `extensionIdentifier` an entry binds (`ExtensionId`, len 6..49).
pub const EXTENSION_IDENTIFIER: FieldRule = FieldRule::new(
    "extensionIdentifier",
    Some(LengthBound { min: 6, max: 49 }),
    Some(EXTENSION_ID_PATTERN),
);

/// The `executionRole` an entry is created with (`RoleArn`, len 20..1011).
pub const EXECUTION_ROLE: FieldRule = FieldRule::new(
    "executionRole",
    Some(LengthBound { min: 20, max: 1011 }),
    Some(ROLE_ARN_PATTERN),
);

/// The `executionRole` an entry UPDATE sets (`ClearableRoleArn`), which admits the empty
/// string that removes the entry's own role — "so the profile's default applies" — and
/// otherwise holds a role ARN's own bound.
pub const CLEARABLE_EXECUTION_ROLE: FieldRule = FieldRule::new(
    "executionRole",
    Some(LengthBound { min: 20, max: 1011 }),
    Some(ROLE_ARN_PATTERN),
)
.clearable();

/// The `extensionDefaults.executionRole` a profile sets (`ClearableRoleArn`), which admits
/// the empty string that removes the stored default and otherwise holds a role ARN's own
/// bound.
pub const DEFAULT_EXECUTION_ROLE: FieldRule = FieldRule::new(
    "extensionDefaults.executionRole",
    Some(LengthBound { min: 20, max: 1011 }),
    Some(ROLE_ARN_PATTERN),
)
.clearable();

/// The `versionPolicy.versionSelector` an entry constrains its releases with
/// (`SemanticVersionSelector`, which declares no `@length`).
pub const VERSION_SELECTOR: FieldRule = FieldRule::new(
    "versionPolicy.versionSelector",
    None,
    Some(VERSION_SELECTOR_PATTERN),
);

/// The `extensionVersion` a catalog read asks for (`SemanticVersion`, which declares no
/// `@length`).
pub const EXTENSION_VERSION: FieldRule =
    FieldRule::new("extensionVersion", None, Some(SEMANTIC_VERSION_PATTERN));

/// The `versionSelector` a version listing filters its releases with
/// (`SemanticVersionSelector`, which declares no `@length`). The same production
/// [`VERSION_SELECTOR`] holds an entry's policy to, stated at the member path THIS request
/// names it at.
pub const VERSION_SELECTOR_FILTER: FieldRule =
    FieldRule::new("versionSelector", None, Some(VERSION_SELECTOR_PATTERN));

/// The `nextToken` a listing resumes from (`NextToken`, len 1..1024), whose value a refusal
/// withholds: a token is opaque, so echoing it tells the caller nothing it does not hold.
pub const NEXT_TOKEN: FieldRule = FieldRule::new(
    "nextToken",
    Some(LengthBound { min: 1, max: 1024 }),
    Some(NEXT_TOKEN_PATTERN),
)
.withholding();

/// The `maxResults` a listing asks for (`MaxResults`, range 1..100).
pub const MAX_RESULTS: RangeRule = RangeRule {
    field: "maxResults",
    min: 1,
    max: 100,
};

#[cfg(test)]
mod tests {
    use super::*;

    /// A length refusal names the bound in the service's own notation and reports the length
    /// the check counted, not the value.
    #[test]
    fn a_length_refusal_states_the_bound_and_the_length() {
        let value = "x".repeat(257);
        let violation = DESCRIPTION
            .violation(&value)
            .expect("a 257-character description is past the modelled maximum");
        assert_eq!(
            violation.field.as_deref(),
            Some("description"),
            "got {violation:?}"
        );
        assert_eq!(
            violation.constraint.as_deref(),
            Some("len(1,256)"),
            "got {violation:?}"
        );
        assert_eq!(violation.value.as_deref(), Some("257"), "got {violation:?}");
    }

    /// A pattern refusal names the expression the model declares and echoes the value it
    /// refused — unless the member is one whose value a refusal withholds.
    #[test]
    fn a_pattern_refusal_states_the_expression() {
        let violation = EXECUTION_ROLE
            .violation("arn:aws:iam::000000000000:user/not-a-role")
            .expect("a user ARN is not a role ARN");
        assert_eq!(
            violation.constraint.as_deref(),
            Some(&format!("regexp({ROLE_ARN_PATTERN})")[..]),
            "got {violation:?}"
        );
        assert_eq!(
            violation.value.as_deref(),
            Some("arn:aws:iam::000000000000:user/not-a-role"),
            "got {violation:?}"
        );

        let withheld = NEXT_TOKEN
            .violation("not a token")
            .expect("a space is outside the token alphabet");
        assert_eq!(withheld.value, None, "got {withheld:?}");
    }

    /// A value inside every bound breaks nothing, and an absent member breaks nothing
    /// either.
    #[test]
    fn a_value_inside_the_bounds_is_no_violation() {
        assert!(NAME.violation("audit-profile").is_none());
        assert!(NAME.violation_in(None).is_none());
        assert!(CLEARABLE_DESCRIPTION.violation("").is_none());
        assert!(MAX_RESULTS.violation_in(None).is_none());
        assert!(MAX_RESULTS.violation_in(Some(100)).is_none());
        assert!(MAX_RESULTS.violation_in(Some(0)).is_some());
    }
}
