// SPDX-License-Identifier: CC0-1.0

//! How this service words a request the framework refused before any handler ran: which
//! half of a constraint clause states the offending VALUE, and which states only the member
//! and the requirement.
//!
//! The envelope, the member paths, the clause count and every requirement sentence stay the
//! framework's and the shared tree's
//! (`service_common::validation_message::aws_validation_refusal_over_collections_stating_quoting_withholding_violations`),
//! so nothing about them can drift per crate. Three things are this service's own:
//!
//! * a `@pattern` requirement is quoted as the expression a value has to satisfy, without
//!   the whole-value anchors the model writes around it — the shared rendering every entry
//!   point of that module applies — and, where the expression names this service's ARN
//!   namespace, over both namespaces its ARNs are accepted in ([`stated_expression`]);
//! * whether the clause carries a `Value '<the submitted value>'` half at all. For a value
//!   this service holds as TEXT — a string, or a collection of strings — that is a property
//!   of the MEMBER the clause is about rather than of the constraint it broke
//!   ([`states_the_submitted_value`]); a NUMBER is stated whichever member carried it
//!   ([`states_a_submitted_number`]), because a numeric member's clause is about a bound
//!   and the number that missed it, and this service discloses no member's number;
//! * WHERE a constraint broken inside a collection is stated, and what the clause there
//!   nests: at the collection MEMBER, over the element shape's whole declared set
//!   ([`super::collection_constraint_clauses`]), rather than at the position the walk
//!   reported it at over the one constraint that failed.
//!
//! Where the clause does carry that half it carries the value WHOLE — the request's own
//! bytes, and a list as its bracketed elements in request order. The framework's constraint
//! walk cannot state either: it renders a long value as a byte-bounded prefix plus a
//! marker naming the whole value's size, and a collection as a count of its elements,
//! neither of which any caller sent and neither of which AWS emits. Restoring them takes
//! the request, which this seam is not handed, so it happens around the operation
//! (`service_common::quoted_refusals::QuotedRefusals`, wired in [`super`]) and this module
//! only decides which clauses keep the restored half.
//!
//! One refusal of this service is not that envelope at all. A list member the model declares
//! `@uniqueItems` is checked for a REPEATED value by the service itself, once the constraints
//! the model declares on the request already hold, and its refusal is a sentence of its own
//! naming the member and the value that repeated ([`repetition`]) — so the framework's
//! `Member must have unique values` requirement reaches no caller of this service, neither
//! on its own nor as one clause beside another member's ([`stated`]).

use ::service_common::validation::unanchored;
use ::service_common::validation_message::aws_validation_refusal_over_collections_stating_quoting_withholding_violations;
use aws_smithy_schema_server::constraints::ViolationKind;
use smithy_server_runtime::{Refusal, Refused, Violation};

/// The error code this service answers a refused request with, the one the framework's own
/// default names too — supplied beside a chosen message so the two always travel together.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// State `refusal` the way this service states it, or `None` to keep the framework's own
/// wording (an authentication refusal, which is not an input-constraint failure).
///
/// The whole `Service::override_refusal` body: HTTP 400 `ValidationException` carrying the
/// shared envelope `N validation error(s) detected: <clause>, …`, with each clause's value
/// half decided by [`withholds_value`] and a constraint broken inside a COLLECTION stated at
/// the collection member ([`stated_over_collections`]) — except for a list member that carried
/// one value TWICE, which this service states as [`repetition`] rather than as a clause of that
/// envelope.
///
/// The repetition check is the service's OWN, made once the constraints the model declares on
/// the request already hold, so the two never appear together: a request that also broke a
/// declared constraint is stated over those clauses alone, and one whose only fault is the
/// repetition is stated as that sentence.
pub fn stated(refusal: &Refusal) -> Option<Refused> {
    stated_quoting(refusal, &|_| None)
}

