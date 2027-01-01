// SPDX-License-Identifier: CC0-1.0

//! One CLAUSE of the model-level constraint walk's envelope, as IAM states it.
//!
//! The walk hands [`crate::service`] one [`Violation`] per constraint a request broke, and
//! the framework renders each as `Value '<the value>' at '<member>' failed to satisfy
//! constraint: <requirement>`. IAM states three of those halves differently, and this module
//! is where each difference is applied — per CLAUSE, before the envelope is rendered, so the
//! envelope, the member path and the requirement stay the framework's and cannot drift:
//!
//! * the VALUE half is dropped. A refusal of IAM's states the member and the requirement and
//!   nothing the request carried — for a value outside a declared bound, and, for a member of
//!   the input ITSELF, outside an enumerated set or outside its `@pattern`; and for a SCALAR
//!   member that was absent. The members whose clause AWS DOES quote the submitted value in
//!   are named per member, where the other per-member readings of a refusal live
//!   ([`crate::state::clause_quotes_the_submitted_value`]), and keep the framework's clause
//!   whole;
//! * a `@pattern` requirement about a value reached OUTSIDE every collection of the input —
//!   a member of the input itself, or one reached through the structures and unions it nests
//!   — quotes the expression the way AWS publishes one for the MEMBER
//!   ([`quoted_pattern_at`]: without the pair of anchors the model writes around a whole-value
//!   expression, except for the expressions this service publishes as the model declares them
//!   and the members it publishes a class of their own for). The CHECK still runs the model's
//!   pattern as written; only the rendering drops the pair. A `@pattern` requirement about a
//!   value reached INSIDE one of the input's COLLECTIONS keeps the framework's own clause
//!   instead — the value it carried and the expression as the model writes it — which is the
//!   clause this service answers one with (`tests/all/nested_member_clause_wording.rs`,
//!   `tests/all/server_certificate_untag_input_bounds.rs`). A value outside an enumerated
//!   SET is NOT split that way: its clause states the member and the admissible set alone
//!   wherever the value sat (`tests/all/nested_enum_clause_wording.rs`,
//!   `tests/all/enum_refusal_wording.rs`);
//! * an enumerated set is stated in the order IAM publishes for that enum
//!   ([`PUBLISHED_ENUM_ORDERS`]) rather than the model's declaration order, wherever the
//!   value sat.
//!
//! One class is not a difference in a clause's halves but in WHERE the clause is stated: a
//! constraint one of a list's ELEMENTS broke is stated at the LIST member, over the element
//! shape's whole declared constraint set, which [`super::element_clauses`] owns and
//! [`stated_clause`] asks before any of the rules above.
//!
//! The one clause that KEEPS the `null` the framework writes is an absent member whose model
//! type is a COLLECTION ([`names_a_collection`]): a list or a map has no scalar rendering, so
//! the clause states the absence itself, where a scalar member's clause states nothing at
//! all. Which members those are comes from the model, read off the generated schemas
//! ([`SHAPES_DECLARING_A_REQUIRED_COLLECTION_MEMBER`]) rather than named here.
//!
//! Every rule covers its whole CLASS rather than one member: the bound, the set, the pattern
//! and the member path all come from the model, so the same rule answers for every member of
//! every operation that carries one (`tests/all/range_refusal_wording.rs`,
//! `tests/all/enum_refusal_wording.rs`, `tests/all/validation_error_clauses.rs`,
//! `tests/all/nested_member_clause_wording.rs`).

use std::collections::BTreeSet;
use std::sync::LazyLock;

use aws_smithy_schema::{Schema, ShapeType};
use aws_smithy_schema_server::constraints;
use aws_smithy_schema_server::{Violation, ViolationKind};

