// SPDX-License-Identifier: CC0-1.0

//! The modelled member constraints this service judges ITSELF, and the two
//! sentences the API answers a broken one with.
//!
//! WHY A MEMBER IS JUDGED HERE RATHER THAN AT THE BOUNDARY. The framework's
//! validating walk runs before any handler and states one clause per violation
//! ([`crate::service`] words the envelope), but what it can say about a violation
//! is fixed: it reports the ONE bound the value crossed, it never reports the
//! length of the value it refused, and the answer it renders carries `message`
//! alone — the pre-handler refusal has no `fieldList` to fill. Two classes of
//! member need more than that, so each is taken off the walk (`skip_validation`
//! in `crate::ops::types`) and judged here, in the one place the sentence for
//! each class is written:
//!
//! 1. A `@sensitive` member, whose value may not be echoed back. The API reports
//!    the LENGTH of the submitted value in its place, together with the member's
//!    whole declared range ([`length_refusal`]).
//! 2. A member that NAMES a resource of this service — one whose type the model
//!    restricts to an identifier alphabet. A value outside that type's own
//!    constraints is not described clause by clause at all: the API answers the
//!    fixed summary with one `fieldList` entry naming the member
//!    ([`identifier_refusal`]).
//!
//! Each shape's bounds and alphabet are written out below from the model, with
//! the `smithy_query` that reads them, because `skip_validation` takes a member's
//! constraint traits off its schema — the walk that no longer judges the member
//! also no longer carries what to judge it by.

use crate::ops::InvalidInput;

/// The reason the `fieldList` entry of an identifier refusal carries. Entirely
/// fixed text: the summary ([`crate::ops::INVALID_INPUT_MESSAGE`]) says a
/// parameter is not valid and this entry says which, and neither of them
/// describes the value.
pub const INVALID_FORMAT: &str = "Invalid format.";

/// The inclusive `@length` bounds a member declares, as the model writes them.
///
/// Both bounds are optional because the model declares them separately: the
/// requirement a refusal states names exactly the bounds the member HAS, which is
/// what makes the accepted range readable off the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Length {
    /// `@length`'s `min`, when the member declares one.
    pub min: Option<usize>,
    /// `@length`'s `max`, when the member declares one.
    pub max: Option<usize>,
}

impl Length {
    /// A member bounded at both ends, which every member judged here is.
    pub const fn between(min: usize, max: usize) -> Self {
        Self {
            min: Some(min),
            max: Some(max),
        }
    }

    /// Whether `length` characters satisfy these bounds.
    pub fn admits(&self, length: usize) -> bool {
        self.min.is_none_or(|min| length >= min) && self.max.is_none_or(|max| length <= max)
    }

    /// The requirement half of the clause: the whole declared range when the
    /// member is bounded at both ends, and the one bound it has otherwise.
    ///
    /// A member bounded at both ends states BOTH, so a caller reads the accepted
    /// range off the refusal instead of learning one end of it per attempt — and
    /// a member whose minimum is `0` can say so, which a one-sided sentence
    /// cannot.
    pub fn requirement(&self) -> String {
        match (self.min, self.max) {
            (Some(min), Some(max)) => {
                format!("Member must have length between {min} and {max}, inclusive")
            }
            (None, Some(max)) => format!("Member must have length less than or equal to {max}"),
            (Some(min), None) => format!("Member must have length greater than or equal to {min}"),
            // A member with no bound at all is never refused for its length, so
            // this states the only true thing left to say about one.
            (None, None) => "Member must have a length".to_string(),
        }
    }
}

/// What a refusal MEASURED about a value whose own text may not be echoed: how
/// long the value was, and the constraint its length or its form broke.
///
/// It travels ON the refusal ([`crate::ops::InvalidInput::measured`]) because the
/// clause NAMES the member inside its text: a check written for one element of a
/// list or one request of a batch is re-rooted by the walk that found it, and the
/// sentence is composed again from the member's final pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Measured {
    /// The value's length, against the `@length` it broke.
    Length {
        /// The submitted value's length in characters.
        length: usize,
        /// The bounds it is outside.
        bounds: Length,
    },
    /// The value's length, against the `@pattern` its form broke. A `@sensitive`
    /// member reports its length here too: the subject of the clause is the one
    /// thing about the value that may be stated, whichever constraint it failed.
    Form {
        /// The submitted value's length in characters.
        length: usize,
        /// The pattern the value's form does not satisfy, as the model writes it.
        pattern: &'static str,
    },
}

