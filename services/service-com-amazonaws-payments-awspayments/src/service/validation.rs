// SPDX-License-Identifier: CC0-1.0

//! How this service states a request whose own members failed validation.
//!
//! The model gives this service a STRUCTURED refusal: `ValidationException` carries a
//! `reason` and a `fieldList` beside its `message` — "the request isn't valid. Check
//! `reason` and `fieldList` for the cause" — and
//! `ValidationExceptionReason$FIELD_VALIDATION_FAILED` is documented as "one or more members
//! failed validation. `fieldList` names them". So the message states only HOW MANY members
//! failed ([`crate::state::refusals::validation_errors_detected`]) and each member's own
//! requirement travels in its `fieldList` entry, where a client reads which member to correct;
//! no submitted value is quoted anywhere in it.
//!
//! The framework's centralized walk validates a request AFTER the handler-facing gate and
//! words its refusal as a bare code and message, which cannot carry `reason` or `fieldList` —
//! so the refusal is produced HERE, in front of the operation, from the same violations that
//! walk would find: [`::service_common::validation::refusing_violations`] runs the framework's
//! own deserializer and `constraints::validate` over the built input, so this layer cannot
//! find a different set of violations from the walk behind it. A request it finds nothing
//! wrong with is handed on unchanged, and a body the codec cannot build an input from at all
//! leaves no member to name, so it is left to the framework's own rendering.
//!
//! # What a `fieldList` entry names, and what it states
//!
//! `ValidationExceptionField$name` is "the name of the request member that failed validation.
//! For a member nested inside another member, the name is a path from the request root, with
//! the segments separated by periods" — a path a client can map back onto the request it sent.
//! The validating walk steps into a COLLECTION's element by position
//! (`<member>.<1-based position>.member`), which names a member of the list SHAPE and no
//! member of the request, so a constraint an element broke is stated at the collection member
//! that holds it, with the element shape's whole declared requirement set nested in the one
//! sentence the tree writes for that
//! ([`::service_common::validation_message::element_set_requirement`]).
//!
//! Nothing about the SENTENCE each entry states is this module's: the requirement is taken out
//! of the framework's own clause
//! ([`::service_common::validation_message::requirement`]), so a refusal this gate words and
//! one a handler words cannot read differently. Three things about the rendering are this
//! service's, each read off the MODEL rather than off a table of member names:
//!
//! * the ORDER an enumerated type's admissible values are listed in, which its recorded
//!   refusals show is the walk of a 32-bucket table of those values
//!   ([`::service_common::validation_message::hashed_enum_order`], the tree's one home for
//!   that derivation) rather than the order the model declares them in; it is computed from the
//!   values, so it is wired in for EVERY enum of this model rather than for a table of them;
//! * the EXPRESSION a `@pattern` requirement quotes, which is the expression a value has to
//!   satisfy and not the model's whole-value wrapping of it, so the pair of anchors that
//!   wrapping adds is dropped ([`::service_common::validation::unanchored`]). The check itself
//!   still runs the model's pattern as written;
//! * the one requirement a member that names a RESOURCE states. A member modelled as the
//!   whole-value alternation of one of this service's resource ARNs and the bare id of the
//!   same resource is one value with one rule — be a valid ARN or id of that resource — so
//!   every constraint of it states that rule ([`crate::state::refusals::valid_arn_or_id`])
//!   rather than whichever half of it a particular value happened to break. The resource is
//!   read out of the member's own expression ([`addressed_resource`]), so a member the model
//!   gains needs no row here.
//!
//! The ORDER the entries themselves come in is the walk's, with one member's own clauses
//! stating the EXPRESSION it must match before the bounds on it
//! ([`::service_common::validation_message::in_pattern_first_order`]): the expression is the
//! shape of the value and every bound is a measure of it.
//!
//! # Two layers, two count sentences
//!
//! That last rule is not a rendering of a modelled constraint but a CHECK OF ITS OWN, and its
//! recorded refusals open with AWS's own validation sentence, the count word agreeing in
//! number ([`crate::state::refusals::validation_errors_counted`]), where the refusals of this
//! service's modelled constraints open with the parenthesised plural whatever the count
//! ([`crate::state::refusals::validation_errors_detected`]). Each layer words its own refusal,
//! so a request the resource-naming check refuses is stated as THAT rule alone — the rule is
//! about the whole of such a value — and everything else is the modelled constraints the
//! validating walk reported.

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_schema::Schema;
use ::service_common::validation::{list_of_element, refusing_violations, unanchored};
use ::service_common::validation_message::{
    declared_pattern, element_constraint_set, element_set_requirement, hashed_enum_order,
    in_pattern_first_order, requirement,
};
use ::smithy_server_runtime::{Operation, ServerHttpProtocol, Violation, ViolationKind};