/// The admissible value sets this service states in an order of its OWN, each written in
/// the order IAM publishes for that enum.
///
/// A refusal of a value outside an enumerated set states the set, and the order it is
/// stated in belongs to the service: for some of IAM's enums it is not the order the model
/// happens to declare the values in. Where the two differ the published order is carried
/// here and replaces the renderer's; a set this table does not name keeps the model's
/// order, which is what the framework already states.
///
/// SOURCE, for adding an enum: the order AWS itself states the set in — the `Valid Values`
/// listing for that member in the IAM API Reference, or the bracketed set in IAM's own
/// refusal of a value outside it. That is AWS data about the enum, so an entry is added
/// only when such a statement is in hand and it disagrees with the model's declaration
/// order; an enum nobody has that for is simply absent from this table, which is why the
/// table is short rather than one entry per enum.
///
/// An entry is matched by its MEMBERSHIP — the set of values, in any order — so it answers
/// for the enum itself rather than for one member referencing it, and every member
/// targeting that enum, in any operation, is stated the same way.
const PUBLISHED_ENUM_ORDERS: &[&[&str]] = &[
    // The scope of a managed-policy listing (`iam#policyScopeType`, declared by the model
    // as `All, AWS, Local`).
    &["All", "Local", "AWS"],
    // The token version the account's global STS endpoint issues
    // (`iam#globalEndpointTokenVersion`, declared by the model as `v1Token, v2Token`).
    &["v2Token", "v1Token"],
    // The status of a credential IAM holds — an access key, an SSH public key, a signing
    // certificate, a service-specific credential (`iam#statusType`, declared by the model as
    // `Active, Inactive, Expired`). Every member of this service targeting that enum is
    // stated this way, since the order belongs to the enum rather than to one member.
    &["Expired", "Active", "Inactive"],
    // The mode a SAML provider's assertion encryption is held to
    // (`iam#assertionEncryptionModeType`, declared by the model as `Required, Allowed`).
    &["Allowed", "Required"],
    // The kind of entity a managed-policy attachment listing is narrowed to (`iam#EntityType`,
    // declared by the model as `User, Role, Group, LocalManagedPolicy, AWSManagedPolicy`),
    // reached through `ListEntitiesForPolicy$EntityFilter` and through the `Filter` of an
    // authorization-details read.
    &[
        "LocalManagedPolicy",
        "User",
        "AWSManagedPolicy",
        "Role",
        "Group",
    ],
    // The type of a context key a simulation is given (`iam#ContextKeyTypeEnum`, declared by
    // the model as `string, stringList, numeric, numericList, boolean, booleanList, ip,
    // ipList, binary, binaryList, date, dateList`), reached through the `ContextEntries` of
    // both simulations.
    &[
        "binary",
        "ipList",
        "booleanList",
        "ip",
        "boolean",
        "numericList",
        "dateList",
        "numeric",
        "date",
        "stringList",
        "string",
        "binaryList",
    ],
];

/// The order this service states the admissible set `allowed` in, or `None` when the
/// model's own order stands.
///
/// The match is on membership and size, never on position, so a model that reordered its
/// own declaration of the same enum would still be stated in the published order.
///
/// Read by the clause stated at a COLLECTION member as well ([`super::element_clauses`]),
/// whose nested set states an enumerated element's admissible values: the order belongs to
/// the enum, so it is the same wherever the set is stated.
pub(super) fn published_enum_order(allowed: &[String]) -> Option<&'static [&'static str]> {
    PUBLISHED_ENUM_ORDERS.iter().copied().find(|published| {
        published.len() == allowed.len()
            && published
                .iter()
                .all(|value| allowed.iter().any(|declared| declared == value))
    })
}