/// [`stated`], asking `quoted_collection` for the collection a clause stated at a COLLECTION
/// member quotes — the one value no violation carries, because the walk reports a constraint
/// an ELEMENT broke at that element while this service states it at the member the element
/// belongs to.
///
/// The form the pre-handler layer in front of every modelled operation words a refusal through
/// ([`super::submitted_values`]), which is the only layer still holding the request those
/// collections are read from; [`stated`] is the same body with no collection to quote, so a
/// refusal the walk words and one that layer words differ in nothing but that value half.
pub fn stated_quoting(
    refusal: &Refusal,
    quoted_collection: &dyn Fn(&str) -> Option<String>,
) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return stated_over_collections(refusal, quoted_collection);
    };
    let (repetitions, declared): (Vec<Violation>, Vec<Violation>) = violations
        .iter()
        .cloned()
        .partition(|violation| matches!(violation.kind, ViolationKind::UniqueItems));
    match (repeated_value(&repetitions), declared.is_empty()) {
        // Nothing but the repetition was wrong with the request: the service's own sentence.
        (Some(stated), true) => Some(stated),
        // A declared constraint was broken too, so the request never reached the repetition
        // check: the envelope states those clauses, and the repetition is not among them.
        (Some(_), false) => {
            stated_over_collections(&Refusal::Invalid(declared), quoted_collection)
        }
        // No repetition to state — or none this service can name, the walk having withheld
        // the value — so the refusal is stated exactly as it was before.
        (None, _) => stated_over_collections(refusal, quoted_collection),
    }
}

/// The shared envelope over `refusal`'s clauses, with the two collection groupings this
/// service's refusals show stated at the member the model declares
/// ([`super::collection_constraint_clauses`]) and the value half of every other clause decided
/// by [`withholds_value`].
///
/// A grouped clause quotes the collection the request carried only where the MEMBER it is
/// stated at is one whose clauses quote a submitted value at all
/// ([`states_the_submitted_value`]) — the same decision every other clause of this service
/// takes, so the grouping cannot disclose a value a reported member's own clause would have
/// withheld.
fn stated_over_collections(
    refusal: &Refusal,
    quoted_collection: &dyn Fn(&str) -> Option<String>,
) -> Option<Refused> {
    aws_validation_refusal_over_collections_stating_quoting_withholding_violations(
        refusal,
        stated_expression,
        |member| {
            states_the_submitted_value(member)
                .then(|| quoted_collection(member))
                .flatten()
        },
        withholds_value,
        super::collection_constraint_clauses::stated_element_set,
        super::collection_constraint_clauses::stated_map_value_clause,
    )
}

/// The ARN namespace this service's model writes into every ARN expression it declares.
const MODELLED_ARN_NAMESPACE: &str = "arn:aws:osm:";

/// The ARN namespaces this service's own validator admits, as a clause quoting one of its ARN
/// expressions states them: the current one the model declares, and the legacy one the service
/// still answers for, as the alternation a value may satisfy either branch of.
const STATED_ARN_NAMESPACES: &str = "arn:aws:(ocm|osm):";

/// The expression a clause of this service quotes for the `@pattern` written `declared`.
///
/// Two things separate it from the model's own text, and both are what this service's refusals
/// state rather than renderings of a requirement:
///
/// * the whole-value anchors a model writes around an expression are dropped, leaving the
///   expression a value has to satisfy ([`unanchored`], the shared rendering);
/// * an expression naming this service's ARN namespace is quoted over BOTH namespaces its ARNs
///   are accepted in, because that is the expression the service holds an ARN to — the model
///   publishes the current namespace alone, and a caller repairing an ARN from the clause would
///   otherwise conclude the legacy one names no space of this service.
///
/// The CHECK is unaffected either way: the boundary holds a value to the expression the model
/// declares, so this decides only what a clause quotes back.
#[must_use]
pub fn stated_expression(declared: &str) -> String {
    unanchored(declared).replace(MODELLED_ARN_NAMESPACE, STATED_ARN_NAMESPACES)
}

/// The refusal this service states for the FIRST of `repetitions` it can name: the member
/// that carried one value twice, and the value itself.
///
/// `None` when there is none to state, and for one whose value the validating walk withheld
/// (a `@sensitive` member's): the sentence is about that value, so a refusal that cannot name
/// it is left to the envelope rather than stated with nothing where the value goes.
fn repeated_value(repetitions: &[Violation]) -> Option<Refused> {
    let (member, repeated) = repetitions
        .iter()
        .filter(|violation| !violation.sensitive)
        .find_map(|violation| Some((violation.path.as_str(), violation.value.as_deref()?)))?;
    Some(Refused {
        code: VALIDATION_EXCEPTION.to_string(),
        message: repetition(member, repeated),
    })
}

/// How this service states that `member` carried `repeated` more than once.
///
/// The fixed text is the whole sentence but its two variable parts: the member, as the walk
/// spells the request position it sits at, and the value the request repeated there. It
/// states no requirement, because the requirement is the sentence.
fn repetition(member: &str, repeated: &str) -> String {
    format!("{member} must not contain duplicates: {repeated}")
}