impl Measured {
    /// This refusal as the clause it states about the member at `pointer`.
    pub fn clause(&self, pointer: &str) -> String {
        let (length, requirement) = match self {
            Self::Length { length, bounds } => (*length, bounds.requirement()),
            Self::Form { length, pattern } => (
                *length,
                format!("Member must satisfy regular expression pattern: {pattern}"),
            ),
        };
        format!("Value with length {length} at '{pointer}' failed to satisfy constraint: {requirement}")
    }
}

/// One clause of a constraint refusal: the member as a JSON pointer rooted at the
/// request body, the length of the value it carried, and the requirement that
/// length broke — and NOTHING of the value itself, which a `@sensitive` member
/// may not echo back.
pub fn length_clause(pointer: &str, length: usize, bounds: Length) -> String {
    Measured::Length { length, bounds }.clause(pointer)
}

/// The envelope a refusal of broken constraints states its clauses in: the clause
/// count, a PERIOD, then the clauses.
///
/// The ONE place this service words that envelope, so a refusal the framework's
/// walk raised ([`crate::service`]) and one a handler raised from the checks here
/// read as the same answer. `None` when there is nothing to state.
pub fn validation_envelope(clauses: &[String]) -> Option<String> {
    match clauses {
        [] => None,
        [only] => Some(one_clause_envelope(only)),
        many => Some(format!(
            "{} validation errors detected. {}",
            many.len(),
            many.join("; ")
        )),
    }
}

/// [`validation_envelope`] for the one clause a single broken constraint states,
/// which every check here raises: the count is known, so there is nothing to
/// count and no empty case to answer for.
pub fn one_clause_envelope(clause: &str) -> String {
    format!("1 validation error detected. {clause}")
}

/// The refusal of a `@sensitive` member whose value is outside `bounds` — `None`
/// when it is inside them, so a caller reads it as `if let Some(invalid) = …`.
///
/// The exception this becomes states the clause as its `message`, inside the
/// envelope, AND names the member in `fieldList` with the same clause: the
/// sentence is what a client matching the API's text reads, and the entry is what
/// a client mapping the failure back to a request member reads.
///
/// `pointer` must be whole — rooted at the request body — because the clause
/// NAMES the member inside the sentence: re-rooting the refusal afterwards
/// ([`crate::ops::InvalidInput::within`]) moves only the entry's path and would
/// leave the sentence addressing a member the request has not got.
pub fn length_refusal(pointer: &str, value: &str, bounds: Length) -> Option<InvalidInput> {
    measured_refusal(pointer, value.chars().count(), bounds)
}

/// [`length_refusal`] for a member whose length is already measured: a string's
/// character count, or a collection's entry count, which `@length` bounds the same
/// way.
pub fn measured_refusal(pointer: &str, length: usize, bounds: Length) -> Option<InvalidInput> {
    if bounds.admits(length) {
        return None;
    }
    Some(refusal(pointer, Measured::Length { length, bounds }))
}

/// The refusal of a `@sensitive` member whose value does not satisfy the
/// `@pattern` its type declares — `None` when `admits` says the form is one the
/// pattern accepts.
///
/// `pattern` is the pattern as the MODEL writes it, which the clause states, and
/// `admits` is this crate's one reading of that form; both are named together at
/// the call site so the sentence cannot state a pattern the check does not apply.
pub fn form_refusal(
    pointer: &str,
    value: &str,
    pattern: &'static str,
    admits: fn(&str) -> bool,
) -> Option<InvalidInput> {
    if admits(value) {
        return None;
    }
    Some(refusal(
        pointer,
        Measured::Form {
            length: value.chars().count(),
            pattern,
        },
    ))
}

/// The refusal `measured` states about the member at `pointer`: the clause as the
/// exception's `message`, inside the envelope, and the same clause as the
/// `fieldList` entry's reason.
fn refusal(pointer: &str, measured: Measured) -> InvalidInput {
    let clause = measured.clause(pointer);
    let message = one_clause_envelope(&clause);
    InvalidInput {
        measured: Some(measured),
        ..InvalidInput::new(pointer, clause).worded(message)
    }
}