/// Every input shape of this model that declares a `@required` member of a COLLECTION type.
///
/// Those are the only members an absent-member clause can name as a collection: a clause
/// about absence is raised for a `@required` member alone, so an optional list or map never
/// reaches [`names_a_collection`]. The entries are SHAPES, not members: which of their
/// members are collections is read off the model by [`collection_member_names`], so nothing
/// here states a member's type and the set cannot drift from the schema codegen emits.
///
/// SOURCE, for adding a shape: an operation input (or a structure one nests) whose model
/// declares a `@required` list or map member — `smithy_query(query="operation",
/// operation="<the operation>")` reports the member's `type` beside its `required`. An
/// operation this model grows therefore needs a line here; one whose required members are
/// all scalars needs none.
const SHAPES_DECLARING_A_REQUIRED_COLLECTION_MEMBER: &[&Schema] = &[
    // `Tags` (`tagListType`), required on every tagging write.
    &crate::ops::types::TagInstanceProfileInput::SCHEMA,
    &crate::ops::types::TagMFADeviceInput::SCHEMA,
    &crate::ops::types::TagOpenIDConnectProviderInput::SCHEMA,
    &crate::ops::types::TagPolicyInput::SCHEMA,
    &crate::ops::types::TagRoleInput::SCHEMA,
    &crate::ops::types::TagSAMLProviderInput::SCHEMA,
    &crate::ops::types::TagServerCertificateInput::SCHEMA,
    &crate::ops::types::TagUserInput::SCHEMA,
    // `TagKeys` (`tagKeyListType`), required on every untagging write.
    &crate::ops::types::UntagInstanceProfileInput::SCHEMA,
    &crate::ops::types::UntagMFADeviceInput::SCHEMA,
    &crate::ops::types::UntagOpenIDConnectProviderInput::SCHEMA,
    &crate::ops::types::UntagPolicyInput::SCHEMA,
    &crate::ops::types::UntagRoleInput::SCHEMA,
    &crate::ops::types::UntagSAMLProviderInput::SCHEMA,
    &crate::ops::types::UntagServerCertificateInput::SCHEMA,
    &crate::ops::types::UntagUserInput::SCHEMA,
    // `ThumbprintList` (`thumbprintListType`).
    &crate::ops::types::UpdateOpenIDConnectProviderThumbprintInput::SCHEMA,
    // `ActionNames` (`ActionNameListType`) on both simulations, and `PolicyInputList`
    // (`SimulationPolicyListType`) on the custom one.
    &crate::ops::types::SimulateCustomPolicyInput::SCHEMA,
    &crate::ops::types::SimulatePrincipalPolicyInput::SCHEMA,
    // `PolicyInputList` again, on the context-key read of a custom policy.
    &crate::ops::types::GetContextKeysForCustomPolicyInput::SCHEMA,
    // `ServiceNamespaces` (`serviceNamespaceListType`).
    &crate::ops::types::ListPoliciesGrantingServiceAccessInput::SCHEMA,
    // `Properties` (`accountPropertiesMapType`), the one required MAP member.
    &crate::ops::types::PutAccountPropertiesInput::SCHEMA,
    // `Values` (`replacementValueListType`), required on the entry an `AcquireRole`
    // request nests under its `ReplacementValues` map.
    &crate::ops::types::ReplacementValueEntry::SCHEMA,
];

/// The names a clause spells the COLLECTION members of
/// [`SHAPES_DECLARING_A_REQUIRED_COLLECTION_MEMBER`] with, built off the model rather than
/// named by hand.
///
/// Built once: the schemas are compile-time constants, so the set is a property of the
/// model and not of a request.
fn collection_member_names() -> &'static BTreeSet<String> {
    static NAMES: LazyLock<BTreeSet<String>> = LazyLock::new(|| {
        let mut names = BTreeSet::new();
        for shape in SHAPES_DECLARING_A_REQUIRED_COLLECTION_MEMBER {
            for member in shape.members() {
                let Some(name) = member.member_name() else {
                    continue;
                };
                if matches!(member.shape_type(), ShapeType::List | ShapeType::Map) {
                    // The casing of a validation path segment belongs to the path, not to
                    // the model, so it is spelled by the framework module that owns it.
                    names.insert(constraints::path::member(name));
                }
            }
        }
        names
    });
    &NAMES
}