/// Whether the clause `violation` earns states the member and the requirement ALONE.
///
/// Three things keep the value half: a `@range` bound, whose clause states the number the
/// request carried ([`states_a_submitted_number`]); a member whose refusals quote the
/// submitted value ([`states_the_submitted_value`]); and a member that was not there at
/// all — an absent `@required` member is stated `Value null at '<member>' …`, the one value
/// half that is about the request's shape rather than about a value it carried, so it is
/// never dropped.
fn withholds_value(violation: &Violation) -> bool {
    violation.value.is_some()
        && !states_a_submitted_number(&violation.kind)
        && !states_the_submitted_value(&violation.path)
}

/// Whether a clause about `kind` quotes the NUMBER the request submitted.
///
/// A `@range` bound is a constraint only a numeric member carries, and a clause about one
/// states both halves of the comparison that failed: the bound the model declares and the
/// number the request sent. That holds for every numeric member of this service — the
/// expiry windows and the extraction settings a space is configured with, and the page size
/// a listing asks for — and for both ends of each range, so the member is not consulted.
/// Nothing about a number is withheld: it is a setting the caller chose, carries no text of
/// its own, and the model marks no numeric member `@sensitive`.
fn states_a_submitted_number(kind: &ViolationKind) -> bool {
    matches!(kind, ViolationKind::MinValue(_) | ViolationKind::MaxValue(_))
}