use crate::ops::types::ValidationException;
use crate::state::refusals;

/// The status the model binds `ValidationException` to (`@httpError(400)`), and its wire name.
pub const VALIDATION_STATUS: u16 = 400;
pub const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The modelled refusal of `req`'s own members, or `None` when nothing about them refuses it.
///
/// Every violation the framework's walk would find, stated as this service states them (see
/// the module docs). Only the collecting half is per operation — the input TYPE is what the
/// request is read into, and that type's SCHEMA is what a member's own requirement is read off
/// — so the wording below is one body for all of them.
#[must_use]
pub fn refusal_of<Op: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<ValidationException> {
    stated(
        &refusing_violations::<Op>(protocol, req),
        <Op as Operation>::INPUT_SCHEMA,
    )
}

/// How this service words the members `violations` refuses, or `None` for none of them.
///
/// `input` is the modelled input those violations were found in, which is where a member's
/// own requirement and a collection's element requirements are read from.
///
/// TWO LAYERS answer here, and a request either layer refuses is refused by the FIRST of them
/// that has something to say: this service's own check of what a member that names a resource
/// has to BE ([`addressed_rule`]) is about the whole of such a value, so a request it refuses
/// is stated as that one rule — in that layer's own words, under its own count sentence — and
/// everything else is the modelled constraints the validating walk reported.
///
/// An entry already stated is not stated again ([`once_each`]).
#[must_use]
fn stated(violations: &[Violation], input: &'static Schema) -> Option<ValidationException> {
    if violations.is_empty() {
        return None;
    }
    let ordered = in_pattern_first_order(violations);
    let refused = once_each(
        ordered
            .iter()
            .filter_map(|violation| addressed_rule(violation, input)),
    );
    if !refused.is_empty() {
        return Some(refusals::members_failing_their_own_rule(&refused));
    }
    let fields = once_each(
        ordered
            .iter()
            .map(|violation| stated_field(violation, input)),
    );
    Some(refusals::field_validation_failed(&fields))
}

/// `entries` with an entry already stated left out, in the order they were first stated.
///
/// Two constraints that state one requirement — a value both outside its length and outside
/// the one rule its member carries, two elements of one collection outside the set their
/// element shape declares — are one thing for a client to correct, and the message counts the
/// entries.
fn once_each(entries: impl Iterator<Item = (String, String)>) -> Vec<(String, String)> {
    let mut stated: Vec<(String, String)> = Vec::new();
    for entry in entries {
        if !stated.contains(&entry) {
            stated.push(entry);
        }
    }
    stated
}

/// What this service's own check of a member that NAMES A RESOURCE states about `violation`,
/// and `None` when the violation is about any other member.
///
/// Such a member is one value with one rule — be a valid ARN or id of the resource it names —
/// so every constraint of it states that rule rather than whichever half of it a particular
/// value happened to break.
fn addressed_rule(violation: &Violation, input: &'static Schema) -> Option<(String, String)> {
    let resource = addressed_resource(input, &violation.path)?;
    Some((violation.path.clone(), refusals::valid_arn_or_id(&resource)))
}

/// The `fieldList` entry one violation of a MODELLED constraint becomes: the request member it
/// is about, and the requirement that member states.
fn stated_field(violation: &Violation, input: &'static Schema) -> (String, String) {
    match collected_element(&violation.path, input) {
        Some((collection, declared)) => {
            let requirements: Vec<String> =
                declared.into_iter().map(stated_requirement).collect();
            (
                collection.to_string(),
                element_set_requirement(&requirements),
            )
        }
        None => (
            violation.path.clone(),
            stated_requirement(violation.kind.clone()),
        ),
    }
}