/// Whether `path` names a member the model types as a list or a map.
///
/// The LAST path segment decides, as it does everywhere else this crate reads a member out
/// of a clause's path ([`crate::state::member_format_refusal`]): a member reached inside a
/// nested structure, a list element or a map entry is the same member as one reached at the
/// top of an operation's input, and is typed the same way by the model.
fn names_a_collection(path: &str) -> bool {
    path.split('.')
        .next_back()
        .is_some_and(|member| collection_member_names().contains(member))
}

/// The framework's own clause for `violation` with its VALUE half dropped — `Value at
/// '<member>' failed to satisfy constraint: <requirement>` — whichever half the framework
/// wrote: the value a present member submitted, or the `null` an absent one is stated with.
///
/// Built by REMOVING that half from the framework's clause rather than by spelling a clause
/// here, so the requirement, the member path and the punctuation around them stay
/// single-homed in the framework. `None` when the framework's clause does not open with the
/// half this would remove, which is how a clause that already states no value is left alone.
fn without_the_value(violation: &Violation) -> Option<String> {
    // A `@sensitive` member's clause is written with no value half at all — the framework
    // withholds it rather than echoing it — so there is nothing to remove and the clause is
    // already the one this states.
    if violation.sensitive {
        return Some(violation.message());
    }
    let value_half = match violation.value.as_deref() {
        Some(stored) => format!("Value '{stored}' "),
        // How the framework writes a member that was not there at all.
        None => "Value null ".to_string(),
    };
    let stated = violation.message();
    let requirement_half = stated.strip_prefix(&value_half)?;
    Some(format!("Value {requirement_half}"))
}

/// The clause for a member that was ABSENT: the requirement alone for a scalar member, and
/// the framework's own `null` for a member the model types as a collection (see the module
/// docs).
fn absent_member_clause(violation: &Violation) -> Option<String> {
    if names_a_collection(&violation.path) {
        return None;
    }
    without_the_value(violation)
}

/// The segment a member path takes from a COLLECTION into one of its elements: a list element
/// names its 1-based position and then this step, a map entry its key and then this step
/// (`aws_smithy_schema_server::constraints::path`, which spells every path this service reads).
const COLLECTION_STEP: &str = "member";

/// Whether `path` names a value reached OUTSIDE every collection of an operation's input: a
/// member of the input itself, or one reached through the structures and unions the input
/// nests.
///
/// A validation path spells nesting with `.`, and the one step it spells for a collection is
/// [`COLLECTION_STEP`] — so `tagKeys.1.member` and `tags.2.member.value` are values reached
/// through a list, while `arn` and `outboundSigner.x509.accountId` are not: a member reached
/// through a structure or a union is a member the request supplied for the input itself, one
/// nesting level down.
///
/// Read by [`super::self_taken_sentence`] as well: the sentences IAM states for a published
/// FORM name the member they are about, and a value reached inside a collection is reported
/// at the collection member over the element shape's whole set
/// ([`super::element_clauses`]) rather than at a member of its own.
pub(super) fn names_a_value_outside_a_collection(path: &str) -> bool {
    !path.split('.').any(|segment| segment == COLLECTION_STEP)
}

/// The `@pattern` expressions this service publishes EXACTLY as the model writes them, the
/// pair of anchors included — keyed by the EXPRESSION, because what a service publishes
/// belongs to the SHAPE and so holds for every member targeting it, in any operation and at
/// any position of an input.
///
/// SOURCE, for adding an expression: AWS's own refusal of a value outside it, quoting the
/// expression with the pair the model writes around it. TWO shapes of this model are published
/// that way — `workloadIdentityCertificateAuthorityIdType`, the certificate authority an
/// outbound signer names (`smithy_query(query="shape",
/// shape="workloadIdentityCertificateAuthorityIdType")`, `^[a-zA-Z0-9_-]+$`), and `ownerIdType`
/// below. Every other expression of this model is published without that pair, which is the
/// rendering the shared reading drops: `accountIdType`'s `^\d{12}$` is recorded quoted as
/// `\d{12}` on the sibling member of that very structure, and `accessKeyIdType`'s `^[\w]+$` as
/// `[\w]+`.
const PUBLISHED_AS_DECLARED: &[&str] = &[
    r"^[a-zA-Z0-9_-]+$",
    // `ownerIdType`, the handle a delegation-request listing is narrowed by
    // (`smithy_query(query="shape", shape="ownerIdType")`): AWS's own refusal of a value
    // outside it quotes `^[a-zA-Z0-9:/+=,.@_-]+$`, the pair included.
    r"^[a-zA-Z0-9:/+=,.@_-]+$",
];