/// A type this service's model restricts to an identifier alphabet: the bounds
/// and the characters a value of it may carry.
///
/// A member of such a type NAMES a resource, and the API refuses a value outside
/// the type with the fixed summary rather than with a clause describing it, so
/// the whole type travels together — every operation taking a member of this type
/// judges it by the same bounds and the same alphabet.
#[derive(Debug, Clone, Copy)]
pub struct Identifier {
    /// The type's `@length`.
    bounds: Length,
    /// Whether the type's `@pattern` admits a character.
    admits: fn(char) -> bool,
}

/// `^[a-zA-Z0-9-/_]*$`: the alphabet the identifier types of a policy store and
/// the resources inside it are restricted to.
fn slashed_identifier_character(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '/' | '_')
}

/// That alphabet's `@pattern` as the MODEL writes it, for the one class of
/// member whose refusal states the pattern rather than the fixed format summary
/// ([`form_refusal`]).
pub const SLASHED_IDENTIFIER_PATTERN: &str = "^[a-zA-Z0-9-/_]*$";

/// Whether `value` is a form [`SLASHED_IDENTIFIER_PATTERN`] admits — this
/// crate's one reading of that pattern, named beside the pattern itself so a
/// clause cannot state a pattern the check does not apply.
pub fn slashed_identifier_form(value: &str) -> bool {
    value.chars().all(slashed_identifier_character)
}

/// `^[a-zA-Z0-9-]*$`: the alphabet an identity source's id is restricted to,
/// which admits neither `/` nor `_`.
fn dashed_identifier_character(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-'
}

impl Identifier {
    /// `PolicyStoreId`: `@length` 1..200, `@pattern ^[a-zA-Z0-9-/_]*$`
    /// (`smithy_query(query="shape", shape="PolicyStoreId")`). The alphabet
    /// admits `/`, which is what lets the member carry the documented
    /// `policy-store-alias/<name>` reference as well as a store id.
    pub const POLICY_STORE_ID: Self = Self {
        bounds: Length::between(1, 200),
        admits: slashed_identifier_character,
    };

    /// `Alias`: `@length` 0..150, `@pattern ^[a-zA-Z0-9-/_]*$`
    /// (`smithy_query(query="shape", shape="Alias")`).
    pub const ALIAS: Self = Self {
        bounds: Length::between(0, 150),
        admits: slashed_identifier_character,
    };

    /// `PolicyId`: `@length` 1..200, `@pattern ^[a-zA-Z0-9-/_]*$`
    /// (`smithy_query(query="shape", shape="PolicyId")`).
    pub const POLICY_ID: Self = Self {
        bounds: Length::between(1, 200),
        admits: slashed_identifier_character,
    };

    /// `PolicyTemplateId`: `@length` 1..200, `@pattern ^[a-zA-Z0-9-/_]*$`
    /// (`smithy_query(query="shape", shape="PolicyTemplateId")`).
    pub const POLICY_TEMPLATE_ID: Self = Self {
        bounds: Length::between(1, 200),
        admits: slashed_identifier_character,
    };

    /// `IdentitySourceId`: `@length` 1..200, `@pattern ^[a-zA-Z0-9-]*$`
    /// (`smithy_query(query="shape", shape="IdentitySourceId")`).
    pub const IDENTITY_SOURCE_ID: Self = Self {
        bounds: Length::between(1, 200),
        admits: dashed_identifier_character,
    };

    /// Whether `value` is a well-formed value of this type.
    fn admits_value(&self, value: &str) -> bool {
        self.bounds.admits(value.chars().count()) && value.chars().all(self.admits)
    }

    /// The `@length` this type declares, for the class of member whose refusal
    /// states that range in its clause rather than the fixed format summary
    /// ([`measured_refusal`]) — so such a member is still bounded by its own
    /// modelled type and no second copy of the figures exists.
    pub const fn bounds(&self) -> Length {
        self.bounds
    }
}