/// Whether a clause about `path` quotes the value the request submitted at it.
///
/// The members whose refusals do are this service's resource-TAGGING and PAGINATION
/// surface: the ARN a tagging call addresses, the tags it writes (their keys and their
/// values), the tag keys an untag call names, and the cursor a listing resumes from. A
/// clause about any of them quotes the caller's own value, in full and however long it was,
/// and quotes a list of them as its bracketed elements.
///
/// Every OTHER member of this service whose value is TEXT — the space, memory, event, actor,
/// session and strategy identifiers, the event payload and its message list, the metadata map
/// and the modelled enums — is refused with no value half at all. A clause about a `@range`
/// bound states its number whichever member carried it ([`states_a_submitted_number`]), so
/// this decision is only ever reached for a value held as text. That also holds every member the
/// model marks `@sensitive`, whose value the framework's own walk withholds as it records
/// the violation: none of them is on the list above, so no clause of this service can state
/// a value that walk dropped.
///
/// Decided on the TOP-LEVEL input member the path names, so a constraint broken inside one
/// of those members — a tag's value at `tags.<position>.member.value`, one key of
/// `tagKeys` — is stated the way the member it belongs to is.
#[must_use]
pub fn states_the_submitted_value(path: &str) -> bool {
    matches!(
        path.split('.').next(),
        Some("resourceArn" | "tags" | "tagKeys" | "nextToken")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation of `path`, carrying `value` as the framework's walk stores it.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// For a value held as TEXT the value half is decided by the member, not by the
    /// constraint: every member of the tagging and pagination surface quotes it, and every
    /// other member states none — whichever constraint the value broke.
    #[test]
    fn the_member_decides_the_value_half() {
        let rows: [(&str, &str, bool); 10] = [
            ("the tagging ARN", "resourceArn", true),
            ("a tag value", "tags.1.member.value", true),
            ("a tag key", "tags.2.member.key", true),
            ("the tag list itself", "tags", true),
            ("one named tag key", "tagKeys.3.member", true),
            ("the tag key list", "tagKeys", true),
            ("a listing cursor", "nextToken", true),
            ("a memory id", "memoryId", false),
            ("an actor id list", "actorIds", false),
            (
                "a payload message list",
                "payload.conversational.unified.source.object.messages",
                false,
            ),
        ];
        for (case, path, quoted) in rows {
            let actual = states_the_submitted_value(path);
            assert_eq!(
                actual, quoted,
                "case {case:?}: expected states_the_submitted_value({path:?}) == {quoted}, \
                 got {actual}"
            );
        }
    }

    /// A `@range` bound keeps the number the request carried whichever member broke it, and
    /// no other constraint class gains a value half from this rule.
    ///
    /// The members below are every numeric member of this service's input surface
    /// (`smithy_query` on `CreateSpace`, `UpdateSpace`, `ListSpaces`, `ListEvents`,
    /// `SearchEvents`, `ListMemories`, `SearchMemories` and `MemoryStrategyConfiguration`):
    /// the two expiry windows, the five extraction settings, and the page size.
    #[test]
    fn a_range_bound_keeps_the_number_whichever_member_broke_it() {
        let numeric: [(&str, &str, ViolationKind); 6] = [
            (
                "a space's event expiry window under its floor",
                "eventExpiryDays",
                ViolationKind::MinValue("1".to_string()),
            ),
            (
                "a space's memory expiry window past its ceiling",
                "memoryExpiryDays",
                ViolationKind::MaxValue("3650".to_string()),
            ),
            (
                "a strategy's extraction trigger past its ceiling",
                "memoryStrategies.1.member.configuration.extractEveryNMessages",
                ViolationKind::MaxValue("1000".to_string()),
            ),
            (
                "a strategy's idle timeout under its floor",
                "memoryStrategies.2.member.configuration.idleTimeoutSeconds",
                ViolationKind::MinValue("1".to_string()),
            ),
            (
                "a strategy's seed count past its ceiling",
                "memoryStrategies.1.member.configuration.extractionSeedTopK",
                ViolationKind::MaxValue("20".to_string()),
            ),
            (
                "a listing's page size past its ceiling",
                "maxResults",
                ViolationKind::MaxValue("100".to_string()),
            ),
        ];
        for (case, path, kind) in numeric {
            let broken = violation(path, kind, Some("4096"));
            assert!(
                !withholds_value(&broken),
                "case {case:?}: expected the clause about {path:?} to keep its number, got it \
                 withheld"
            );
        }

        // The same members, broken by a constraint that is not a `@range` bound: nothing
        // about a number is being stated, so the member decides as before.
        let other: [(&str, ViolationKind); 2] = [
            ("spaceId", ViolationKind::Pattern("sp-[a-f0-9]{12}".to_string())),
            ("memoryId", ViolationKind::MaxLength(128)),
        ];
        for (path, kind) in other {
            let broken = violation(path, kind, Some("anything"));
            assert!(
                withholds_value(&broken),
                "case {path:?}: expected the clause withheld, got it quoting its value"
            );
        }
    }

    /// A member that was ABSENT keeps the value half the framework writes for it, whichever
    /// member it is: `Value null at …` states the request's shape, not a value it carried.
    #[test]
    fn an_absent_member_keeps_its_clause() {
        for path in ["memoryId", "resourceArn"] {
            let absent = violation(path, ViolationKind::MissingRequiredMember, None);
            assert!(
                !withholds_value(&absent),
                "case {path:?}: expected the absent-member clause kept, got it withheld"
            );
        }
    }

    /// The whole refusal: the envelope and the requirement are the shared ones, the value
    /// half is this service's choice, and a `@pattern` is quoted without its anchors.
    #[test]
    fn a_refusal_states_the_shared_envelope() {
        let rows: [(&str, Violation, &str); 4] = [
            (
                "a withheld id",
                violation("memoryId", ViolationKind::MaxLength(128), Some(&"q".repeat(129))),
                "1 validation error detected: Value at 'memoryId' failed to satisfy \
                 constraint: Member must have length less than or equal to 128",
            ),
            (
                "a quoted cursor",
                violation("nextToken", ViolationKind::MaxLength(4096), Some("AAAA")),
                "1 validation error detected: Value 'AAAA' at 'nextToken' failed to satisfy \
                 constraint: Member must have length less than or equal to 4096",
            ),
            (
                "a quoted ARN outside its expression, stated over both ARN namespaces",
                violation(
                    "resourceArn",
                    ViolationKind::Pattern("^arn:aws:osm:[a-z0-9-]+$".to_string()),
                    Some("arn:aws:osm:?"),
                ),
                "1 validation error detected: Value 'arn:aws:osm:?' at 'resourceArn' failed \
                 to satisfy constraint: Member must satisfy regular expression pattern: \
                 arn:aws:(ocm|osm):[a-z0-9-]+",
            ),
            (
                "an expression naming no ARN namespace, quoted as the model writes it",
                violation(
                    "spaceId",
                    ViolationKind::Pattern("^sp-[a-f0-9]{12}$".to_string()),
                    Some("sp-not-a-space"),
                ),
                "1 validation error detected: Value at 'spaceId' failed to satisfy \
                 constraint: Member must satisfy regular expression pattern: \
                 sp-[a-f0-9]{12}",
            ),
        ];
        for (case, broken, expected) in rows {
            let refused = stated(&Refusal::Invalid(vec![broken])).expect("a stated refusal");
            assert_eq!(
                refused.code, "ValidationException",
                "case {case:?}: expected ValidationException, got {:?}",
                refused.code
            );
            assert_eq!(
                refused.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                refused.message
            );
        }
    }

    /// A list member that carried one value TWICE is refused with this service's own
    /// sentence: the member, the fixed text, and the value that repeated — never a clause of
    /// the shared envelope and never the framework's unique-values requirement.
    ///
    /// The rows vary what the rule generalises over: which member repeated a value, how that
    /// value is spelled, and how deep in the request it sits.
    #[test]
    fn a_repeated_value_is_stated_as_this_services_own_sentence() {
        // The longest an event id may be (`smithy_query` on `EventId`: length 1..128).
        let longest = "e".repeat(128);
        let rows: [(&str, &str, &str); 4] = [
            ("a batch repeating one event id", "eventIds", "ev-000000000002"),
            ("a batch repeating the longest id", "eventIds", &longest),
            ("a repeated actor id", "actorIds", "actor-7"),
            (
                "a repetition inside a nested member",
                "requests.2.member.eventIds",
                "ev-1",
            ),
        ];
        for (case, member, repeated) in rows {
            let refusal =
                Refusal::Invalid(vec![violation(member, ViolationKind::UniqueItems, Some(repeated))]);
            let refused = stated(&refusal).expect("a stated refusal");
            assert_eq!(
                refused.code, VALIDATION_EXCEPTION,
                "case {case:?}: expected {VALIDATION_EXCEPTION}, got {:?}",
                refused.code
            );
            let expected = format!("{member} must not contain duplicates: {repeated}");
            assert_eq!(
                refused.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                refused.message
            );
        }
    }

    /// A request that ALSO broke a constraint the model declares never reached the
    /// repetition check: it is stated over the declared constraint's clauses alone, counted
    /// without the repetition, and the unique-values requirement is stated nowhere.
    #[test]
    fn a_declared_constraint_is_stated_without_the_repetition() {
        let repetition = violation("eventIds", ViolationKind::UniqueItems, Some("ev-1"));
        let rows: [(&str, Vec<Violation>, &str); 2] = [
            (
                "a repetition beside a list past its maximum",
                vec![
                    violation("eventIds", ViolationKind::MaxLength(10), Some("11 items")),
                    repetition.clone(),
                ],
                "1 validation error detected: Value at 'eventIds' failed to satisfy \
                 constraint: Member must have length less than or equal to 10",
            ),
            (
                "a repetition beside an id outside its expression",
                vec![
                    repetition.clone(),
                    violation(
                        "spaceId",
                        ViolationKind::Pattern("^sp-[a-f0-9]{12}$".to_string()),
                        Some("sp-not-a-space"),
                    ),
                ],
                "1 validation error detected: Value at 'spaceId' failed to satisfy \
                 constraint: Member must satisfy regular expression pattern: \
                 sp-[a-f0-9]{12}",
            ),
        ];
        for (case, violations, expected) in rows {
            let refused = stated(&Refusal::Invalid(violations)).expect("a stated refusal");
            assert_eq!(
                refused.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                refused.message
            );
            assert!(
                !refused.message.contains("unique values"),
                "case {case:?}: expected no unique-values requirement, got {:?}",
                refused.message
            );
        }
    }

    /// A repetition the validating walk could not name — a `@sensitive` member's value, which
    /// that walk drops as it records the violation — keeps the clause the envelope states for
    /// it, rather than a sentence with nothing where the value goes.
    #[test]
    fn a_withheld_repetition_keeps_the_envelope() {
        let withheld = Violation {
            path: "payload.conversational.unified.source.object.messages".to_string(),
            kind: ViolationKind::UniqueItems,
            value: None,
            sensitive: true,
        };
        let refused = stated(&Refusal::Invalid(vec![withheld])).expect("a stated refusal");
        assert!(
            !refused.message.contains("must not contain duplicates"),
            "case a withheld repetition: expected the envelope's clause, got {:?}",
            refused.message
        );
    }

    /// An authentication refusal is not an input-constraint failure: it keeps the
    /// framework's own code and wording.
    #[test]
    fn an_unauthenticated_caller_keeps_the_framework_wording() {
        assert!(
            stated(&Refusal::Unauthenticated).is_none(),
            "case authentication: expected the framework's own wording, got a reworded refusal"
        );
    }
}
