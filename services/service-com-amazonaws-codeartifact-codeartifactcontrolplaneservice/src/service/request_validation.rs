// SPDX-License-Identifier: CC0-1.0

//! How this service STATES a request the boundary refused for breaking a modelled
//! constraint.
//!
//! The framework hands a refusal over structurally — one
//! [`Violation`](smithy_server_runtime::Violation) per constraint the request broke — and
//! leaves the words to the service. The envelope, the clauses, the member paths and every
//! requirement are the shared renderer's
//! ([`::service_common::validation_message::aws_validation_refusal`]), so nothing about them
//! can drift per crate. Five things about a message are this service's own, each a property
//! of the whole builder rather than of one operation or one member:
//!
//! 1. ORDER. Where one member broke a `@length` bound AND its `@pattern`, WHICH of the two
//!    opens that member's clauses is decided by the bound the value broke: a value past its
//!    CEILING is reported as too long and then as the wrong shape — the ceiling is a measure of
//!    the value the expression is then read over — while a value under its FLOOR is reported as
//!    the wrong shape and then as too short, there being no value for the expression to be read
//!    over until the floor is met. Every other requirement stays behind the expression
//!    ([`::service_common::validation_message::in_length_ceiling_first_order`]). The MEMBERS
//!    stay where the validating walk found them.
//! 2. MEMBER NAME. A clause names the offending input as this service PUBLISHES it, which
//!    for the package-name input is not the name the model gives that member
//!    ([`PUBLISHED_MEMBER_NAMES`]).
//! 3. COMPLETENESS. A requirement THIS SERVICE enforces on a member's value — one the model
//!    cannot express, so the validating walk never reported it — is stated as a clause of the
//!    same counted envelope, among that member's modelled clauses, and WHICH SIDE of them it
//!    takes is decided by what the operation does with the value. Where the operation ADDRESSES
//!    a resource the identifier names, the requirement opens that member's clauses — it says
//!    what the value IS, and the bounds that measure it follow, in rule 1's order among
//!    themselves. Where the operation MINTS the resource from it
//!    ([`PACKAGE_GROUP_MINTING_OPERATIONS`]), the modelled clauses open and the requirement
//!    follows them all: the model measures the submitted value first and this service reads it
//!    afterwards. RECORDED on both sides, over a value under the modelled floor and a value
//!    past the modelled ceiling alike, so the side is the operation's and not the
//!    requirement's.
//! 4. VALUE. A clause quotes the value the caller SUBMITTED, whole. The framework's walk
//!    stores a byte-bounded prefix of it followed by a count marker, which is wire text no
//!    AWS service emits, so a refusal worded from those violations alone echoes a value the
//!    caller never sent. That restoration needs the REQUEST, which this seam is not handed,
//!    so it happens where the request still is: every modelled operation of this service is
//!    served behind the shared pre-handler wrapper
//!    ([`super::stated_constraints`]), which re-reads the request
//!    through the framework's OWN machinery and hands the violations it found back through
//!    this module. Nothing is re-checked and no constraint is enforced twice — the same walk
//!    decides — so that layer can neither refuse a request the framework would accept nor
//!    accept one it would refuse.
//! 5. VALUE SET. A clause refusing a value outside an enumerated type lists that type's
//!    admissible values in the order the set's own hash table is walked, not the order the
//!    model declares them in
//!    ([`::service_common::validation_message::in_hashed_enum_order`]). Derived from the
//!    declared values themselves, so it holds for EVERY enum of this model rather than for a
//!    table of them.
//! 6. MEMBER, for a constraint one of a COLLECTION's elements broke. The framework's walk
//!    checks a collection's element shape on each POSITION or ENTRY and reports it there (a
//!    list element at `<member>.<position>.member`, a map value at `<map member>.<key>`) with
//!    the one constraint that failed; this service states it at the COLLECTION MEMBER — the
//!    whole collection the request carried as the value, the element shape's WHOLE declared
//!    set nested inside `Member must satisfy constraint: [ … ]` for a list and
//!    `Map value must satisfy constraint: [ … ]` for a map — so one offending collection is
//!    ONE validation error however many of its positions or entries, or of one element's
//!    constraints, were broken. Both clauses need the REQUEST, which this seam is not handed,
//!    so they are built where the request still is ([`super::stated_constraints`]) and handed
//!    to [`stated_refusal_over_collections`]; a refusal that reaches this seam without them
//!    states the framework's per-position clause, which is what a refusal naming no element
//!    earns anyway.
//!
//! 7. EXPRESSION. A clause quotes the model's own expression without the whole-value anchors,
//!    as the shared renderer quotes one — with one class of input excepted: at a member whose
//!    value names a PACKAGE COORDINATE ([`PACKAGE_COORDINATE_MEMBERS`]) an abbreviated
//!    whitespace class is advertised written out as the two Unicode classes it stands for
//!    ([`published_expression`]). The CHECK is the model's expression as written, here as
//!    everywhere — only the advertised text is this service's.
//!
//! 8. ELEMENT SET. The set a clause grouped at a LIST member nests is the element shape's
//!    whole declared set, every `@pattern` among them advertised as rule 7 advertises one
//!    ([`stated_element_set`]). Read off the operation's own input schema, so it holds for
//!    EVERY list member of this model rather than for a table of them.
//!
//! [`stated`] is the one place those choices meet, for the pre-handler layer and for a
//! refusal that does not reach it alike, so one refusal cannot be worded two ways.

