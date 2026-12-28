// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS a refusal of the input: the `message` member of the
//! `ValidationException` a request that violates a modelled constraint is answered with.
//!
//! The envelope and every clause in it are the framework's own
//! (`::aws_smithy_schema_server::constraints`), which is where the sentence a constraint
//! violation states is written and where a `@sensitive` member's value is withheld from
//! it. This module owns the parts of that sentence the framework cannot derive: how a
//! `@pattern` is REPORTED, which member's rejected value that clause SHOWS, how a
//! member the request did not carry is named, and the order an enum's value set is listed
//! in.
//!
//! RULE 1 — the reported expression: a modelled `@pattern` is a FIND expression — the
//! value satisfies it when the expression matches anywhere in it — while the expression a
//! refusal reports is the WHOLE-VALUE form of that same constraint. So each outer anchor
//! the modelled pattern carries is dropped, and each one it lacks is replaced by [`ANY`]:
//!
//! * `^X$` is reported as `X`: under a whole-value match the anchors say nothing more.
//! * `X`, anchored at neither end, is reported as `.*X.*`: what the find expression
//!   admitted before and after the match is spelled out instead.
//! * a pattern anchored at one end only keeps that anchor's side and spells out the other.
//!
//! RULE 2 — the rejected value: a pattern clause of this service WITHHOLDS the value it
//! refused, naming the member alone, when the member holds an OPAQUE value — one whose
//! modelled pattern admits nothing but a run of a single character class, anchored at both
//! ends, so the constraint says only which characters the value is drawn from and nothing
//! about what it means (a generated resource identifier, a client token, a name) — on top of
//! the `@sensitive` members whose value the framework already withholds. A member whose
//! pattern STATES structure of its own — a literal prefix, an alternation, several terms, or
//! no anchoring at all — has a value a caller composed to a shape the constraint describes,
//! and that value is shown.
//!
//! RULE 3 — an ABSENT member: a clause about a member the request did not carry at all
//! names that member alone, because there is no value of it to state. (The members this
//! SERVICE requires though the model leaves them optional are checked by the handler that
//! takes them and worded there — `crate::state::domain_admission` — not here.)
//!
//! RULE 4 — every OTHER constraint: a clause about anything but a pattern — a length bound,
//! a value range, an enum value set, repeated items — states the requirement and the member
//! alone. The rejected value is NOT inlined, whatever the member and however the value was
//! rendered, so a collection and a number are reported the same way a string is. Two clauses
//! of this service show a value at all: a reported pattern (RULE 2), and the one
//! [`super::ranged_body_members`] words — the `@range` clause of an operation that states the
//! value it refused, which [`worded`] takes as the predicate it is handed rather than deciding
//! here, because WHICH operation was named is not something a refusal rendered from the
//! violations alone can tell.
//!
//! RULE 5 — the value set an enum clause LISTS: the values in the order the service states
//! them, which is the order the model declares its members except for the sets
//! [`STATED_VALUE_SETS`] declares — a set whose order the live wire states differently
//! from this checkout's model snapshot. Nothing is sorted: a set is listed, never
//! alphabetised.
//!
//! Applied wherever a DataZone refusal of the input is worded, so no two of them can
//! drift: [`reworded`], which this service hands
//! [`smithy_server_runtime::Service::override_refusal`] for every violation the request
//! boundary finds; [`worded`], which [`super::ranged_body_members`] calls for the one
//! operation-dependent clause above; and [`pattern_violation_message`], for the one pattern
//! the boundary cannot check itself — `FormTypeName` needs look-around, which the
//! boundary's regex engine does not offer, so `CreateFormType` checks that member in its own
//! handler and reports it through here.

use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};
use ::aws_smithy_schema_server::envelope;
use ::service_common::validation_message::{in_stated_enum_order, StatedEnumValueSets};
use ::smithy_server_runtime::{Refusal, Refused};

/// The error shape a refusal of the input names, as `x-amzn-errortype` carries it. It is
/// the code the framework already picks for this refusal, restated because a chosen
/// wording replaces the code and the message together.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// How "any run of characters" is spelled in a reported expression: what a FIND
/// expression admits on either side of its match, and a whole-value expression has to
/// state.
const ANY: &str = ".*";

/// The anchor a pattern carries at its start.
const ANCHOR_START: char = '^';

/// The anchor a pattern carries at its end.
const ANCHOR_END: char = '$';

/// What a character class opens with in a modelled pattern.
const CLASS_OPEN: char = '[';

/// What a character class closes with in a modelled pattern.
const CLASS_CLOSE: char = ']';

/// The escape a character class spells a literal `]` or a shorthand class with.
const ESCAPE: char = '\\';