/// The COLLECTION member of `input` whose ELEMENT `path` names, with that collection's
/// element shape's whole declared constraint set.
///
/// `None` for a path naming a member rather than an element of one, and for a collection
/// whose elements this model constrains in no way — there is nothing to state at the
/// collection for those, so the walk's own path stands.
fn collected_element<'p>(
    path: &'p str,
    input: &'static Schema,
) -> Option<(&'p str, Vec<ViolationKind>)> {
    let collection = list_of_element(path)?;
    let declared = element_constraint_set(&[input], collection)?;
    Some((collection, declared))
}

/// The framework's own sentence for one constraint, in this service's two renderings: an
/// enumerated type's value set in the order this front door walks its table of those values,
/// and a `@pattern` as the expression a value has to satisfy rather than as the model's
/// whole-value wrapping of it.
fn stated_requirement(kind: ViolationKind) -> String {
    requirement(match kind {
        ViolationKind::Pattern(expression) => ViolationKind::Pattern(unanchored(&expression)),
        ViolationKind::EnumValue(declared) => ViolationKind::EnumValue(
            hashed_enum_order(&declared)
                .into_iter()
                .map(str::to_string)
                .collect(),
        ),
        other => other,
    })
}

/// The resource the member of `input` at `path` names by EITHER its ARN or its bare id, and
/// `None` for every other member.
///
/// Read off that member's own modelled expression ([`arn_or_id_resource`]) rather than off a
/// list of members, so a member the model gains needs no row here.
fn addressed_resource(input: &'static Schema, path: &str) -> Option<String> {
    arn_or_id_resource(declared_pattern(input, path)?)
}

/// The resource `expression` admits by EITHER its ARN or its bare id, and `None` for an
/// expression that is not that alternation.
///
/// `expression` is a `@pattern` as the model writes it: the pair of anchors a whole-value
/// match is wrapped in, around exactly two branches — an ARN of one of this service's
/// resources, and the bare id of the same resource. The resource is the ARN's own
/// resource-type field, which an ARN carries literally; its words are separated, as the
/// sentence naming it reads them, because an ARN joins them with hyphens. An expression whose
/// branches are anything else — or one whose resource type is itself an expression rather
/// than a literal — names no resource, so its member keeps the framework's own sentences.
fn arn_or_id_resource(expression: &str) -> Option<String> {
    let inner = expression.strip_prefix("^(")?.strip_suffix(")$")?;
    let branches: Vec<&str> = inner.split('|').collect();
    let [first, second] = branches.as_slice() else {
        return None;
    };
    // Either branch may be written first; the ARN is the one spelling an ARN, and the id
    // branch names no field of one.
    let (arn, id) = if first.starts_with(ARN_OPENING) {
        (*first, *second)
    } else {
        (*second, *first)
    };
    if !arn.starts_with(ARN_OPENING) || id.contains(ARN_FIELD_SEPARATOR) {
        return None;
    }
    // An ARN's fields: `arn`, the partition, the service, the Region, the account, and the
    // resource — whose own first field is the type of resource it names.
    let resource = arn.splitn(ARN_FIELDS, ARN_FIELD_SEPARATOR).nth(ARN_FIELDS - 1)?;
    let named = resource.split([ARN_FIELD_SEPARATOR, '/']).next()?;
    (!named.is_empty()
        && named
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte == b'-'))
    .then(|| named.replace('-', " "))
}