use ::std::collections::HashMap;

use ::aws_smithy_schema::Schema;
use smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

/// The inputs this service names in a refusal by a name of its own, as
/// `(the member the model declares, the name a clause states)`.
///
/// A clause names the input the caller has to fix, and for the package-name input that name
/// is not the member's: the model declares the member `package` (bound to the query parameter
/// `package`) while the service reports the offending input as `packageName`. Keyed by the
/// member path so the rule holds at EVERY operation that takes the input — the package
/// coordinate is an input of a dozen of them — rather than at the ones a recording happens to
/// cover.
const PUBLISHED_MEMBER_NAMES: &[(&str, &str)] = &[("package", "packageName")];

/// The member every operation of this service names a package group by, and the one input it
/// enforces a requirement of its own on
/// ([`crate::state::package_group_pattern_requirement`]).
const PACKAGE_GROUP_MEMBER: &str = "packageGroup";

/// The operations of this model that MINT the resource a caller-supplied identifier names,
/// rather than ADDRESS one the service already holds — the operations rule 3 states a
/// requirement of this service's own BEHIND the member's modelled clauses at.
///
/// Source: `smithy_query(query="operation",
/// operation="CreatePackageGroup,UpdatePackageGroup,DescribePackageGroup,
/// ListAllowedRepositoriesForGroup,UpdatePackageGroupOriginConfiguration")` — of the operations
/// that take a `packageGroup`, `CreatePackageGroup` is the one whose value names a group the
/// domain does not hold yet and creates it; every other one reads, updates or deletes the group
/// its value addresses, and has to read the identifier before it can resolve a group at all.
const PACKAGE_GROUP_MINTING_OPERATIONS: &[&str] = &["CreatePackageGroup"];

/// Whether the operation `operation` states a requirement of this service's own BEHIND the
/// offending member's modelled clauses ([`PACKAGE_GROUP_MINTING_OPERATIONS`]) rather than
/// ahead of them.
fn states_its_own_requirement_last(operation: &str) -> bool {
    PACKAGE_GROUP_MINTING_OPERATIONS.contains(&operation)
}

/// The inputs of this model whose value names a PACKAGE COORDINATE: a package's namespace or
/// name, one of its versions, or the revision of one — the inputs rule 7 advertises an
/// abbreviated whitespace class written out at.
///
/// The model's own member names, so the rule holds at EVERY operation that takes one of them
/// (the coordinate is an input of a dozen of them) rather than at the ones a recording happens
/// to cover, and a member this service publishes under another name
/// ([`PUBLISHED_MEMBER_NAMES`]) is matched under both. Source:
/// `smithy_query(query="shape",
/// shape="PackageNamespace,PackageName,PackageVersion,PackageVersionRevision,PackageVersionList,PackageVersionRevisionMap")`
/// — the four coordinate shapes, the list of versions and the map of revisions keyed by
/// version; every other patterned input of this model (`Arn`, `PaginationToken`,
/// `PolicyRevision`, `PolicyDocument`, `DomainName`, `RepositoryName`, `AccountId`,
/// `AssetName`, `Description`) is advertised as the model writes it.
const PACKAGE_COORDINATE_MEMBERS: &[&str] = &[
    "namespace",
    "package",
    "packagePrefix",
    "packageVersion",
    "packageVersionRevision",
    "versions",
    PACKAGE_VERSION_REVISIONS_MEMBER,
];

/// The map member of this model whose VALUES are judged by an expression: a package version's
/// revisions keyed by version, both halves of which name a package coordinate.
const PACKAGE_VERSION_REVISIONS_MEMBER: &str = "versionRevisions";

/// Whether the input the validating walk reported at `path` names a package coordinate
/// ([`PACKAGE_COORDINATE_MEMBERS`]).
///
/// Read off the FIRST step of the path, because a constraint one of a collection's elements or
/// entries broke is reported below the collection member (`versions.1.member`,
/// `versionRevisions.<key>`) and the value it names is the collection's own.
fn names_a_package_coordinate(path: &str) -> bool {
    let member = path.split('.').next().unwrap_or(path);
    PACKAGE_COORDINATE_MEMBERS
        .iter()
        .any(|coordinate| *coordinate == member || published_member_path(coordinate) == member)
}