/// The value sets this service LISTS in an order of its own: one row per enumerated type,
/// holding the values as this checkout's model snapshot declares them and the values as the
/// live DataZone wire states them, in the order it states them.
///
/// A row is matched as a SET rather than by the shape or the member that targets it
/// (`::service_common::validation_message::stated_enum_value_set`), so a clause about any
/// member of that enum — whichever operation takes it, in whatever binding carried the
/// value — lists the values this way, and a set no row names keeps the order the generated
/// value set carries, which is the order the model declares its members. Nothing is sorted
/// anywhere: an enum has an order and a refusal states it.
///
/// `TypesSearchScope` is the one set this snapshot and the wire disagree about:
/// `smithy_query(query="shape", shape="TypesSearchScope")` declares `ASSET_TYPE`,
/// `FORM_TYPE`, `LINEAGE_NODE_TYPE`, while a refusal of `SearchTypes`'s `searchScope` on the
/// live wire lists the lineage scope first.
const STATED_VALUE_SETS: &StatedEnumValueSets<'static> = &[(
    &["ASSET_TYPE", "FORM_TYPE", "LINEAGE_NODE_TYPE"],
    &["LINEAGE_NODE_TYPE", "ASSET_TYPE", "FORM_TYPE"],
)];

/// `modelled` as a refusal reports it: the whole-value form of the modelled find
/// expression (see the module docs).
#[must_use]
pub fn reported_pattern(modelled: &str) -> String {
    let (start_anchored, after_start) = match modelled.strip_prefix(ANCHOR_START) {
        Some(rest) => (true, rest),
        None => (false, modelled),
    };
    let (end_anchored, core) = match strip_end_anchor(after_start) {
        Some(rest) => (true, rest),
        None => (false, after_start),
    };
    let mut reported = String::with_capacity(core.len() + 2 * ANY.len());
    if !start_anchored {
        reported.push_str(ANY);
    }
    reported.push_str(core);
    if !end_anchored {
        reported.push_str(ANY);
    }
    reported
}

/// `pattern` without the end ANCHOR, or `None` when it carries none.
///
/// A trailing `$` the expression ESCAPES is the dollar CHARACTER, not the anchor, and a
/// character class is what escapes it — so it is counted rather than assumed: the `$` is
/// escaped when an odd number of backslashes immediately precedes it.
fn strip_end_anchor(pattern: &str) -> Option<&str> {
    let head = pattern.strip_suffix(ANCHOR_END)?;
    let escapes = head.chars().rev().take_while(|ch| *ch == '\\').count();
    if escapes % 2 == 0 {
        Some(head)
    } else {
        None
    }
}

/// Whether a pattern clause WITHHOLDS the value it refused: so for a member whose modelled
/// pattern, anchored at both ends, admits nothing but a run of ONE character class, and so
/// not for one whose pattern states structure of its own (RULE 2).
///
/// Decided from the MODEL, so it holds for every member so constrained, wherever the member
/// arrives and whichever operation takes it.
fn withholds_value(modelled_pattern: &str) -> bool {
    let Some(core) = modelled_pattern
        .strip_prefix(ANCHOR_START)
        .and_then(strip_end_anchor)
    else {
        return false;
    };
    // What follows the class is the repetition of it, or nothing at all when the pattern
    // admits a single character.
    after_one_character_class(core).is_some_and(|rest| rest.is_empty() || is_repetition(rest))
}

/// What follows the ONE character class `core` opens with, or `None` when `core` does not
/// open with a class or that class is never closed.
///
/// A `]` the class ESCAPES is the bracket CHARACTER rather than the class's end, so the
/// escapes are followed rather than assumed.
fn after_one_character_class(core: &str) -> Option<&str> {
    let inner = core.strip_prefix(CLASS_OPEN)?;
    let mut escaped = false;
    for (offset, character) in inner.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match character {
            ESCAPE => escaped = true,
            CLASS_CLOSE => return Some(&inner[offset + character.len_utf8()..]),
            _ => {}
        }
    }
    None
}

/// Whether `quantifier` repeats the term before it and states nothing else — `{n}`, `{n,}`,
/// `{n,m}`, `+` or `*` — which is all an opaque value's pattern carries beyond its
/// character class.
fn is_repetition(quantifier: &str) -> bool {
    if quantifier == "+" || quantifier == "*" {
        return true;
    }
    let Some(bounds) = quantifier
        .strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'))
    else {
        return false;
    };
    let mut parts = bounds.split(',');
    let least = parts.next().unwrap_or_default();
    let most = parts.next();
    if parts.next().is_some() {
        return false;
    }
    let digits = |text: &str| !text.is_empty() && text.chars().all(|ch| ch.is_ascii_digit());
    // An exact count (`{n}`) states no upper bound, and an open one (`{n,}`) leaves it
    // empty; both are repetitions.
    digits(least) && most.is_none_or(|most| most.is_empty() || digits(most))
}