/// The character class the model declares for the PRINTABLE TEXT several shapes of this model
/// are written in — a certificate body, a certificate chain, a private key, a password and a
/// policy document all declare it (`smithy_query(query="shape",
/// shape="certificateBodyType,certificateChainType,privateKeyType,passwordType,policyDocumentType")`).
///
/// THE one spelling of that text in this crate: the layer that applies a CLASS to a value
/// declaring it ([`super::published_document_class`]) and the one that states the set of a LIST
/// of them ([`super::element_clauses`]) read it from here, so the three readings cannot drift
/// apart.
pub(super) const DECLARED_PRINTABLE_TEXT_CLASS: &str = r"^[\u0009\u000A\u000D\u0020-\u00FF]+$";

/// The class AWS publishes for the private key a SAML provider decrypts assertions with: the
/// printable ASCII range and everything from the first C1 character upwards, so only the delete
/// character sits outside it — where the model writes one collapsed range
/// ([`DECLARED_PRINTABLE_TEXT_CLASS`]).
const PUBLISHED_SAML_PRIVATE_KEY_CLASS: &str = r"[\u0009\u000A\u000D\u0020-\u007E\u0080-\u00FF]+";

/// The class AWS publishes for a POLICY DOCUMENT: the printable ASCII range and the printable
/// half of the Latin-1 Supplement, with the control band between them left out — where the
/// model writes one collapsed range ([`DECLARED_PRINTABLE_TEXT_CLASS`]). It is the class a
/// recorded refusal quotes for a document supplied as a member of the input ITSELF and inside
/// the set stated at a LIST of them ([`super::element_clauses`]).
pub(super) const PUBLISHED_POLICY_DOCUMENT_CLASS: &str =
    r"[\u0009\u000A\u000D\u0020-\u007E\u00A1-\u00FF]+";

/// The `@pattern` expressions this service publishes per MEMBER: `(the member a clause names,
/// the expression its shape declares, the expression AWS quotes for it)`.
///
/// WHY per member and not per shape: this model declares ONE expression
/// ([`DECLARED_PRINTABLE_TEXT_CLASS`]) on the shapes of several classes — a certificate body, a
/// password, a policy document, a private key — and AWS publishes a DIFFERENT class for some of
/// them, so neither the expression's own text nor [`PUBLISHED_AS_DECLARED`]'s keying by it can
/// tell them apart. The member a clause names is the one thing that can, and it is already the
/// key the service's other per-member readings of a refusal use
/// ([`crate::state::clause_quotes_the_submitted_value`]).
///
/// SOURCE, for adding a member: AWS's own refusal of a value outside that member's pattern,
/// quoting an expression that is neither the model's text nor the shared reading of it. A
/// member nobody has such a recording for is absent and is quoted by [`quoted_pattern`] — which
/// is what `oldPassword` and `newPassword`, declaring the very same expression, are recorded
/// with (`tests/all/published_character_class_sentences.rs`).
///
/// The member is named by the path a refusal names it by (lowerCamel, as
/// `aws_smithy_schema_server::constraints::path::member` builds it), so ONE entry answers for
/// every operation carrying that member — the SAML provider create and its update both, and
/// either simulation for the resource-based policy.
const PUBLISHED_PER_MEMBER: &[(&str, &str, &str)] = &[
    (
        "addPrivateKey",
        DECLARED_PRINTABLE_TEXT_CLASS,
        PUBLISHED_SAML_PRIVATE_KEY_CLASS,
    ),
    (
        "resourcePolicy",
        DECLARED_PRINTABLE_TEXT_CLASS,
        PUBLISHED_POLICY_DOCUMENT_CLASS,
    ),
];