/// The expression a requirement nested at a MAP member advertises for that map's VALUES — the
/// same rule every other advertised expression of this service follows
/// ([`published_expression`]), reached under its own name because the shared walk asks the
/// service for it by that seam.
///
/// That seam is handed the expression ALONE, and the one map of this model whose values an
/// expression judges is the version-revision map
/// ([`PACKAGE_VERSION_REVISIONS_MEMBER`]), so that is the member the rule is read at.
pub(super) fn published_map_value_expression(expression: &str) -> String {
    published_expression(PACKAGE_VERSION_REVISIONS_MEMBER, expression)
}

/// `violation` with its `@pattern` requirement quoted as this service PUBLISHES the expression
/// for that class of value ([`published_expression`]), and everything else — the class, the
/// value, the member, whether the value is withheld — the walk's own.
///
/// The published text carries no whole-value anchors, so the shared renderer's own quoting of
/// it (which drops them) leaves it as written.
fn publishing_the_expression(violation: Violation) -> Violation {
    let ViolationKind::Pattern(declared) = &violation.kind else {
        return violation;
    };
    let published = published_expression(&violation.path, declared);
    Violation {
        kind: ViolationKind::Pattern(published),
        ..violation
    }
}

/// The name a clause states for the input at the member path `path`: the one this service
/// publishes for it ([`PUBLISHED_MEMBER_NAMES`]), else the path the validating walk spelled.
fn published_member_path(path: &str) -> &str {
    PUBLISHED_MEMBER_NAMES
        .iter()
        .find(|(member, _)| *member == path)
        .map_or(path, |(_, published)| *published)
}

/// `violation` with its member named as this service publishes that input
/// ([`published_member_path`]). Everything else — the class, the value, whether the value is
/// withheld — is the walk's own.
fn published(violation: &Violation) -> Violation {
    Violation {
        path: published_member_path(&violation.path).to_string(),
        kind: violation.kind.clone(),
        value: violation.value.clone(),
        sensitive: violation.sensitive,
    }
}

/// The clause for a requirement THIS SERVICE enforces on the value `violation` is about, or
/// `None` when the value breaks none and for a member absent from the request (there is no
/// value to judge).
///
/// The value comes from the violation the walk already reported about that member, so this
/// states a requirement of this service's only where a modelled constraint of the SAME member
/// is also stated; a value the model admits whole is judged by the handler instead, from the
/// same place and in the same words
/// ([`crate::state::package_group_pattern_refusal`]).
///
/// Which SIDE of that member's modelled clauses it is stated on is rule 3's, decided by what
/// the operation does with the value ([`states_its_own_requirement_last`]) and never by what
/// the requirement is about.
fn own_requirement_clause(violation: &Violation) -> Option<String> {
    if violation.path != PACKAGE_GROUP_MEMBER {
        return None;
    }
    let value = violation.value.as_deref()?;
    let requirement = crate::state::package_group_pattern_requirement(value)?;
    Some(crate::state::constraint_clause(
        &violation.path,
        value,
        &requirement,
    ))
}