/// One `@pattern` violation as this service reports it: the member it names, the pattern
/// in the form RULE 1 reports, and the value only when there is one to show.
///
/// `shown_value` is `None` for a `@sensitive` member, whose value a refusal withholds, and
/// a value RULE 2 withholds is dropped here — either way no value is left to show, which is
/// also what marks the violation sensitive, so the framework's clause names the member
/// alone rather than reporting the value as `null` (the way it reports a member that was
/// absent).
fn pattern_violation(
    member: &str,
    modelled_pattern: &str,
    shown_value: Option<&str>,
) -> Violation {
    let shown = shown_value.filter(|_| !withholds_value(modelled_pattern));
    Violation {
        path: member.to_string(),
        kind: ViolationKind::Pattern(reported_pattern(modelled_pattern)),
        value: shown.map(str::to_string),
        sensitive: shown.is_none(),
    }
}

/// The whole `message` of the refusal of ONE member that violates `modelled_pattern`: the
/// framework's validation envelope over the one clause [`pattern_violation`] describes.
///
/// For the pattern the request boundary cannot check itself; everything the boundary DOES
/// check is reworded by [`reworded`] instead, from the violations the boundary found.
#[must_use]
pub fn pattern_violation_message(
    member: &str,
    modelled_pattern: &str,
    shown_value: Option<&str>,
) -> String {
    // One violation always renders, so the envelope is never absent here.
    envelope(&[pattern_violation(member, modelled_pattern, shown_value)]).unwrap_or_default()
}

/// The whole `message` of the refusal of ONE member whose value is outside its modelled
/// `@length`: the framework's validation envelope over the clause it states for the bound
/// that was missed, with the member named alone.
///
/// `least` is the bound a value shorter than it misses and `most` the one a longer value
/// misses; the clause is about the bound the value is outside, so exactly one of them is
/// passed by a caller that has measured the value. RULE 4's reading of a non-pattern clause
/// applies: it names the member and the requirement and withholds the value, so a length
/// refusal this service makes for a shape the request boundary cannot check reads exactly as
/// one the boundary makes for a shape it can.
#[must_use]
pub fn length_violation_message(member: &str, least: Option<i64>, most: Option<i64>) -> String {
    let kind = match (least, most) {
        (Some(least), _) => ViolationKind::MinLength(least),
        (None, Some(most)) => ViolationKind::MaxLength(most),
        // A caller that names no bound at all describes no length violation; the member is
        // still reported, as the required-member clause reports one.
        (None, None) => ViolationKind::MissingRequiredMember,
    };
    // One violation always renders, so the envelope is never absent here.
    envelope(&[Violation {
        path: member.to_string(),
        kind,
        value: None,
        sensitive: true,
    }])
    .unwrap_or_default()
}

/// Whether the clause the framework states for `violation` INLINES the value it refused —
/// which is what RULE 4 drops.
fn states_the_rejected_value(violation: &Violation) -> bool {
    !violation.sensitive && violation.value.is_some()
}

/// One clause about a constraint other than a pattern, as this service states it: the
/// requirement and the member alone (RULES 3 and 4), with an enum's value set in the order
/// this service lists it (RULE 5).
///
/// No value is left to show, which is also what marks the violation sensitive, so the
/// framework's clause names the member alone rather than reporting the value as `null`.
fn member_alone(violation: &Violation) -> Violation {
    let stated = in_stated_enum_order(violation, STATED_VALUE_SETS);
    Violation {
        path: stated.path,
        kind: stated.kind,
        value: None,
        sensitive: true,
    }
}

/// Whether `violation` is one of the clauses the rules above word, so a refusal carrying it
/// is restated here rather than left as the framework states it: a reported `@pattern`
/// (RULES 1 and 2), a clause that inlines the value it refused (RULES 3 and 4) or an enum
/// value set listed in an order this service does not state (RULE 5).
fn worded_here(violation: &Violation) -> bool {
    match &violation.kind {
        ViolationKind::Pattern(_) => true,
        // An absent member carries no value, and the framework reports that absence as the
        // `null` token RULE 3 drops.
        ViolationKind::MissingRequiredMember => !violation.sensitive,
        // A set this service lists in an order of its own is restated even when the clause
        // states no value: the order moved, which is what the result reads back.
        ViolationKind::EnumValue(_) => {
            states_the_rejected_value(violation)
                || in_stated_enum_order(violation, STATED_VALUE_SETS).kind != violation.kind
        }
        _ => states_the_rejected_value(violation),
    }
}