/// The refusal of an identifier member whose value is outside its own type —
/// `None` when the type admits it.
///
/// `member` is the member's NAME, which is the whole of the `path` this class of
/// refusal reports: the answer is the fixed summary plus one entry saying that
/// member's format is wrong, and it describes neither the value nor the
/// constraint it broke. The `@length` and the `@pattern` are one class of failure
/// here — both mean the value is no identifier — so a store id that is too long
/// and one carrying a character the alphabet excludes answer alike.
pub fn identifier_refusal(member: &str, value: &str, identifier: Identifier) -> Option<InvalidInput> {
    if identifier.admits_value(value) {
        return None;
    }
    Some(InvalidInput::new(member, INVALID_FORMAT))
}

/// The modelled `ValidationException` for the first identifier member of a
/// request that is no identifier — `None` when every one of them is well formed.
///
/// Every operation taking an identifier member reaches this ONE reading, so the
/// status, the summary and the `fieldList` entry are identical whichever
/// operation read the member, and an operation taking several (a policy inside a
/// store) judges them in the order the model declares them.
pub fn invalid_identifiers<'members>(
    members: impl IntoIterator<Item = (&'members str, &'members str, Identifier)>,
) -> Option<crate::ops::types::ValidationException> {
    let invalid = members
        .into_iter()
        .find_map(|(member, value, identifier)| identifier_refusal(member, value, identifier))?;
    Some(crate::ops::validation_exception([invalid]))
}

/// The member NAMES an identifier refusal reports, each paired with the type the
/// model declares for it, so no reading can judge a member by another member's
/// type. The name is the whole of the `path` the refusal carries: this class of
/// refusal names the MEMBER, where a refusal of a value inside the request's
/// payload names a pointer into the body ([`crate::ops::paths`]).
pub mod members {
    use super::Identifier;

    /// `policyStoreId`, on every operation that takes one.
    pub fn policy_store(value: &str) -> (&'static str, &str, Identifier) {
        ("policyStoreId", value, Identifier::POLICY_STORE_ID)
    }

    /// `aliasName`, on every operation that takes a policy store alias.
    pub fn alias_name(value: &str) -> (&'static str, &str, Identifier) {
        ("aliasName", value, Identifier::ALIAS)
    }

    /// `policyId`.
    pub fn policy(value: &str) -> (&'static str, &str, Identifier) {
        ("policyId", value, Identifier::POLICY_ID)
    }

    /// `policyTemplateId`.
    pub fn policy_template(value: &str) -> (&'static str, &str, Identifier) {
        ("policyTemplateId", value, Identifier::POLICY_TEMPLATE_ID)
    }

    /// `identitySourceId`.
    pub fn identity_source(value: &str) -> (&'static str, &str, Identifier) {
        ("identitySourceId", value, Identifier::IDENTITY_SOURCE_ID)
    }
}

/// The `@length` of each `@sensitive` member this service judges itself, read off
/// the model.
pub mod sensitive {
    use super::Length;

    /// `ClientId`, the element type of every `clientIds` list: `@length` 1..255
    /// (`smithy_query(query="shape", shape="ClientIds")`).
    pub const CLIENT_ID: Length = Length::between(1, 255);

    /// `ClientIds` itself, the list: `@length` 0..1000 entries
    /// (`smithy_query(query="shape", shape="ClientIds")`). The list's elements
    /// are `@sensitive`, so no element of it may be echoed either and its own
    /// refusal reports the entry COUNT.
    pub const CLIENT_IDS: Length = Length::between(0, 1000);

    /// `EntityType`: `@length` 1..200 (`smithy_query(query="shape",
    /// shape="EntityIdentifier")`).
    pub const ENTITY_TYPE: Length = Length::between(1, 200);

    /// `EntityId`: `@length` 1..612 (`smithy_query(query="shape",
    /// shape="EntityIdentifier")`).
    pub const ENTITY_ID: Length = Length::between(1, 612);

    /// `ActionType`: `@length` 1..200 (`smithy_query(query="shape",
    /// shape="ActionIdentifier")`).
    pub const ACTION_TYPE: Length = Length::between(1, 200);

    /// `ActionType`'s `@pattern`, as the model writes it
    /// (`smithy_query(query="shape", shape="ActionIdentifier")`) — the only
    /// `@sensitive` member of this API whose pattern restricts the form rather
    /// than admitting anything (`^.*$`), so it is the only one a refusal of the
    /// FORM is stated for. The form itself is read by this crate's one reading of
    /// it, [`crate::state::cedar::is_action_entity_type`].
    pub const ACTION_TYPE_PATTERN: &str = "^Action$|^.+::Action$";