/// The requirement a clause states at a LIST member for a constraint one of its ELEMENTS
/// broke: the element shape's whole declared set, nested inside
/// `Member must satisfy constraint: [ … ]`.
///
/// RULE 8. The constraints come from `input_schemas`, the wrapped operation's own input shape,
/// because a refusal carries only the constraints that FAILED. Every sentence and the nesting
/// are the shared renderer's, so a requirement nested at a collection member reads exactly like
/// one stated at a member the walk reported; the `@pattern` among them advertises the
/// expression this service publishes for that class of value
/// ([`published_expression`]).
///
/// `None` for a member those schemas declare no element constraint set for, which leaves the
/// clause to the shared renderer's own reading of the same schemas.
fn stated_element_set(input_schemas: &[&'static Schema], collection: &str) -> Option<String> {
    let declared =
        ::service_common::validation_message::element_constraint_set(input_schemas, collection)?;
    let requirements: Vec<String> = declared
        .into_iter()
        .map(|kind| match kind {
            // The CHECK is the model's expression as written; only the advertised text is this
            // service's.
            ViolationKind::Pattern(expression) => ::service_common::validation_message::requirement(
                ViolationKind::Pattern(published_expression(collection, &expression)),
            ),
            other => ::service_common::validation_message::requirement(other),
        })
        .collect();
    Some(::service_common::validation_message::element_set_requirement(
        &requirements,
    ))
}

/// The expression this service ADVERTISES at the member `path` for the model's `declared`: the
/// model's own without the whole-value anchors, and at a PACKAGE COORDINATE
/// ([`names_a_package_coordinate`]) with each ABBREVIATED whitespace class written out as the
/// two Unicode classes such a member publishes it as.
///
/// RULE 7. The two recorded refusals that write the class out name a package coordinate, and
/// they do it over two different shapes and two different abbreviations, so the substitution is
/// one rule over the coordinate's expressions rather than a table of them:
///
/// * a package version's REVISION is advertised `[^\p{C}\p{IsWhitespace}]+` where the local
///   model declares `^\S+$` (`smithy_query(query="shape", shape="PackageVersionRevision")`) —
///   `\S`, the complement of the class, written as "neither a control character nor
///   whitespace"; and
/// * a package VERSION of a version list is advertised `[^#/\p{C}\p{IsWhitespace}]+` where the
///   model declares `^[^#/\s]+$` — the same class written out INSIDE a negated class beside the
///   two characters a coordinate may not carry.
///
/// It is the same class either way, and the form this model itself writes it in where it writes
/// it out (`PackageGroupPattern`, `^[^\p{C}\p{IsWhitespace}]+$`), so it holds at every position
/// a clause advertises a coordinate's expression at — a member the walk reported, a map's values
/// and a list's elements alike. Every OTHER member is advertised as the model writes it, which
/// for the three shapes that share the coordinate revision's `^\S+$` (`Arn`, `PaginationToken`,
/// `PolicyRevision`) is `\S+`: the abbreviation decides nothing, the member does.
///
/// The CHECK is always the model's expression as written — only the advertised text is this
/// service's — so nothing about which requests are refused depends on this.
fn published_expression(path: &str, declared: &str) -> String {
    let unanchored = ::service_common::validation::unanchored(declared);
    if !names_a_package_coordinate(path) {
        return unanchored;
    }
    unanchored
        .replace(r"\S", &format!("[^{WHITESPACE_CLASSES}]"))
        .replace(r"\s", WHITESPACE_CLASSES)
}

/// How this service WRITES OUT the whitespace class the local model abbreviates: neither a
/// control character nor whitespace, the two Unicode classes the model itself names where it
/// names them (`PackageGroupPattern`).
const WHITESPACE_CLASSES: &str = r"\p{C}\p{IsWhitespace}";

/// The `400 ValidationException` this service answers the constraint violations `violations`
/// with, or `None` when there is nothing to state.
///
/// The orderings, namings and renderings above applied in turn, then the shared renderer, which
/// owns the envelope, the clause, the `@pattern` quoting of every expression this service
/// publishes none of its own for (the model's WITHOUT the anchors it wraps it in to demand a
/// whole-value match) and the error code the message travels with. This service's own
/// requirements are then stated into that same envelope, each among its member's modelled
/// clauses.
///
/// The OPERATION is unknown here, which is the refusal of a request that reached no operation
/// of this service, so rule 3 states a requirement of this service's own ahead of the modelled
/// clauses — the side every operation that ADDRESSES a resource by the value takes. The
/// pre-handler layer, which serves every modelled operation and knows which one, words its
/// refusals through [`stated_refusal_over_collections`] instead.
pub(super) fn stated_refusal(violations: &[Violation]) -> Option<Refused> {
    stated_refusal_over_collections("", violations, &HashMap::new(), &[], &HashMap::new())
}

/// [`stated_refusal`], with a constraint one of a COLLECTION's elements broke stated at the
/// COLLECTION MEMBER: `grouped` holds a MAP's clause keyed by the violation's own member
/// path, `input_schemas` are the schemas a LIST's element constraint set is read off, and
/// `lists` holds the list each clause quotes keyed by the collection member — all three from
/// the layer that holds the request and can therefore quote the collection
/// ([`super::stated_constraints`]).
///
/// `operation` is the wire name of the operation the refused request named, which decides the
/// SIDE of a member's modelled clauses a requirement this service enforces itself is stated on
/// (rule 3, [`states_its_own_requirement_last`]).
///
/// The clause itself, the set it nests and the dedupe that makes one offending collection ONE
/// validation error are the shared renderer's; this adds only the orderings and namings
/// above, and states this service's own requirements into the same counted envelope. EMPTY
/// arguments are the refusal [`stated_refusal`] words, so the two cannot differ in anything
/// but those clauses.
pub(super) fn stated_refusal_over_collections(
    operation: &str,
    violations: &[Violation],
    grouped: &HashMap<String, String>,
    input_schemas: &[&'static Schema],
    lists: &HashMap<String, String>,
) -> Option<Refused> {
    let stated: Vec<Violation> =
        ::service_common::validation_message::in_length_ceiling_first_order(violations)
            .into_iter()
            .map(published)
            .map(publishing_the_expression)
            .map(|violation| {
                ::service_common::validation_message::in_hashed_enum_order(&violation)
            })
            .collect();
    let refusal = Refusal::Invalid(stated.clone());
    let grouped_clause = |path: &str| grouped.get(path).cloned();
    let quoted_collection = |collection: &str| lists.get(collection).cloned();
    let element_set = |collection: &str| stated_element_set(input_schemas, collection);
    // The code travels with the message from the shared renderer, so the two are never
    // chosen apart; only the clause list is this service's to extend.
    let mut refused =
        ::service_common::validation_message::aws_validation_refusal_over_collections_stating_quoting(
            &refusal,
            // A constraint one of a LIST's elements broke is grouped at the list member, with
            // the element shape's declared set read off these schemas and the list the request
            // carried quoted back.
            input_schemas,
            ::service_common::validation::unanchored,
            quoted_collection,
            element_set,
            grouped_clause,
        )?;

    // The clauses that renderer states, in the same order, so a message carrying a
    // requirement of this service's own is the same message plus that clause rather than a
    // second rendering of the rest.
    let mut clauses =
        ::service_common::validation_message::aws_validation_clauses_over_collections_stating_quoting(
            &refusal,
            input_schemas,
            ::service_common::validation::unanchored,
            quoted_collection,
            element_set,
            grouped_clause,
        );
    // The clause each violation earns on its own, which is what a member's own requirement is
    // stated behind — a clause grouped at a map member is about the whole map and is
    // therefore not one of them.
    let per_violation = ::service_common::validation_message::stated_clauses(
        &refusal,
        ::service_common::validation::unanchored,
        |_| false,
    );
    let mut extended = false;
    let mut stated_for: Vec<&str> = Vec::new();
    for violation in &stated {
        if grouped.contains_key(&violation.path) {
            continue;
        }
        // A member's own requirement is stated once among that member's clauses: two modelled
        // clauses of one member are one member's requirements, not two.
        if stated_for.contains(&violation.path.as_str()) {
            continue;
        }
        stated_for.push(&violation.path);
        let Some(own) = own_requirement_clause(violation) else {
            continue;
        };
        // RULE 3: a requirement this service enforces sits among that member's modelled
        // clauses, on the side the OPERATION decides — behind them all where the operation
        // mints the resource the value names, and opening them where it addresses one — never
        // on a side chosen by what the requirement is about.
        let positions = stated
            .iter()
            .zip(per_violation.iter())
            .filter(|(stated, _)| stated.path == violation.path)
            .filter_map(|(_, clause)| clauses.iter().position(|stated| stated == clause));
        let at = if states_its_own_requirement_last(operation) {
            positions.max().map(|last| last + 1)
        } else {
            positions.min()
        };
        let Some(at) = at else {
            continue;
        };
        clauses.insert(at, own);
        extended = true;
    }
    if extended {
        refused.message = ::service_common::validation_message::envelope_over(&clauses)?;
    }
    Some(refused)
}

/// How this service words `refusal`: a constraint refusal through [`stated_refusal`],
/// everything else (an unauthenticated caller) left in the framework's own words.
///
/// This is the whole `Service::override_refusal` body, and it is also what the shared
/// pre-handler wrapper asks — that layer renders through this same seam — so a refusal reads
/// the same whichever of the two answered it.
pub(super) fn stated(refusal: &Refusal) -> Option<Refused> {
    match refusal {
        Refusal::Invalid(violations) => stated_refusal(violations),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    //! The three renderings this module owns, over violations built here rather than over a
    //! request: the wire behaviour of the whole builder is asserted end-to-end in
    //! `tests/all/constraint_message_rules.rs`.

    use super::*;
    use smithy_server_runtime::ViolationKind;

    /// One violation of `path`, of the class `kind`, echoing `value`.
    fn violation(path: &str, kind: ViolationKind, value: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some(value.to_string()),
            sensitive: false,
        }
    }

    /// RULE 1: WHICH of a member's two clauses opens them is decided by the bound the value
    /// broke — the CEILING ahead of the expression, the FLOOR behind it — whichever order the
    /// walk reported the two violations in.
    #[test]
    fn the_bound_a_value_broke_decides_which_of_its_clauses_opens_them() {
        // (the bound, its requirement, whether it opens the member's clauses, the case)
        let rows: &[(ViolationKind, &str, bool, &str)] = &[
            (
                ViolationKind::MaxLength(50),
                "Member must have length less than or equal to 50",
                true,
                "the ceiling, reported ahead of the expression",
            ),
            (
                ViolationKind::MinLength(2),
                "Member must have length greater than or equal to 2",
                false,
                "the floor, reported behind the expression",
            ),
        ];
        let member = "domain";
        for (bound, requirement, opens, case) in rows {
            for walked in [false, true] {
                let pattern = violation(
                    member,
                    ViolationKind::Pattern("^[a-z]+$".to_string()),
                    "D",
                );
                let bound = violation(member, bound.clone(), "D");
                let violations = if walked {
                    vec![pattern, bound]
                } else {
                    vec![bound, pattern]
                };
                let refused =
                    stated_refusal(&violations).expect("two violations are stated");
                let pattern_clause = format!(
                    "Value 'D' at '{member}' failed to satisfy constraint: Member must \
                     satisfy regular expression pattern: [a-z]+"
                );
                let bound_clause = format!(
                    "Value 'D' at '{member}' failed to satisfy constraint: {requirement}"
                );
                let expected = if *opens {
                    format!("2 validation errors detected: {bound_clause}; {pattern_clause}")
                } else {
                    format!("2 validation errors detected: {pattern_clause}; {bound_clause}")
                };
                assert_eq!(
                    refused.message, expected,
                    "case {case:?} (walked pattern first: {walked}): expected \
                     {expected:?}, got {:?}",
                    refused.message
                );
            }
        }
    }

    /// RULE 1 over MORE THAN ONE member at once: each member's own clauses are ordered by the
    /// bound THAT member's value broke, and the members themselves keep the order the walk
    /// reported them in — so the order inside a member is decided by the requirement class and
    /// the order between members by the walk.
    ///
    /// The rows span the pairing: both members past their ceiling, both under their floor, and
    /// one of each, in both walk orders — so neither the per-member order nor the between-member
    /// order can be read off the other.
    #[test]
    fn each_member_orders_its_own_clauses_and_the_members_keep_the_walks_order() {
        /// The clauses one member earns, in the order the rule requires for `bound`.
        fn clauses(member: &str, requirement: &str, ceiling: bool) -> Vec<String> {
            let pattern = format!(
                "Value 'D' at '{member}' failed to satisfy constraint: Member must satisfy \
                 regular expression pattern: [a-z]+"
            );
            let bound =
                format!("Value 'D' at '{member}' failed to satisfy constraint: {requirement}");
            if ceiling {
                vec![bound, pattern]
            } else {
                vec![pattern, bound]
            }
        }

        const CEILING: &str = "Member must have length less than or equal to 50";
        const FLOOR: &str = "Member must have length greater than or equal to 2";
        // (the case, the first member's bound, the second member's bound)
        let rows: &[(&str, bool, bool)] = &[
            ("both members past their ceiling", true, true),
            ("both members under their floor", false, false),
            ("the first past its ceiling, the second under its floor", true, false),
            ("the first under its floor, the second past its ceiling", false, true),
        ];
        for (case, first_ceiling, second_ceiling) in rows {
            let kind = |ceiling: bool| {
                if ceiling {
                    ViolationKind::MaxLength(50)
                } else {
                    ViolationKind::MinLength(2)
                }
            };
            // The walk reports `domain` before `repository`, each with the two violations in
            // either order, and the message must not depend on that second order.
            for pattern_first in [false, true] {
                let mut violations = Vec::new();
                for (member, ceiling) in [("domain", *first_ceiling), ("repository", *second_ceiling)] {
                    let pattern =
                        violation(member, ViolationKind::Pattern("^[a-z]+$".to_string()), "D");
                    let bound = violation(member, kind(ceiling), "D");
                    if pattern_first {
                        violations.extend([pattern, bound]);
                    } else {
                        violations.extend([bound, pattern]);
                    }
                }
                let refused = stated_refusal(&violations).expect("four violations are stated");
                let requirement = |ceiling: bool| if ceiling { CEILING } else { FLOOR };
                let mut stated = clauses("domain", requirement(*first_ceiling), *first_ceiling);
                stated.extend(clauses(
                    "repository",
                    requirement(*second_ceiling),
                    *second_ceiling,
                ));
                let expected =
                    format!("4 validation errors detected: {}", stated.join("; "));
                assert_eq!(
                    refused.message, expected,
                    "case {case:?} (walked pattern first: {pattern_first}): expected \
                     {expected:?}, got {:?}",
                    refused.message
                );
            }
        }
    }

    #[test]
    fn the_package_name_input_is_named_as_the_service_publishes_it() {
        let refused = stated_refusal(&[violation("package", ViolationKind::MaxLength(255), "p")])
            .expect("one violation is stated");
        assert_eq!(
            refused.message,
            "1 validation error detected: Value 'p' at 'packageName' failed to satisfy \
             constraint: Member must have length less than or equal to 255",
            "the package-name input is named 'packageName', got {:?}",
            refused.message
        );
        // Every other member keeps the name the walk spelled.
        let kept = stated_refusal(&[violation("namespace", ViolationKind::MaxLength(255), "n")])
            .expect("one violation is stated");
        assert!(
            kept.message.contains("at 'namespace'"),
            "an unpublished member keeps its own name, got {:?}",
            kept.message
        );
    }

    /// The refusal `violations` earn at the operation `operation`, with no collection clause
    /// handed in.
    fn refusal_at(operation: &str, violations: &[Violation]) -> Refused {
        stated_refusal_over_collections(
            operation,
            violations,
            &HashMap::new(),
            &[],
            &HashMap::new(),
        )
        .expect("the violations are stated")
    }

    /// RULE 3: a requirement this service enforces itself rides the same counted envelope, on
    /// the SIDE of that member's modelled clauses the OPERATION decides — behind them all where
    /// the operation mints the resource the value names, opening them where it addresses one —
    /// whatever kind of requirement it is.
    ///
    /// The value rows span every requirement this service enforces that a value can break
    /// BESIDE a modelled bound: the leading separator and the format the path names, each of
    /// which a value short of the modelled floor can break, and the longest identifier a group
    /// can have, which only a value past the modelled ceiling can break. The operation rows
    /// span both sides of the rule and the refusal that names no operation. So the placement
    /// holds over the requirement's kind rather than following from it.
    #[test]
    fn a_requirement_this_service_enforces_takes_the_side_the_operation_decides() {
        // 521 characters of path plus the match character: past the modelled ceiling of 520 and
        // past the length this service states for a pattern.
        let over_long = format!("/generic/{}*", "p".repeat(512));
        // (case, the value, the modelled violation, its requirement, this service's
        // requirement)
        let rows: Vec<(&str, String, ViolationKind, String, String)> = vec![
            (
                "a path from the root that names no format",
                "/".to_string(),
                ViolationKind::MinLength(2),
                "Member must have length greater than or equal to 2".to_string(),
                "Pattern must specify a package format or * to match all package formats."
                    .to_string(),
            ),
            (
                "a value that is no path at all",
                "x".to_string(),
                ViolationKind::MinLength(2),
                "Member must have length greater than or equal to 2".to_string(),
                "Pattern must start with '/'.".to_string(),
            ),
            (
                "a path past the longest identifier a group can have",
                over_long,
                ViolationKind::MaxLength(520),
                "Member must have length less than or equal to 520".to_string(),
                "Pattern length must be less than 520 characters.".to_string(),
            ),
        ];
        // (the operation, whether it states this service's own requirement behind the modelled
        // clauses) — the one that mints a package group, two that address an existing one, and
        // a refusal that names no operation at all.
        let operations: &[(&str, bool)] = &[
            ("CreatePackageGroup", true),
            ("UpdatePackageGroup", false),
            ("DescribePackageGroup", false),
            ("", false),
        ];

        for (case, value, kind, modelled, own) in rows {
            let modelled_clause = format!(
                "Value '{value}' at 'packageGroup' failed to satisfy constraint: {modelled}"
            );
            let own_clause =
                format!("Value '{value}' at 'packageGroup' failed to satisfy constraint: {own}");
            for (operation, own_last) in operations {
                let refused = refusal_at(
                    operation,
                    &[violation(PACKAGE_GROUP_MEMBER, kind.clone(), &value)],
                );
                let expected = if *own_last {
                    format!("2 validation errors detected: {modelled_clause}; {own_clause}")
                } else {
                    format!("2 validation errors detected: {own_clause}; {modelled_clause}")
                };
                assert_eq!(
                    refused.message, expected,
                    "case {case:?} at {operation:?}: expected {expected:?}, got {:?}",
                    refused.message
                );
            }
        }

        // A value that satisfies every requirement of this service's own leaves the modelled
        // clause alone.
        let modelled_only = stated_refusal(&[violation(
            PACKAGE_GROUP_MEMBER,
            ViolationKind::MaxLength(520),
            "/npm/*",
        )])
        .expect("one violation is stated");
        assert_eq!(
            modelled_only.message,
            "1 validation error detected: Value '/npm/*' at 'packageGroup' failed to satisfy \
             constraint: Member must have length less than or equal to 520",
            "a satisfied requirement adds no clause, got {:?}",
            modelled_only.message
        );
    }

    /// RULE 7: a clause quotes the model's expression without its whole-value anchors, and
    /// writes an abbreviated whitespace class out as the two Unicode classes it stands for at
    /// a member naming a PACKAGE COORDINATE and nowhere else. The rows span the abbreviations
    /// a clause can meet (the complement class `\S`, the same class inside a negated class
    /// beside literal characters, a class the model already writes out, an expression naming
    /// none of them) at a coordinate and at a member that is not one.
    #[test]
    fn a_clause_advertises_the_expression_this_service_publishes() {
        let rows: &[(&str, &str, &str)] = &[
            (
                "packageVersionRevision",
                r"^\S+$",
                r"Member must satisfy regular expression pattern: [^\p{C}\p{IsWhitespace}]+",
            ),
            (
                // The same model expression at a member that names no coordinate is
                // advertised as the model writes it.
                "resourceArn",
                r"^\S+$",
                r"Member must satisfy regular expression pattern: \S+",
            ),
            (
                // A pagination token and a policy revision share that expression and that
                // reading.
                "nextToken",
                r"^\S+$",
                r"Member must satisfy regular expression pattern: \S+",
            ),
            (
                "policyRevision",
                r"^\S+$",
                r"Member must satisfy regular expression pattern: \S+",
            ),
            (
                // The package coordinate: the abbreviation sits inside a negated class, beside
                // the two characters a coordinate may not carry.
                "namespace",
                r"^[^#/\s]+$",
                r"Member must satisfy regular expression pattern: [^#/\p{C}\p{IsWhitespace}]+",
            ),
            (
                // The same abbreviation at a member that is not a coordinate: the policy
                // document, which admits whitespace.
                "policyDocument",
                r"^[\P{C}\s]+$",
                r"Member must satisfy regular expression pattern: [\P{C}\s]+",
            ),
            (
                // Already written out by the model (`PackageGroupPattern`): advertised as
                // declared, anchors aside. Stated at a member this service enforces no
                // requirement of its own on, so the row is about the expression alone.
                "contactInfo",
                r"^[^\p{C}\p{IsWhitespace}]+$",
                r"Member must satisfy regular expression pattern: [^\p{C}\p{IsWhitespace}]+",
            ),
            (
                // An expression naming no abbreviated class at all.
                "domain",
                r"^[a-z][a-z0-9\-]{0,48}[a-z0-9]$",
                r"Member must satisfy regular expression pattern: [a-z][a-z0-9\-]{0,48}[a-z0-9]",
            ),
            (
                // The control-character class carries no whitespace abbreviation either.
                "assetName",
                r"^\P{C}+$",
                r"Member must satisfy regular expression pattern: \P{C}+",
            ),
        ];
        for (member, declared, requirement) in rows {
            let refused = stated_refusal(&[violation(
                member,
                ViolationKind::Pattern((*declared).to_string()),
                "rev one",
            )])
            .expect("one violation is stated");
            let expected = format!(
                "1 validation error detected: Value 'rev one' at '{member}' failed to satisfy \
                 constraint: {requirement}"
            );
            assert_eq!(
                refused.message, expected,
                "case {member:?}: expected {expected:?}, got {:?}",
                refused.message
            );
        }
    }

    /// RULE 6: a clause handed in for a MAP member replaces the per-entry clause the walk's
    /// own violation would earn, and rides the same counted envelope as every other clause —
    /// a requirement this service enforces itself included.
    #[test]
    fn a_grouped_map_clause_replaces_the_per_entry_clause_in_the_same_envelope() {
        let grouped: HashMap<String, String> = HashMap::from([(
            "versionRevisions.2.1.0".to_string(),
            "Value '{2.1.0=r}' at 'versionRevisions' failed to satisfy constraint: Map value \
             must satisfy constraint: [Member must have length less than or equal to 50]"
                .to_string(),
        )]);
        let violations = vec![
            violation(
                "versionRevisions.2.1.0",
                ViolationKind::MaxLength(50),
                "r",
            ),
            violation(PACKAGE_GROUP_MEMBER, ViolationKind::MinLength(2), "/"),
        ];
        let refused = stated_refusal_over_collections(
            "UpdatePackageGroup",
            &violations,
            &grouped,
            &[],
            &HashMap::new(),
        )
        .expect("the violations are stated");
        assert_eq!(
            refused.message,
            "3 validation errors detected: Value '{2.1.0=r}' at 'versionRevisions' failed to \
             satisfy constraint: Map value must satisfy constraint: [Member must have length \
             less than or equal to 50]; \
             Value '/' at 'packageGroup' failed to satisfy constraint: Pattern must specify a \
             package format or * to match all package formats.; Value '/' at 'packageGroup' \
             failed to satisfy constraint: Member must have length greater than or equal to 2",
            "the grouped clause joins the counted envelope, got {:?}",
            refused.message
        );

        // Two entries of ONE map earn that same clause, which is stated once: one offending map
        // is one validation error.
        let both: HashMap<String, String> = grouped
            .values()
            .map(|clause| ("versionRevisions.3.1.4".to_string(), clause.clone()))
            .chain(grouped.clone())
            .collect();
        let twice = stated_refusal_over_collections(
            "UpdatePackageGroup",
            &[
                violation("versionRevisions.2.1.0", ViolationKind::MaxLength(50), "r"),
                violation("versionRevisions.3.1.4", ViolationKind::MaxLength(50), "r"),
            ],
            &both,
            &[],
            &HashMap::new(),
        )
        .expect("the violations are stated");
        assert!(
            twice.message.starts_with("1 validation error detected: "),
            "two entries of one map are one validation error, got {:?}",
            twice.message
        );
    }
}