/// The whole `message` of a refusal this service words from `violations`, with
/// `states_its_value` naming the clauses that KEEP the value they refused — the one
/// exception to RULE 4, which [`super::ranged_body_members`] owns because it needs the
/// operation the request named.
///
/// Every other clause is worded exactly as [`reworded`] words it, so the two renderings of
/// one violation cannot drift: a pattern in whole-value form with an opaque member's value
/// withheld (RULES 1 and 2), and the member alone for everything else (RULES 3, 4 and 5).
#[must_use]
pub fn worded(
    violations: &[Violation],
    states_its_value: &dyn Fn(&Violation) -> bool,
) -> Option<Refused> {
    let reported: Vec<Violation> = violations
        .iter()
        .map(|violation| match &violation.kind {
            ViolationKind::Pattern(modelled) => pattern_violation(
                &violation.path,
                modelled,
                // A member the framework marked `@sensitive` keeps its value withheld
                // whatever its pattern states, so the marking is carried through rather
                // than re-derived from the pattern alone.
                violation
                    .value
                    .as_deref()
                    .filter(|_| !violation.sensitive),
            ),
            // A clause that states the value it refused keeps it exactly as the request
            // carried it; only the value set an enum lists is restated (RULE 5).
            _ if states_its_value(violation) => in_stated_enum_order(violation, STATED_VALUE_SETS),
            // RULES 3, 4 and 5: every clause but a pattern's names the member alone.
            _ => member_alone(violation),
        })
        .collect();
    Some(Refused {
        code: VALIDATION_EXCEPTION.to_string(),
        message: envelope(&reported)?,
    })
}

/// How this service states a refusal the framework made before any handler ran, or `None`
/// to keep the framework's own wording.
///
/// Only the clauses the rules above word are this service's to state, so a refusal carrying
/// none of them is left entirely alone; one carrying any is restated clause for clause
/// through the framework's own envelope, with every pattern in whole-value form (RULE 1),
/// the value of an opaque member withheld (RULE 2), an absent member named alone (RULE 3),
/// every other clause stating no value at all (RULE 4) and an enum's value set in the order
/// this service lists it (RULE 5).
#[must_use]
pub fn reworded(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    if !violations.iter().any(worded_here) {
        return None;
    }
    // This seam is handed the violations and nothing else, so no clause rendered here can
    // state which operation was named: every one of them names the member alone (RULE 4).
    // The clause that does state its value is worded by [`super::ranged_body_members`], ahead
    // of this seam, where the operation is known.
    worded(violations, &|_| false)
}