    /// Whether `value` is a form `ACTION_TYPE_PATTERN` admits.
    ///
    /// `.` admits no newline and `$` is the end of the value, so a value carrying
    /// a line break satisfies neither alternative; what is left is exactly the
    /// form an action's entity type has.
    pub fn action_type_form(value: &str) -> bool {
        !value.contains('\n') && crate::state::cedar::is_action_entity_type(value)
    }

    /// `ActionId`: `@length` 1..512 (`smithy_query(query="shape",
    /// shape="ActionIdentifier")`).
    pub const ACTION_ID: Length = Length::between(1, 512);

    /// `StaticPolicyDescription`: `@length` 0..150 (`smithy_query(query="shape",
    /// shape="StaticPolicyDefinition")`). Its minimum is `0`, so a refusal that
    /// could only report a maximum would never state the real range.
    pub const STATIC_POLICY_DESCRIPTION: Length = Length::between(0, 150);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the requirement a broken `@length` states names the member's WHOLE
    /// declared range when it is bounded at both ends, and the single bound it
    /// has otherwise — so the clause reports the accepted range rather than the
    /// one end the value happened to cross.
    ///
    /// The rows span which bounds a member declares and which end the value
    /// crossed, including a minimum of `0` (a member the one-sided sentence
    /// cannot describe) and a value exactly on each published bound.
    #[test]
    fn a_length_clause_states_the_whole_declared_range() {
        struct Row {
            case: &'static str,
            bounds: Length,
            value: String,
            clause: Option<&'static str>,
        }
        let rows = [
            Row {
                case: "one character past a two-sided maximum",
                bounds: Length::between(1, 255),
                value: "c".repeat(256),
                clause: Some(
                    "Value with length 256 at '/clientIds/0' failed to satisfy constraint: \
                     Member must have length between 1 and 255, inclusive",
                ),
            },
            Row {
                case: "exactly on the maximum",
                bounds: Length::between(1, 255),
                value: "c".repeat(255),
                clause: None,
            },
            Row {
                case: "exactly on the minimum",
                bounds: Length::between(1, 255),
                value: "c".to_string(),
                clause: None,
            },
            Row {
                case: "below a two-sided minimum",
                bounds: Length::between(1, 255),
                value: String::new(),
                clause: Some(
                    "Value with length 0 at '/clientIds/0' failed to satisfy constraint: \
                     Member must have length between 1 and 255, inclusive",
                ),
            },
            Row {
                case: "past a maximum whose minimum is zero",
                bounds: Length::between(0, 150),
                value: "d".repeat(151),
                clause: Some(
                    "Value with length 151 at '/clientIds/0' failed to satisfy constraint: \
                     Member must have length between 0 and 150, inclusive",
                ),
            },
            Row {
                case: "a maximum alone",
                bounds: Length {
                    min: None,
                    max: Some(2),
                },
                value: "abc".to_string(),
                clause: Some(
                    "Value with length 3 at '/clientIds/0' failed to satisfy constraint: \
                     Member must have length less than or equal to 2",
                ),
            },
            Row {
                case: "a minimum alone",
                bounds: Length {
                    min: Some(2),
                    max: None,
                },
                value: "a".to_string(),
                clause: Some(
                    "Value with length 1 at '/clientIds/0' failed to satisfy constraint: \
                     Member must have length greater than or equal to 2",
                ),
            },
            Row {
                case: "a multi-byte value is measured in characters",
                bounds: Length::between(1, 3),
                value: "\u{e9}\u{e9}\u{e9}\u{e9}".to_string(),
                clause: Some(
                    "Value with length 4 at '/clientIds/0' failed to satisfy constraint: \
                     Member must have length between 1 and 3, inclusive",
                ),
            },
        ];

        for Row {
            case,
            bounds,
            value,
            clause,
        } in rows
        {
            let refusal = length_refusal("/clientIds/0", &value, bounds);
            match clause {
                None => assert!(
                    refusal.is_none(),
                    "case {case:?}: expected the bounds to admit the value, got {refusal:?}"
                ),
                Some(expected) => {
                    let refusal =
                        refusal.unwrap_or_else(|| panic!("case {case:?}: expected a refusal"));
                    assert_eq!(
                        refusal.reason, expected,
                        "case {case:?}: expected the fieldList entry to carry the clause"
                    );
                    assert_eq!(
                        refusal.message.as_deref(),
                        Some(format!("1 validation error detected. {expected}").as_str()),
                        "case {case:?}: expected the clause inside the envelope as the message"
                    );
                    assert_eq!(
                        refusal.path, "/clientIds/0",
                        "case {case:?}: expected the refusal to address the member"
                    );
                    // A value long enough to be recognisable in the text is not in
                    // it: the clause reports how long the value was, never what it
                    // was. (A one-character value is a substring of the sentence's
                    // own words, so only the long rows carry this assertion.)
                    assert!(
                        value.chars().count() < 20 || !refusal.reason.contains(value.as_str()),
                        "case {case:?}: expected the clause to report the length rather than the \
                         value, got {:?}",
                        refusal.reason
                    );
                }
            }
        }
    }