/// What the ARN branch of such an expression opens with, how many fields an ARN has, and what
/// separates them (`arn:<partition>:<service>:<region>:<account>:<resource>`).
const ARN_OPENING: &str = "arn:";
const ARN_FIELDS: usize = 6;
const ARN_FIELD_SEPARATOR: char = ':';

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        BATCH_GET_FINANCIAL_RECORD_INPUT_SCHEMA, GET_ACCOUNT_BALANCE_INPUT_SCHEMA,
        GET_FINANCIAL_RECORD_INPUT_SCHEMA, GET_PAYMENT_INSTRUMENT_INPUT_SCHEMA,
        LIST_FINANCIAL_RECORDS_INPUT_SCHEMA,
    };

    /// One violation of `kind` at `path`, as the framework's walk reports one.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some("whatever the caller sent".to_string()),
            sensitive: false,
        }
    }

    /// The members of `BalanceType`, in the order the model declares them
    /// (`smithy_query(query="shape",shape="BalanceType")`).
    fn balance_types() -> Vec<String> {
        ["INVOICES_DUE", "INVOICES_PAST_DUE", "OUTSTANDING_CREDIT_MEMOS"]
            .into_iter()
            .map(str::to_string)
            .collect()
    }

    /// The `fieldList` of the refusal `violations` of `input` produce, as `(name, message)`.
    fn field_list(violations: &[Violation], input: &'static Schema) -> Vec<(String, String)> {
        stated(violations, input)
            .and_then(|refusal| refusal.field_list)
            .unwrap_or_default()
            .into_iter()
            .map(|field| (field.name, field.message))
            .collect()
    }

    /// RULE: the message of a refusal of this service's MODELLED constraints counts the failed
    /// members and states nothing else — no member name, no submitted value — whatever
    /// constraint each one broke.
    #[test]
    fn the_message_counts_the_failed_members_and_quotes_nothing() {
        let rows: &[(&str, &'static Schema, Vec<Violation>, &str)] = &[
            (
                "one member",
                GET_ACCOUNT_BALANCE_INPUT_SCHEMA,
                vec![violation(
                    "balanceType",
                    ViolationKind::EnumValue(balance_types()),
                )],
                "1 validation error(s) detected",
            ),
            (
                "two members",
                LIST_FINANCIAL_RECORDS_INPUT_SCHEMA,
                vec![
                    violation("types", ViolationKind::MissingRequiredMember),
                    violation("nextToken", ViolationKind::MinLength(1)),
                ],
                "2 validation error(s) detected",
            ),
            (
                "a nested member",
                BATCH_GET_FINANCIAL_RECORD_INPUT_SCHEMA,
                vec![violation(
                    "keys.1.member.identifier",
                    ViolationKind::MaxLength(64),
                )],
                "1 validation error(s) detected",
            ),
        ];
        for (case, input, violations, expected) in rows {
            let refusal = stated(violations, input).unwrap_or_else(|| {
                panic!("case {case:?}: violations must produce a refusal, got none")
            });
            assert_eq!(
                refusal.message, *expected,
                "case {case:?}: expected the count alone, got {:?}",
                refusal.message
            );
            assert_eq!(
                refusal.reason,
                refusals::REASON_FIELD_VALIDATION_FAILED,
                "case {case:?}: expected the modelled reason, got {:?}",
                refusal.reason
            );
            let listed: Vec<String> = refusal
                .field_list
                .unwrap_or_default()
                .into_iter()
                .map(|field| field.name)
                .collect();
            let expected_members: Vec<String> = violations
                .iter()
                .map(|violated| violated.path.clone())
                .collect();
            assert_eq!(
                listed, expected_members,
                "case {case:?}: expected fieldList to name every failed member, got {listed:?}"
            );
        }
        assert!(
            stated(&[], GET_ACCOUNT_BALANCE_INPUT_SCHEMA).is_none(),
            "case \"no violation\": a request nothing refuses must not be refused"
        );
    }

    /// RULE: a `fieldList` entry states the requirement the model declares for that member —
    /// the framework's own sentence for the constraint — and never the value the request
    /// carried.
    #[test]
    fn a_field_entry_states_the_requirement_and_not_the_value() {
        // (case, the violation, the requirement it states)
        let rows: &[(&str, ViolationKind, &str)] = &[
            (
                "an absent required member",
                ViolationKind::MissingRequiredMember,
                "Member must not be null",
            ),
            (
                "a short value",
                ViolationKind::MinLength(1),
                "Member must have length greater than or equal to 1",
            ),
            (
                "a long value",
                ViolationKind::MaxLength(2048),
                "Member must have length less than or equal to 2048",
            ),
            (
                "a small number",
                ViolationKind::MinValue("1".to_string()),
                "Member must have value greater than or equal to 1",
            ),
            (
                "a large number",
                ViolationKind::MaxValue("100".to_string()),
                "Member must have value less than or equal to 100",
            ),
            (
                "a repeated element",
                ViolationKind::UniqueItems,
                "Member must have unique values",
            ),
        ];
        for (case, kind, expected) in rows {
            let stated = stated_requirement(kind.clone());
            assert_eq!(
                stated, *expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
            assert!(
                !stated.contains("whatever the caller sent"),
                "case {case:?}: the requirement must quote no submitted value, got {stated:?}"
            );
        }
    }

    /// RULE: a `@pattern` requirement quotes the expression a value has to satisfy — the
    /// model's text without the pair of anchors its whole-value wrapping adds — and an
    /// expression the model does not wrap that way is quoted as written.
    #[test]
    fn a_pattern_requirement_quotes_the_expression_without_its_whole_value_anchors() {
        // Every modelled expression of this service, as the model writes it
        // (`smithy_query(query="shape",shape="<target>")`), and what a refusal quotes.
        let rows: &[(&str, &str, &str)] = &[
            (
                "FinancialRecordIdentifier",
                "^[A-Z]{2,3}-[0-9]{4}-[0-9]{4}-[0-9]{4}(-[0-9]{4})?$",
                "[A-Z]{2,3}-[0-9]{4}-[0-9]{4}-[0-9]{4}(-[0-9]{4})?",
            ),
            (
                "InvoiceId",
                r"^\S(.*\S)?$",
                r"\S(.*\S)?",
            ),
            (
                "PaymentInstrumentIdentifier",
                "^(arn:[a-z0-9-]+:payments::[0-9]{12}:payment-instrument:[a-z0-9-]{1,64}\
                 |[a-z0-9-]{1,64})$",
                "(arn:[a-z0-9-]+:payments::[0-9]{12}:payment-instrument:[a-z0-9-]{1,64}\
                 |[a-z0-9-]{1,64})",
            ),
            // An expression carrying no such pair, and one anchored at a single end, state
            // no whole-value match for the rendering to invert.
            ("anchored at neither end", "[0-9]{4}", "[0-9]{4}"),
            ("anchored at the open alone", "^[0-9]{4}", "^[0-9]{4}"),
            ("anchored at the close alone", "[0-9]{4}$", "[0-9]{4}$"),
        ];
        for (case, declared, expected) in rows {
            let stated = stated_requirement(ViolationKind::Pattern((*declared).to_string()));
            assert_eq!(
                stated,
                format!("Member must satisfy regular expression pattern: {expected}"),
                "case {case:?}: expected the expression without its whole-value anchors, got \
                 {stated:?}"
            );
        }
    }

    /// RULE: an enumerated type's admissible values are listed in the order this front door
    /// walks its table of them, which is a function of the values and not of the order the
    /// model declares them in.
    #[test]
    fn an_enum_value_set_is_listed_in_the_front_doors_own_order() {
        let stated = stated_requirement(ViolationKind::EnumValue(balance_types()));
        assert_eq!(
            stated,
            "Member must satisfy enum value set: [INVOICES_PAST_DUE, OUTSTANDING_CREDIT_MEMOS, \
             INVOICES_DUE]",
            "case \"BalanceType\": expected the front door's listing order, got {stated:?}"
        );
        // The order belongs to the VALUES, so the order they reach the clause in does not
        // change it: a set with no two values in one bucket is stated alike either way.
        let mut reversed = balance_types();
        reversed.reverse();
        let from_reversed = stated_requirement(ViolationKind::EnumValue(reversed));
        assert_eq!(
            from_reversed, stated,
            "case \"BalanceType reversed\": expected one listing however the values arrive, got \
             {from_reversed:?}"
        );
    }

    /// RULE: a constraint one ELEMENT of a collection broke is stated at the collection member
    /// the request carries, with the element shape's whole declared requirement set nested in
    /// the one sentence a collection's clause states.
    #[test]
    fn an_elements_constraint_is_stated_at_the_collection_member() {
        /// The requirement set `FinancialRecordType`'s values make, in this front door's
        /// listing order.
        const RECORD_TYPE_SET: &str =
            "Member must satisfy constraint: [Member must satisfy enum value set: [CREDIT_MEMO, \
             INVOICE]]";
        let declared =
            || ViolationKind::EnumValue(vec!["INVOICE".to_string(), "CREDIT_MEMO".to_string()]);
        // (case, the element paths the walk reported) — each stated at the list member, once
        // however many of its elements broke the set.
        let rows: &[(&str, &[&str])] = &[
            ("the first element", &["types.1.member"]),
            ("an element further along", &["types.7.member"]),
            ("the last element the member admits", &["types.20.member"]),
            (
                "two elements of one collection",
                &["types.1.member", "types.3.member"],
            ),
        ];
        for (case, paths) in rows {
            let violations: Vec<Violation> = paths
                .iter()
                .map(|path| violation(path, declared()))
                .collect();
            let listed = field_list(&violations, LIST_FINANCIAL_RECORDS_INPUT_SCHEMA);
            assert_eq!(
                listed,
                vec![("types".to_string(), RECORD_TYPE_SET.to_string())],
                "case {case:?}: expected the collection member and its element requirements, \
                 got {listed:?}"
            );
        }
        // The collection ITSELF outside its own constraint is the collection's own clause,
        // not its elements'.
        let own = field_list(
            &[violation("types", ViolationKind::UniqueItems)],
            LIST_FINANCIAL_RECORDS_INPUT_SCHEMA,
        );
        assert_eq!(
            own,
            vec![(
                "types".to_string(),
                "Member must have unique values".to_string()
            )],
            "case \"the collection's own constraint\": expected the member's own requirement, \
             got {own:?}"
        );
        // A member nested inside an element is a path from the request root, so it keeps it.
        let nested = field_list(
            &[violation(
                "keys.1.member.identifier",
                ViolationKind::MinLength(17),
            )],
            BATCH_GET_FINANCIAL_RECORD_INPUT_SCHEMA,
        );
        assert_eq!(
            nested,
            vec![(
                "keys.1.member.identifier".to_string(),
                "Member must have length greater than or equal to 17".to_string()
            )],
            "case \"a member nested inside an element\": expected the path from the request \
             root, got {nested:?}"
        );
    }

    /// RULE: a member modelled as the whole-value alternation of one of this service's
    /// resource ARNs and that resource's bare id states ONE requirement — be a valid ARN or id
    /// of that resource — whichever of its constraints the value broke; every other member
    /// states the constraint it broke.
    #[test]
    fn a_member_naming_a_resource_states_the_one_rule_it_carries() {
        const INSTRUMENT_RULE: &str = "Member must be a valid payment instrument ARN or id";
        // Every constraint `GetPaymentInstrumentRequest$identifier` declares
        // (`smithy_query(query="shape",shape="PaymentInstrumentIdentifier")`: @required,
        // @length 1..128, @pattern over the ARN or the id).
        let instrument: &[(&str, ViolationKind)] = &[
            ("an absent identifier", ViolationKind::MissingRequiredMember),
            ("an empty identifier", ViolationKind::MinLength(1)),
            ("an over-long identifier", ViolationKind::MaxLength(128)),
            (
                "an identifier that is neither an ARN nor an id",
                ViolationKind::Pattern(
                    "^(arn:[a-z0-9-]+:payments::[0-9]{12}:payment-instrument:[a-z0-9-]{1,64}\
                     |[a-z0-9-]{1,64})$"
                        .to_string(),
                ),
            ),
        ];
        for (case, kind) in instrument {
            let refusal = stated(
                &[violation("identifier", kind.clone())],
                GET_PAYMENT_INSTRUMENT_INPUT_SCHEMA,
            )
            .unwrap_or_else(|| panic!("case {case:?}: such a member must be refused, got none"));
            let listed: Vec<(String, String)> = refusal
                .field_list
                .clone()
                .unwrap_or_default()
                .into_iter()
                .map(|field| (field.name, field.message))
                .collect();
            assert_eq!(
                listed,
                vec![("identifier".to_string(), INSTRUMENT_RULE.to_string())],
                "case {case:?}: expected the one rule the member carries, got {listed:?}"
            );
            // This layer's own count sentence, the count word agreeing in number.
            assert_eq!(
                refusal.message, "1 validation error detected",
                "case {case:?}: expected this check's own count sentence, got {:?}",
                refusal.message
            );
        }
        // Two of them together are still that one rule, stated once.
        let both = field_list(
            &[
                violation("identifier", ViolationKind::MaxLength(128)),
                violation(
                    "identifier",
                    ViolationKind::Pattern("^(arn:x|y)$".to_string()),
                ),
            ],
            GET_PAYMENT_INSTRUMENT_INPUT_SCHEMA,
        );
        assert_eq!(
            both,
            vec![("identifier".to_string(), INSTRUMENT_RULE.to_string())],
            "case \"two constraints of one such member\": expected the rule stated once, got \
             {both:?}"
        );
        // A member of the same NAME whose modelled expression is not that alternation states
        // the constraint it broke: the rule is about what the member is, not what it is called.
        let record = field_list(
            &[violation("identifier", ViolationKind::MinLength(17))],
            GET_FINANCIAL_RECORD_INPUT_SCHEMA,
        );
        assert_eq!(
            record,
            vec![(
                "identifier".to_string(),
                "Member must have length greater than or equal to 17".to_string()
            )],
            "case \"a member that names no resource\": expected the broken constraint, got \
             {record:?}"
        );
    }

    /// RULE: the resource such a member names is the resource type its own ARN field carries,
    /// with the words an ARN joins by hyphens separated — and an expression that is not that
    /// alternation names no resource.
    #[test]
    fn the_resource_is_read_off_the_members_own_expression() {
        // (case, the expression, the resource it names)
        let rows: &[(&str, &str, Option<&str>)] = &[
            (
                "the modelled instrument identifier",
                "^(arn:[a-z0-9-]+:payments::[0-9]{12}:payment-instrument:[a-z0-9-]{1,64}\
                 |[a-z0-9-]{1,64})$",
                Some("payment instrument"),
            ),
            (
                "a one-word resource",
                "^(arn:[a-z0-9-]+:payments::[0-9]{12}:invoice:[a-z0-9-]{1,64}|[a-z0-9-]{1,64})$",
                Some("invoice"),
            ),
            (
                "a resource ARN that names its resource with a slash",
                "^(arn:[a-z0-9-]+:payments::[0-9]{12}:credit-memo/[a-z0-9-]{1,64}\
                 |[a-z0-9-]{1,64})$",
                Some("credit memo"),
            ),
            (
                "the id branch written first",
                "^([a-z0-9-]{1,64}|arn:[a-z0-9-]+:payments::[0-9]{12}:payment-instrument\
                 :[a-z0-9-]{1,64})$",
                Some("payment instrument"),
            ),
            // Expressions that are NOT an ARN-or-id alternation name no resource.
            ("no alternation at all", r"^\S(.*\S)?$", None),
            (
                "an alternation of two ids",
                "^([a-z0-9-]{1,64}|[A-Z0-9-]{1,64})$",
                None,
            ),
            (
                "an ARN whose resource type is itself an expression",
                "^(arn:[a-z0-9-]+:payments::[0-9]{12}:[a-z]{1,16}:[a-z0-9-]{1,64}\
                 |[a-z0-9-]{1,64})$",
                None,
            ),
            (
                "an expression the model does not wrap as a whole-value match",
                "(arn:aws:payments::123456789012:payment-instrument:x|y)",
                None,
            ),
        ];
        for (case, expression, expected) in rows {
            let named = arn_or_id_resource(expression);
            assert_eq!(
                named.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {named:?}"
            );
        }
    }

    /// RULE: one member's own clauses state the EXPRESSION it must match before the bounds on
    /// it, and the members themselves stay in the order the validating walk found them.
    #[test]
    fn a_members_expression_is_stated_before_the_bounds_on_it() {
        // The expression and the floor `GetFinancialRecordRequest$identifier` declares, as the
        // walk reports them: the bounds first, the expression after.
        let expression = "^[A-Z]{2,3}-[0-9]{4}-[0-9]{4}-[0-9]{4}(-[0-9]{4})?$";
        let listed = field_list(
            &[
                violation("identifier", ViolationKind::MinLength(17)),
                violation(
                    "identifier",
                    ViolationKind::Pattern(expression.to_string()),
                ),
            ],
            GET_FINANCIAL_RECORD_INPUT_SCHEMA,
        );
        assert_eq!(
            listed,
            vec![
                (
                    "identifier".to_string(),
                    "Member must satisfy regular expression pattern: \
                     [A-Z]{2,3}-[0-9]{4}-[0-9]{4}-[0-9]{4}(-[0-9]{4})?"
                        .to_string()
                ),
                (
                    "identifier".to_string(),
                    "Member must have length greater than or equal to 17".to_string()
                ),
            ],
            "case \"a value outside both its expression and its floor\": expected the \
             expression first, got {listed:?}"
        );
        // The members keep the walk's own order, whichever of them carries the expression.
        let members = field_list(
            &[
                violation("identifier", ViolationKind::MinLength(17)),
                violation(
                    "invoiceIdentifier",
                    ViolationKind::Pattern(r"^\S(.*\S)?$".to_string()),
                ),
            ],
            GET_FINANCIAL_RECORD_INPUT_SCHEMA,
        );
        let named: Vec<&str> = members.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            named,
            vec!["identifier", "invoiceIdentifier"],
            "case \"two members\": expected the walk's own order of members, got {named:?}"
        );
    }
}