/// How a clause of this service quotes a `@pattern` back: the expression this service
/// publishes for the member's shape ([`PUBLISHED_AS_DECLARED`], read through the tree's one
/// statement of that rule). The CHECK always ran the model's pattern as written, so this is
/// only how the expression is quoted.
///
/// Read by the clause stated at a COLLECTION member as well ([`super::element_clauses`]),
/// whose nested set states an enumerated element's published expression: what is published
/// belongs to the shape, so it is the same wherever the expression is stated.
pub(super) fn quoted_pattern(pattern: &str) -> String {
    ::service_common::validation::unanchored_unless_published_as_declared(
        pattern,
        PUBLISHED_AS_DECLARED,
    )
}

/// [`quoted_pattern`] for the member the clause names, which is how a member AWS publishes a
/// class of its own for ([`PUBLISHED_PER_MEMBER`]) is quoted. Every other member is
/// [`quoted_pattern`]'s, so the shape-wide reading stays the default.
///
/// The LAST path segment names the member, the way every other reading of a clause's path in
/// this crate takes it ([`crate::state::clause_quotes_the_submitted_value`]).
fn quoted_pattern_at(path: &str, pattern: &str) -> String {
    let member = path.split('.').next_back();
    PUBLISHED_PER_MEMBER
        .iter()
        .find_map(|(named, declared, published)| {
            (member == Some(named) && *declared == pattern).then_some((*published).to_owned())
        })
        .unwrap_or_else(|| quoted_pattern(pattern))
}

/// The clause for a value outside its member's `@pattern`: the member and the expression,
/// with the expression quoted as AWS publishes it and nothing of the value.
///
/// The restatement is for a value reached OUTSIDE every collection of the input
/// ([`names_a_value_outside_a_collection`]) — a member of the input itself, or one reached
/// through the structures and unions it nests. A value reached inside one of the input's
/// COLLECTIONS keeps the framework's own clause — the value it carried and the model's
/// expression as written — which is the clause this service answers one with
/// (`tests/all/nested_member_clause_wording.rs` pins that class across the collections,
/// positions and operations that carry it, `tests/all/server_certificate_untag_input_bounds.rs`
/// one key of one list, and `tests/all/validation_error_clauses.rs` with
/// `tests/all/range_refusal_wording.rs` the restated form over the input's own members;
/// `tests/all/clause_value_half_by_position.rs` is the table for a member reached through a
/// structure or a union). A map's KEYS are not reached by the walk at all, so the clause a key
/// gets is the operation's own ([`crate::state::account_property_key_refusal`]).
fn pattern_clause(violation: &Violation, pattern: &str, quotes_the_value: bool) -> Option<String> {
    if !names_a_value_outside_a_collection(&violation.path) {
        return None;
    }
    let stated = if quotes_the_value {
        violation.message()
    } else {
        without_the_value(violation)?
    };
    with_published_expression(&stated, pattern, &quoted_pattern_at(&violation.path, pattern))
}

/// `stated` with the expression its requirement quotes replaced by `published`.
///
/// The LAST occurrence is the requirement's, since the requirement closes the clause: a clause
/// that also QUOTES the value the request carried could carry the expression's own text inside
/// that value, and what is restated is the requirement.
fn with_published_expression(stated: &str, pattern: &str, published: &str) -> Option<String> {
    let at = stated.rfind(pattern)?;
    let mut restated = String::with_capacity(stated.len());
    restated.push_str(&stated[..at]);
    restated.push_str(published);
    restated.push_str(&stated[at + pattern.len()..]);
    Some(restated)
}