    /// RULE: a member of an identifier type is admitted exactly when its value is
    /// inside that type's own `@length` and carries only characters its
    /// `@pattern` admits; anything else is the one fixed refusal, whichever of
    /// the two it broke.
    ///
    /// The rows span both identifier alphabets this service declares, each bound
    /// of each type's range and one value past it, and a character each alphabet
    /// excludes — none of them the value the recorded request carried.
    #[test]
    fn an_identifier_is_admitted_only_inside_its_own_type() {
        struct Row {
            case: &'static str,
            identifier: Identifier,
            value: String,
            admitted: bool,
        }
        let rows = [
            Row {
                case: "a store id of ordinary shape",
                identifier: Identifier::POLICY_STORE_ID,
                value: "PSEXAMPLEabcdefg111111".to_string(),
                admitted: true,
            },
            Row {
                case: "a store id carrying the documented alias path",
                identifier: Identifier::POLICY_STORE_ID,
                value: "policy-store-alias/finance_reports".to_string(),
                admitted: true,
            },
            Row {
                case: "a store id exactly at its maximum",
                identifier: Identifier::POLICY_STORE_ID,
                value: "s".repeat(200),
                admitted: true,
            },
            Row {
                case: "a store id one character past its maximum",
                identifier: Identifier::POLICY_STORE_ID,
                value: "s".repeat(201),
                admitted: false,
            },
            Row {
                case: "an empty store id, below its minimum of one",
                identifier: Identifier::POLICY_STORE_ID,
                value: String::new(),
                admitted: false,
            },
            Row {
                case: "a store id carrying a dot, which the alphabet excludes",
                identifier: Identifier::POLICY_STORE_ID,
                value: "PSEXAMPLE.abcdef".to_string(),
                admitted: false,
            },
            Row {
                case: "an empty alias name, whose minimum is zero",
                identifier: Identifier::ALIAS,
                value: String::new(),
                admitted: true,
            },
            Row {
                case: "an alias name exactly at its maximum",
                identifier: Identifier::ALIAS,
                value: "a".repeat(150),
                admitted: true,
            },
            Row {
                case: "an alias name one character past its maximum",
                identifier: Identifier::ALIAS,
                value: "a".repeat(151),
                admitted: false,
            },
            Row {
                case: "an alias name carrying a space",
                identifier: Identifier::ALIAS,
                value: "policy-store-alias/two words".to_string(),
                admitted: false,
            },
            Row {
                case: "a policy id of ordinary shape",
                identifier: Identifier::POLICY_ID,
                value: "PSEXAMPLEpolicy1".to_string(),
                admitted: true,
            },
            Row {
                case: "a template id carrying an underscore",
                identifier: Identifier::POLICY_TEMPLATE_ID,
                value: "template_1".to_string(),
                admitted: true,
            },
            Row {
                case: "an identity source id of ordinary shape",
                identifier: Identifier::IDENTITY_SOURCE_ID,
                value: "ISEXAMPLEabcdef".to_string(),
                admitted: true,
            },
            Row {
                case: "an identity source id carrying an underscore, which its \
                       own alphabet excludes",
                identifier: Identifier::IDENTITY_SOURCE_ID,
                value: "IS_EXAMPLE".to_string(),
                admitted: false,
            },
            Row {
                case: "an identity source id carrying a slash, which its own \
                       alphabet excludes",
                identifier: Identifier::IDENTITY_SOURCE_ID,
                value: "policy-store-alias/one".to_string(),
                admitted: false,
            },
        ];

        for Row {
            case,
            identifier,
            value,
            admitted,
        } in rows
        {
            let (member, _, _) = members::policy_store(&value);
            let refusal = identifier_refusal(member, &value, identifier);
            assert_eq!(
                refusal.is_none(),
                admitted,
                "case {case:?}: expected admitted={admitted}, got {refusal:?}"
            );
            if let Some(refusal) = refusal {
                assert_eq!(
                    (refusal.path.as_str(), refusal.reason.as_str()),
                    (member, INVALID_FORMAT),
                    "case {case:?}: expected the member named with the fixed reason"
                );
                assert!(
                    refusal.message.is_none(),
                    "case {case:?}: expected the fixed summary, got {:?}",
                    refusal.message
                );
            }
        }

        // The summary a refusal carries is the fixed one, and the entry names the
        // member rather than a pointer into the request body.
        let refused = invalid_identifiers([members::alias_name("policy-store-alias/bad.name")])
            .expect("a dotted alias name is no alias");
        assert_eq!(refused.message, crate::ops::INVALID_INPUT_MESSAGE);
        assert_eq!(
            refused
                .field_list
                .as_ref()
                .map(|fields| fields
                    .iter()
                    .map(|field| (field.path.as_str(), field.message.as_str()))
                    .collect::<Vec<_>>()),
            Some(vec![("aliasName", INVALID_FORMAT)]),
            "expected one entry naming the member, got {:?}",
            refused.field_list
        );
    }