#[cfg(test)]
mod tests {
    use super::{pattern_violation_message, reported_pattern, reworded};
    use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};
    use ::smithy_server_runtime::Refusal;

    /// RULE: a modelled pattern is reported in whole-value form — each outer anchor it
    /// carries dropped, each one it lacks spelled out as `.*`.
    ///
    /// The rows are the modelled patterns of this service's own members, differing along
    /// what the rule generalises over: anchored at both ends, anchored at neither, and
    /// (the rule's remaining case, which no member of this model declares) anchored at one
    /// end only. SOURCE for every modelled pattern below:
    /// `smithy_query(query="shape", shape="AccountPoolName,DomainId,AwsRegion,FormTypeName,GroupIdentifier")`.
    #[test]
    fn a_modelled_pattern_is_reported_as_its_whole_value_form() {
        let rows: &[(&str, &str, &str)] = &[
            ("AccountPoolName", r"^[\w -]+$", r"[\w -]+"),
            (
                "DomainId",
                r"^dzd[-_][a-zA-Z0-9_-]{1,36}$",
                r"dzd[-_][a-zA-Z0-9_-]{1,36}",
            ),
            (
                "AwsRegion",
                r"^[a-z]{2}-[a-z]{4,10}-\d$",
                r"[a-z]{2}-[a-z]{4,10}-\d",
            ),
            // Alternatives anchored one by one: only the OUTERMOST anchors are the
            // expression's own, so the `$` and `^` inside the alternation stay.
            (
                "FormTypeName",
                r"^(amazon.datazone.)?(?![0-9_])\w+$|^_\w*[a-zA-Z0-9]\w*$",
                r"(amazon.datazone.)?(?![0-9_])\w+$|^_\w*[a-zA-Z0-9]\w*",
            ),
            // Anchored at neither end, so both sides are spelled out.
            (
                "GroupIdentifier",
                r"(^([0-9a-f]{10}-|)[A-Fa-f0-9]{8}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{12}$|[\p{L}\p{M}\p{S}\p{N}\p{P}\t\n\r  ]+)",
                r".*(^([0-9a-f]{10}-|)[A-Fa-f0-9]{8}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{12}$|[\p{L}\p{M}\p{S}\p{N}\p{P}\t\n\r  ]+).*",
            ),
            // The rule's remaining cases, which this model declares for no member: one
            // outer anchor only, and a trailing dollar CHARACTER, which is escaped and so
            // is not an anchor at all.
            ("anchored at the start only", r"^[0-9]+", r"[0-9]+.*"),
            ("anchored at the end only", r"[0-9]+$", r".*[0-9]+"),
            ("a trailing escaped dollar", r"^[0-9]+\$", r"[0-9]+\$.*"),
        ];

        for (case, modelled, expected) in rows {
            let actual = reported_pattern(modelled);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE 2: the reported pattern reaches the message, and whether the offending value is
    /// shown is decided by the member — a `@sensitive` member's value is withheld, so is an
    /// opaque resource identifier's, and the clause then names the member alone.
    ///
    /// The rows differ along what decides that: the kind of member, how its modelled
    /// pattern is built, and whether a value was handed in at all. SOURCE for every modelled
    /// pattern below: `smithy_query(query="shape",
    /// shape="AccountPoolName,DomainId,NotebookRunId,EnvironmentProfileId,GroupIdentifier")`.
    #[test]
    fn a_pattern_refusal_names_the_member_and_shows_only_a_value_it_may_show() {
        for (case, member, modelled, shown, expected) in [
            (
                "a sensitive member",
                "name",
                r"^[\w -]+$",
                None,
                r"1 validation error detected: Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [\w -]+",
            ),
            (
                "a member whose value is shown",
                "domainIdentifier",
                r"^dzd[-_][a-zA-Z0-9_-]{1,36}$",
                Some("dzd_bad.id"),
                r"1 validation error detected: Value 'dzd_bad.id' at 'domainIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: dzd[-_][a-zA-Z0-9_-]{1,36}",
            ),
            (
                "an empty value, which is still a value",
                "groupIdentifier",
                r"(a|b)",
                Some(""),
                r"1 validation error detected: Value '' at 'groupIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: .*(a|b).*",
            ),
            // An opaque resource identifier: a value IS handed in and is still withheld,
            // so the clause names the member alone.
            (
                "an opaque identifier whose value was handed in",
                "identifier",
                r"^[a-zA-Z0-9_-]{1,36}$",
                Some("run.with.dots"),
                r"1 validation error detected: Value at 'identifier' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_-]{1,36}",
            ),
            (
                "an opaque identifier admitting the empty string",
                "environmentProfileIdentifier",
                r"^[a-zA-Z0-9_-]{0,36}$",
                Some("profile.with.dots"),
                r"1 validation error detected: Value at 'environmentProfileIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_-]{0,36}",
            ),
        ] {
            let actual = pattern_violation_message(member, modelled, shown);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: only a refusal carrying a clause the rules above word is this service's to
    /// state — every other refusal keeps the framework's own wording, which is what `None`
    /// asks for. A clause that already states the member alone, and whose value set is
    /// already listed as this service lists it, is such a refusal: there is nothing left to
    /// restate.
    #[test]
    fn a_refusal_this_service_does_not_word_keeps_the_frameworks_wording() {
        for (case, refusal) in [
            (
                "a length bound of a member whose value is already withheld",
                Refusal::Invalid(vec![Violation {
                    path: "requestReason".to_string(),
                    kind: ViolationKind::MaxLength(4096),
                    value: None,
                    sensitive: true,
                }]),
            ),
            (
                "an absent member the framework already names alone",
                Refusal::Invalid(vec![Violation {
                    path: "name".to_string(),
                    kind: ViolationKind::MissingRequiredMember,
                    value: None,
                    sensitive: true,
                }]),
            ),
            (
                "an enum value set already listed the way this service lists it",
                Refusal::Invalid(vec![Violation {
                    path: "status".to_string(),
                    kind: ViolationKind::EnumValue(vec![
                        "ACTIVE".to_string(),
                        "INACTIVE".to_string(),
                    ]),
                    value: None,
                    sensitive: true,
                }]),
            ),
            ("an unauthenticated caller", Refusal::Unauthenticated),
        ] {
            let chosen = reworded(&refusal);
            assert!(
                chosen.is_none(),
                "case {case:?}: expected the framework's wording, got {chosen:?}"
            );
        }
    }

    /// RULE 3: a clause about a member the request did not carry names that member alone —
    /// there is no value of it to state, so the clause carries no value token either.
    ///
    /// The rows differ along where the absent member sits: a member of the input, and a
    /// member of a structure nested inside it, whose path names the way in.
    #[test]
    fn an_absent_member_is_named_alone() {
        for (case, path) in [
            ("a member of the input", "notebookIdentifier"),
            ("a member of a nested structure", "forms.1.member.content"),
        ] {
            let refusal = Refusal::Invalid(vec![Violation {
                path: path.to_string(),
                kind: ViolationKind::MissingRequiredMember,
                value: None,
                sensitive: false,
            }]);
            let chosen = reworded(&refusal).expect("an absent member is reworded");
            let expected = format!(
                "1 validation error detected: Value at '{path}' failed to satisfy constraint: \
                 Member must not be null"
            );
            assert_eq!(
                chosen.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                chosen.message
            );
        }
    }

    /// RULE: a refusal carrying SEVERAL violations keeps every clause and its order, with
    /// each reported pattern in whole-value form — the envelope counts what it states.
    #[test]
    fn every_clause_of_a_multi_violation_refusal_is_restated() {
        let refusal = Refusal::Invalid(vec![
            Violation {
                path: "name".to_string(),
                kind: ViolationKind::Pattern(r"^[\w -]+$".to_string()),
                value: None,
                sensitive: true,
            },
            Violation {
                path: "description".to_string(),
                kind: ViolationKind::MaxLength(2048),
                value: None,
                sensitive: true,
            },
        ]);
        let chosen = reworded(&refusal).expect("a refusal reporting a pattern is reworded");
        let expected = "2 validation errors detected: Value at 'name' failed to satisfy \
                        constraint: Member must satisfy regular expression pattern: [\\w -]+; \
                        Value at 'description' failed to satisfy constraint: Member must have \
                        length less than or equal to 2048";
        assert_eq!(
            chosen.message, expected,
            "expected {expected:?}, got {:?}",
            chosen.message
        );
        assert_eq!(
            chosen.code, "ValidationException",
            "a chosen wording replaces the code too, got {:?}",
            chosen.code
        );
    }

    /// RULE 2, decided from the MODELLED pattern alone: a pattern that is one character
    /// class and its repetition, anchored at both ends, constrains an opaque value and its
    /// rejected value is withheld; a pattern stating structure of its own is not.
    ///
    /// The rows differ along how the pattern is built — which class it repeats, how the
    /// repetition is written, what surrounds it and how it is anchored. SOURCE for each
    /// modelled pattern a shape is named for: `smithy_query(query="shape",
    /// shape="NotebookRunId,EnvironmentProfileId,ClientToken,AccountPoolName,DomainId,AwsRegion,GroupIdentifier,AssetTypeIdentifier")`.
    #[test]
    fn only_an_opaque_values_pattern_withholds_the_value_it_refused() {
        let rows: &[(&str, &str, bool)] = &[
            ("NotebookRunId", r"^[a-zA-Z0-9_-]{1,36}$", true),
            (
                "EnvironmentProfileId, admitting empty",
                r"^[a-zA-Z0-9_-]{0,36}$",
                true,
            ),
            ("ClientToken", r"^[\x21-\x7E]+$", true),
            ("AccountPoolName", r"^[\w -]+$", true),
            // The remaining ways one repetition of a class is written, which this model
            // spells for no member: an exact count, an open bound, and zero or more.
            ("an exact count", r"^[a-zA-Z0-9_-]{36}$", true),
            ("an open upper bound", r"^[a-zA-Z0-9_-]{1,}$", true),
            ("zero or more", r"^[a-zA-Z0-9_-]*$", true),
            ("a single character of a class", r"^[a-zA-Z0-9_-]$", true),
            // A class that ESCAPES the bracket character is still one class.
            ("an escaped bracket in the class", r"^[a-z\]]+$", true),
            // Structure of its own: a literal prefix, an alternation, look-around, more
            // than one term, or no anchoring at all.
            ("DomainId", r"^dzd[-_][a-zA-Z0-9_-]{1,36}$", false),
            ("AwsRegion", r"^[a-z]{2}-[a-z]{4,10}-\d$", false),
            ("AssetTypeIdentifier", r"^(?!\.)[\w\.]*\w$", false),
            (
                "GroupIdentifier, anchored at neither end",
                r"(^([0-9a-f]{10}-|)[A-Fa-f0-9]{8}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{12}$|[\p{L}\p{M}\p{S}\p{N}\p{P}\t\n\r  ]+)",
                false,
            ),
            ("the class twice", r"^[a-zA-Z0-9_-]{1,36}[a-zA-Z0-9_-]$", false),
            (
                "the class anchored at one end only",
                r"^[a-zA-Z0-9_-]{1,36}",
                false,
            ),
            ("a literal, which is no class at all", r"^MANUAL$", false),
        ];

        for (case, modelled, withheld) in rows {
            let actual = super::withholds_value(modelled);
            assert_eq!(
                actual, *withheld,
                "case {case:?}: expected withholding to be {withheld:?}, got {actual:?}"
            );
        }
    }

    /// RULE 2 over the violations the request boundary itself found: the value of a member
    /// the framework did NOT mark sensitive is withheld all the same when the member holds
    /// an opaque value, kept when the pattern states structure of its own, and withheld
    /// whatever the pattern states when the framework DID mark the member sensitive — and
    /// the rest of the clause is untouched in every case.
    #[test]
    fn a_boundary_refusal_withholds_an_opaque_values_value() {
        for (case, path, modelled, rejected, sensitive, expected) in [
            (
                "an opaque identifier in a path label",
                "identifier",
                r"^[a-zA-Z0-9_-]{1,36}$",
                "run.with.dots",
                false,
                r"1 validation error detected: Value at 'identifier' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_-]{1,36}",
            ),
            (
                "an opaque identifier in the body",
                "notebookIdentifier",
                r"^[a-zA-Z0-9_-]{1,36}$",
                "notebook.with.dots",
                false,
                r"1 validation error detected: Value at 'notebookIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_-]{1,36}",
            ),
            (
                "an opaque token",
                "clientToken",
                r"^[\x21-\x7E]+$",
                "token with spaces",
                false,
                r"1 validation error detected: Value at 'clientToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [\x21-\x7E]+",
            ),
            (
                "a member whose pattern states structure of its own",
                "domainIdentifier",
                r"^dzd[-_][a-zA-Z0-9_-]{1,36}$",
                "dzd_bad.scope",
                false,
                r"1 validation error detected: Value 'dzd_bad.scope' at 'domainIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: dzd[-_][a-zA-Z0-9_-]{1,36}",
            ),
            // The same structured pattern on a member the framework marked SENSITIVE: the
            // marking decides it, so the value stays withheld.
            (
                "a sensitive member whose pattern states structure of its own",
                "typeName",
                r"^(amazon.datazone.)?(?![0-9_])\w+$|^_\w*[a-zA-Z0-9]\w*$",
                "0badformtype",
                true,
                r"1 validation error detected: Value at 'typeName' failed to satisfy constraint: Member must satisfy regular expression pattern: (amazon.datazone.)?(?![0-9_])\w+$|^_\w*[a-zA-Z0-9]\w*",
            ),
        ] {
            let refusal = Refusal::Invalid(vec![Violation {
                path: path.to_string(),
                kind: ViolationKind::Pattern(modelled.to_string()),
                value: Some(rejected.to_string()),
                sensitive,
            }]);
            let chosen = reworded(&refusal).expect("a refusal reporting a pattern is reworded");
            assert_eq!(
                chosen.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                chosen.message
            );
        }
    }

    /// RULE 4: a clause about any constraint but a pattern states the requirement and the
    /// member alone — the value it refused is not inlined, however the framework rendered
    /// it.
    ///
    /// The rows differ along what the rule generalises over: which constraint was broken,
    /// which bound of it, what kind of value broke it (a string, a number, a collection
    /// whose rendering is a count), and where the member sits. SOURCE for each constraint
    /// named: `smithy_query(query="operation",
    /// operation="QueryGraph,ListDataSources,SearchTypes,CreateSubscriptionRequest")`.
    #[test]
    fn a_constraint_other_than_a_pattern_states_no_value() {
        for (case, path, kind, rejected, expected) in [
            (
                "a list shorter than its modelled minimum (QueryGraph's match)",
                "match",
                ViolationKind::MinLength(2),
                "1 items",
                "Member must have length greater than or equal to 2",
            ),
            (
                "a list longer than its modelled maximum (SearchTypes' searchIn)",
                "searchIn",
                ViolationKind::MaxLength(10),
                "11 items",
                "Member must have length less than or equal to 10",
            ),
            (
                "a string past its modelled bound (a pagination token)",
                "nextToken",
                ViolationKind::MaxLength(8192),
                "tokentokentoken",
                "Member must have length less than or equal to 8192",
            ),
            (
                "a number above its modelled range (ListDataSources' maxResults)",
                "maxResults",
                ViolationKind::MaxValue("50".to_string()),
                "51",
                "Member must have value less than or equal to 50",
            ),
            (
                "a number below its modelled range (the same member)",
                "maxResults",
                ViolationKind::MinValue("1".to_string()),
                "0",
                "Member must have value greater than or equal to 1",
            ),
            (
                "a value outside an enum value set (SearchTypes' searchScope)",
                "searchScope",
                ViolationKind::EnumValue(vec![
                    "LINEAGE_NODE_TYPE".to_string(),
                    "ASSET_TYPE".to_string(),
                    "FORM_TYPE".to_string(),
                ]),
                "TABLE_TYPE",
                "Member must satisfy enum value set: [LINEAGE_NODE_TYPE, ASSET_TYPE, FORM_TYPE]",
            ),
            (
                "a repeated element of a list that admits none",
                "glossaryTerms",
                ViolationKind::UniqueItems,
                "term1",
                "Member must have unique values",
            ),
            (
                "a member of a structure nested in the input",
                "match.1.member.relationPattern.maxPathLength",
                ViolationKind::MaxValue("5".to_string()),
                "6",
                "Member must have value less than or equal to 5",
            ),
        ] {
            let refusal = Refusal::Invalid(vec![Violation {
                path: path.to_string(),
                kind,
                value: Some(rejected.to_string()),
                sensitive: false,
            }]);
            let chosen = reworded(&refusal).expect("a clause stating a value is reworded");
            let expected = format!(
                "1 validation error detected: Value at '{path}' failed to satisfy constraint: \
                 {expected}"
            );
            assert_eq!(
                chosen.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                chosen.message
            );
            assert!(
                !chosen.message.contains(rejected),
                "case {case:?}: the refused value {rejected:?} must be withheld, got {:?}",
                chosen.message
            );
        }
    }

    /// RULE 5: an enum clause lists its value set in the order this service states it — the
    /// order declared for that set, and otherwise the order the set was handed in, which is
    /// the model's own declaration order. Nothing is alphabetised.
    ///
    /// The rows differ along what the rule generalises over: a set this service states an
    /// order for (handed in in each of the orders it can arrive in, since the order is the
    /// SET's and not one member's) and sets it does not, whose declaration order is neither
    /// alphabetical nor reverse-alphabetical. SOURCE for every set below:
    /// `smithy_query(query="shape",
    /// shape="TypesSearchScope,NotebookStatus,FilterOperator,DataSourceRunStatus")`.
    #[test]
    fn an_enum_clause_lists_its_value_set_in_the_order_this_service_states_it() {
        for (case, handed_in, listed) in [
            (
                "TypesSearchScope as the model snapshot declares it",
                &["ASSET_TYPE", "FORM_TYPE", "LINEAGE_NODE_TYPE"][..],
                &["LINEAGE_NODE_TYPE", "ASSET_TYPE", "FORM_TYPE"][..],
            ),
            (
                "TypesSearchScope in another order, matched by its values",
                &["FORM_TYPE", "LINEAGE_NODE_TYPE", "ASSET_TYPE"][..],
                &["LINEAGE_NODE_TYPE", "ASSET_TYPE", "FORM_TYPE"][..],
            ),
            (
                "NotebookStatus, a set stated in the order declared",
                &["ACTIVE", "ARCHIVED", "SYNC_IN_PROGRESS", "SYNC_FAILED"][..],
                &["ACTIVE", "ARCHIVED", "SYNC_IN_PROGRESS", "SYNC_FAILED"][..],
            ),
            (
                "FilterOperator, whose declaration order is its own",
                &["EQ", "LE", "LT", "GE", "GT", "TEXT_SEARCH"][..],
                &["EQ", "LE", "LT", "GE", "GT", "TEXT_SEARCH"][..],
            ),
            (
                "DataSourceRunStatus, the same rule on another resource's set",
                &["REQUESTED", "RUNNING", "FAILED", "PARTIALLY_SUCCEEDED", "SUCCESS"][..],
                &["REQUESTED", "RUNNING", "FAILED", "PARTIALLY_SUCCEEDED", "SUCCESS"][..],
            ),
        ] {
            let refusal = Refusal::Invalid(vec![Violation {
                path: "status".to_string(),
                kind: ViolationKind::EnumValue(
                    handed_in.iter().map(|value| (*value).to_string()).collect(),
                ),
                value: Some("NOT_A_MEMBER".to_string()),
                sensitive: false,
            }]);
            let chosen = reworded(&refusal).expect("a clause stating a value is reworded");
            let expected = format!(
                "1 validation error detected: Value at 'status' failed to satisfy constraint: \
                 Member must satisfy enum value set: [{}]",
                listed.join(", ")
            );
            assert_eq!(
                chosen.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                chosen.message
            );
        }
    }
}