/// The clause for a value outside an enumerated set: the member and the set in the order IAM
/// publishes it, and nothing of the value.
///
/// Unlike the `@pattern` class ([`pattern_clause`]), this one is NOT split by where the value
/// sat: a refusal of a value outside an enumerated set states the member and the admissible
/// set alone wherever the value was reached — at a member of the input itself
/// (`tests/all/enum_refusal_wording.rs`) and at one reached inside one of the input's
/// collections (`tests/all/nested_enum_clause_wording.rs`) — which is what the recorded
/// refusals of both positions show. The published ORDER of the set is a property of the enum,
/// so it is stated either way.
fn enum_clause(
    violation: &Violation,
    allowed: &[String],
    quotes_the_value: bool,
) -> Option<String> {
    let stated = if quotes_the_value {
        violation.message()
    } else {
        without_the_value(violation)?
    };
    let Some(published) = published_enum_order(allowed) else {
        return Some(stated);
    };
    Some(
        with_published_expression(
            &stated,
            &format!("[{}]", allowed.join(", ")),
            &format!("[{}]", published.join(", ")),
        )
        .unwrap_or(stated),
    )
}

/// How IAM states the clause for `violation`.
///
/// A constraint one of a list's ELEMENTS broke is stated at the LIST member, over the
/// element shape's whole declared set, whichever constraint the element broke
/// ([`super::element_clauses`]) — so that grouping is asked FIRST, before the per-class
/// rules below, which state a clause about the element itself.
///
/// A member whose clause QUOTES the value the request supplied
/// ([`crate::state::clause_quotes_the_submitted_value`]) keeps the framework's VALUE half —
/// since that is the clause AWS states for it — while the REQUIREMENT half is restated by the
/// same per-class rules every other member's is, because what an expression or a set is
/// published as belongs to the member and not to which half of the clause carries the value. A
/// member that supplied no value at all is not one of those, whatever its name, because there
/// is nothing to quote.
///
/// A class none of the rules covers — a repeated element of a `@uniqueItems` collection — keeps
/// the framework's own clause, and so does any clause the restating could not read the value
/// half out of, so a renderer that worded that half differently loses the restatement rather
/// than the clause.
pub(super) fn stated_clause(violation: &Violation) -> String {
    if let Some(grouped) = super::element_clauses::stated_clause(violation) {
        return grouped;
    }
    let quotes_the_value = !matches!(violation.kind, ViolationKind::MissingRequiredMember)
        && crate::state::clause_quotes_the_submitted_value(&violation.path)
        // A value past its member's own `@length` maximum is longer than the refusal echoes,
        // so the clause stating that maximum names the member and the requirement alone
        // ([`crate::state::ceiling_clause_withholds_the_submitted_value`]).
        && !(matches!(violation.kind, ViolationKind::MaxLength(_))
            && crate::state::ceiling_clause_withholds_the_submitted_value(&violation.path));
    let stated = match &violation.kind {
        ViolationKind::MissingRequiredMember => absent_member_clause(violation),
        ViolationKind::Pattern(pattern) => pattern_clause(violation, pattern, quotes_the_value),
        ViolationKind::EnumValue(allowed) => enum_clause(violation, allowed, quotes_the_value),
        // A value outside a BOUND its member declares: a number outside its `@range`, or a
        // string or a collection outside its `@length`. Nothing is restated in that
        // requirement, so a quoting member's clause is the framework's own.
        ViolationKind::MinValue(_)
        | ViolationKind::MaxValue(_)
        | ViolationKind::MinLength(_)
        | ViolationKind::MaxLength(_) => {
            (!quotes_the_value).then(|| without_the_value(violation)).flatten()
        }
        _ => None,
    };
    stated.unwrap_or_else(|| violation.message())
}