    /// RULE: a `@sensitive` member whose value does not satisfy the `@pattern`
    /// its type declares is refused with the LENGTH it measured in place of the
    /// value — the same subject a broken bound states, because the value is what
    /// may not be echoed whichever constraint it failed — and with the pattern as
    /// the model writes it.
    ///
    /// The rows span both alternatives the pattern admits (the bare form and a
    /// qualified one, including a multi-segment namespace) and the ways a value
    /// misses them (another type name, the separator with no namespace, the name
    /// without the separator, the wrong case, and a line break, which neither
    /// alternative admits).
    #[test]
    fn a_form_refusal_states_the_length_and_the_pattern() {
        let admitted = ["Action", "PhotoApp::Action", "My::Photo::App::Action"];
        for value in admitted {
            let refusal = form_refusal(
                "/action/actionType",
                value,
                sensitive::ACTION_TYPE_PATTERN,
                sensitive::action_type_form,
            );
            assert!(
                refusal.is_none(),
                "case {value:?}: expected the pattern to admit the form, got {refusal:?}"
            );
        }

        let refused = [
            "PhotoApp::Widget",
            "::Action",
            "PhotoApp:Action",
            "ActionType",
            "action",
            "",
            "My\nApp::Action",
        ];
        for value in refused {
            let refusal = form_refusal(
                "/action/actionType",
                value,
                sensitive::ACTION_TYPE_PATTERN,
                sensitive::action_type_form,
            )
            .unwrap_or_else(|| panic!("case {value:?}: expected a refusal"));
            let expected = format!(
                "Value with length {} at '/action/actionType' failed to satisfy constraint: \
                 Member must satisfy regular expression pattern: {}",
                value.chars().count(),
                sensitive::ACTION_TYPE_PATTERN
            );
            assert_eq!(
                refusal.reason, expected,
                "case {value:?}: expected the clause to state the length and the pattern"
            );
            assert_eq!(
                refusal.message.as_deref(),
                Some(format!("1 validation error detected. {expected}").as_str()),
                "case {value:?}: expected the clause inside the envelope as the message"
            );
        }
    }

    /// RULE: the envelope states as many clauses as were found, counted and
    /// joined in one spelling however many there are.
    #[test]
    fn the_envelope_counts_the_clauses_it_states() {
        assert_eq!(validation_envelope(&[]), None);
        assert_eq!(
            validation_envelope(&["a".to_string()]),
            Some("1 validation error detected. a".to_string())
        );
        assert_eq!(
            validation_envelope(&["a".to_string(), "b".to_string()]),
            Some("2 validation errors detected. a; b".to_string())
        );
    }
}
