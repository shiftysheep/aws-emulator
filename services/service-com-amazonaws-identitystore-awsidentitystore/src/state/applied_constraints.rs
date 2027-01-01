// SPDX-License-Identifier: CC0-1.0

//! The modelled constraints this service applies ITSELF, where the request boundary
//! walks nothing.
//!
//! The boundary validator checks a request against the constraint traits codegen attaches
//! to the members of an operation's input, which leaves four kinds of constrained value
//! unchecked:
//!
//! * a `document` member, whose modelled type says nothing about the text it carries —
//!   `AttributeOperation$AttributeValue`, read through [`super::attribute_text`];
//! * a MAP KEY, which no codec writes as a constrained value, so no walk visits it —
//!   `CreateUserRequest$Extensions`, whose key targets `ExtensionName`;
//! * a member of a UNION, which this model constrains through the shape it targets —
//!   `MemberId$UserId`, which targets `ResourceId`;
//! * a member whose APPLIED expression is narrower than the trait the model snapshot
//!   carries — the ids this API resolves a resource by, whose ARN partition is the
//!   partition grammar and not the model's wildcard, and
//!   `NetworkConfiguration$ApiRestrictSourceVpcs`, whose entries are the ARNs of VPCs.
//!
//! Each is still constrained by this API, so each is checked here, before the request's
//! resolution: with the FRAMEWORK's own constraint walk, driven over a shadow member
//! schema carrying the modelled traits, so a constraint class the framework learns to
//! check cannot drift from the one the boundary applies — and worded by the same renderer
//! that words a refused modelled member ([`crate::service::validation`]), so one value set
//! is refused in one form of words wherever a request carries it.
//!
//! NOTE on where this belongs: `services/common/src/unapplied_patterns.rs` is the shared
//! home for an expression the boundary DECLARES and does not apply as the service applies
//! it, which is what two of these are. They are not reached through that module here for a
//! reason of this service's own: a value past its member's `@length` is refused by the
//! walk before any per-operation seam reached from there runs, so the partition clause this
//! API states BESIDE that bound has to be found before the walk. Migrating them is a change
//! of its own, with that position added there — nothing here is to be inlined a second
//! time.

use ::std::collections::{BTreeMap, HashMap};
use ::std::sync::LazyLock;

use ::aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use ::aws_smithy_schema::{Schema, ShapeId, ShapeType, TraitMap};
use ::aws_smithy_schema_server::constraints::{
    validate, LengthTrait, PatternTrait, Violation, ViolationKind,
};
use ::aws_smithy_types::Document;

use crate::ops::types::MemberId;
use crate::service::refused_request::{self, RequestValues};
use crate::service::validation::{applied_message, constrained_part_message, ConstrainedPart};
use ::service_common::validation::MAX_VIOLATIONS;

/// This service's Smithy namespace, for the shadow member schemas below.
const NAMESPACE: &str = "com.amazonaws.identitystore";

/// One shape's `@length` and `@pattern`, as the constraint walk reads them off a member.
pub(super) fn constraint_traits(
    length: (Option<i64>, Option<i64>),
    pattern: &'static str,
) -> TraitMap {
    let mut traits = TraitMap::new();
    traits.insert(Box::new(LengthTrait::new(length.0, length.1)));
    traits.insert(Box::new(PatternTrait::new(pattern)));
    traits
}

/// The root of the shadow structure the constraint walk is driven over. Its member list is
/// empty on purpose: the walk visits what [`ShadowString`] WRITES, and a root struct schema
/// carries no member name so it contributes no path segment.
static SHADOW_SCHEMA: Schema = Schema::new_struct(
    ShapeId::from_static(
        "com.amazonaws.identitystore#AppliedConstraints",
        NAMESPACE,
        "AppliedConstraints",
    ),
    ShapeType::Structure,
    &[],
);

/// One value handed to the framework's constraint walk, written the way a codec writes a
/// string member so the walk runs the same checks the request boundary does for a modelled
/// string.
struct ShadowString<'a> {
    schema: &'static Schema,
    text: &'a str,
}

impl SerializableStruct for ShadowString<'_> {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_string(self.schema, self.text)
    }
}

/// Every constraint `schema` declares that `text` fails, reported at `path`.
///
/// `sensitive` is the model's answer for the member the value was sent in, not the shadow
/// schema's: a `@sensitive` member's value is withheld from the clause, as it is when the
/// boundary refuses the same value.
pub(super) fn string_violations(
    schema: &'static Schema,
    text: &str,
    path: &str,
    sensitive: bool,
) -> Vec<Violation> {
    validate(&ShadowString { schema, text }, &SHADOW_SCHEMA)
        .into_iter()
        .map(|violation| {
            let mut violation = violation;
            // The walk names the shadow member it was driven over; what the caller sent is
            // the member at `path`. The value stays as the walk recorded it — already
            // elided to the ceiling a message interpolates — unless the member is one the
            // model marks `@sensitive`, whose value no clause of this service states.
            violation.path = path.to_string();
            if sensitive {
                violation.value = None;
                violation.sensitive = true;
            }
            violation
        })
        .collect()
}

/// The `@length` of `ResourceId`: 1..100 characters
/// (`smithy_query(query="shape",shape="ResourceId")`).
const RESOURCE_ID_LENGTH: (Option<i64>, Option<i64>) = (Some(1), Some(100));

/// The `@pattern` of `ResourceId`: a bare resource id, with or without a directory
/// prefix, or the ARN of one (`smithy_query(query="shape",shape="ResourceId")`), the
/// model's text character for character.
const RESOURCE_ID_PATTERN: &str = r"^(arn:aws(-[a-z]{1,5}){0,3}:identitystore:::(user|group|membership)/)?([0-9a-f]{10}-|)[A-Fa-f0-9]{8}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{12}$";

/// `ResourceId`'s modelled constraints.
static RESOURCE_ID_TRAITS: LazyLock<TraitMap> =
    LazyLock::new(|| constraint_traits(RESOURCE_ID_LENGTH, RESOURCE_ID_PATTERN));

/// A `ResourceId`-shaped value, as the constraint walk reads it.
static M_RESOURCE_ID: Schema = Schema::new_member(
    ShapeId::from_static(
        "com.amazonaws.identitystore#AppliedConstraints$ResourceId",
        NAMESPACE,
        "ResourceId",
    ),
    ShapeType::String,
    "ResourceId",
    0,
)
.with_traits(&RESOURCE_ID_TRAITS);

/// The members whose id this service holds to the expression it APPLIES, before the
/// framework's walk: the member path a clause names, and the shape's constraints.
///
/// The model's ARN patterns spell the partition as a wildcard that admits any string of
/// lower-case letters after `aws`; what this API applies — and reports
/// (`crate::service::validation`) — is the partition GRAMMAR, so a value the wildcard
/// admits and the grammar does not is refused, and a value refused for its length states
/// the pattern clause beside it. Applied here rather than per handler because the walk
/// refuses an over-long value before any handler runs, and applied before the walk so the
/// value set this API admits is the one it reports.
///
/// Restated from the model by member NAME, the way every other table of this crate is: a
/// refusal carries a member path and no operation, and in this model each of these names
/// targets `ResourceId` wherever it appears. The LIST member `groupIds` is not here — its
/// elements are reported once at the list member with the whole constraint set its element
/// shape declares, which the walk's own fold produces — and neither is `memberId.userId`,
/// which the walk visits no value of at all (a union's member) and which
/// [`member_id_message`] holds to the same constraints inside the handler. The test
/// `tests/all/error_message_rules.rs` derives the model's `ResourceId` members and fails
/// when this and those two do not cover them.
pub const APPLIED_ID_MEMBERS: &[&str] = &["groupId", "membershipId", "userId"];

/// Every constraint of the members [`APPLIED_ID_MEMBERS`] names that the request being
/// served fails, in the order the walk met them.
fn applied_id_violations(request: &RequestValues) -> Vec<Violation> {
    APPLIED_ID_MEMBERS
        .iter()
        .filter_map(|member| Some((member, request.text(member)?)))
        .flat_map(|(member, value)| string_violations(&M_RESOURCE_ID, value, member, false))
        .collect()
}

/// Why the `MemberId` at `path` is not a member this API can name, or `None` when it is
/// one.
///
/// The modelled union declares one variant, `UserId`, whose target is `ResourceId`
/// (`smithy_query(query="shape",shape="MemberId")`) — so the id a request names a member
/// by carries that shape's `@length` and `@pattern`, and a value outside them is a bad
/// REQUEST rather than a member that is missing. Asked before any lookup, so no store is
/// resolved for an id no user could ever have.
pub fn member_id_message(member_id: &MemberId, path: &str) -> Option<String> {
    let MemberId::UserId(user_id) = member_id;
    applied_message(&string_violations(
        &M_RESOURCE_ID,
        user_id,
        &format!("{path}.userId"),
        false,
    ))
}

/// Every constraint this service applies ITSELF to the request being served, before the
/// framework's walk runs: the id members whose applied expression is narrower than the
/// model's trait ([`APPLIED_ID_MEMBERS`]) and the text members whose own modelled class is
/// narrower than the one the framework holds them to ([`text_class_violations`]).
///
/// Held to [`MAX_VIOLATIONS`], the ceiling the framework's own walk collects under and the
/// most clauses one refusal of this service states, so neither the work this check does
/// nor the length of the message it produces is sized by the request.
///
/// Empty when the request satisfies them, which is when the framework's own walk decides
/// the request — this check never admits anything the walk would refuse, it only refuses
/// what the walk would refuse in other words or cannot see at all.
pub fn applied_violations(request: &RequestValues) -> Vec<Violation> {
    let mut violations = applied_id_violations(request);
    violations.extend(text_class_violations(request));
    violations.truncate(MAX_VIOLATIONS);
    violations
}

/// The character class the two interchangeable sensitive TEXT shapes of this model declare —
/// `SensitiveStringType` and `GroupDisplayName`
/// (`smithy_query(query="shape",shape="SensitiveStringType,GroupDisplayName")`): letters,
/// marks, symbols, numbers, punctuation, tab, newline, carriage return and the three space
/// characters the model spells out literally (U+0020, U+00A0, U+3000) — the model's text
/// character for character, with the two spaces outside ASCII written as `\u{..}` escapes
/// the compiler turns back into those characters.
const MODEL_TEXT_PATTERN: &str = "^[\\p{L}\\p{M}\\p{S}\\p{N}\\p{P}\\t\\n\\r \u{a0}\u{3000}]+$";

/// The class the request FRAMEWORK holds the same text to: that class and the Unicode
/// FORMAT category.
///
/// The two layers differ by that one category, and WHICH layer refuses a value is what
/// decides the words a caller is shown. A value outside this wider class is refused by the
/// framework, whose clause states this class (`crate::service::validation`); a value this
/// class admits that the member's own modelled class does not — one whose out-of-class
/// characters are all format characters — is refused HERE, stating
/// [`MODEL_TEXT_PATTERN`], the class the member's own shape declares.
const WIDENED_TEXT_PATTERN: &str =
    "^[\\p{L}\\p{M}\\p{S}\\p{N}\\p{P}\\p{Cf}\\t\\n\\r \u{a0}\u{3000}]+$";

/// The `@length` MAXIMUM the two sensitive text shapes declare: 1024 characters
/// (`smithy_query(query="shape",shape="SensitiveStringType,GroupDisplayName")`).
///
/// The maximum alone, because a value past it is the one refusal this API states as the
/// ATTRIBUTE's size rather than as a constraint clause (`crate::service::validation`), and
/// that sentence is this service's own. The MINIMUM is the framework's: the empty string is
/// outside both classes, so the framework refuses it and states its own words for it.
const MODEL_TEXT_LENGTH: (Option<i64>, Option<i64>) = (None, Some(1024));

/// The modelled text class's constraints: its `@pattern` and the maximum above.
static MODEL_TEXT_TRAITS: LazyLock<TraitMap> =
    LazyLock::new(|| constraint_traits(MODEL_TEXT_LENGTH, MODEL_TEXT_PATTERN));

/// The widened class's: the `@pattern` alone, because this schema answers one question —
/// would the framework refuse this value's CHARACTERS? — and a value past the maximum with
/// characters the framework admits is this service's to refuse.
static WIDENED_TEXT_TRAITS: LazyLock<TraitMap> =
    LazyLock::new(|| constraint_traits((None, None), WIDENED_TEXT_PATTERN));

/// A member of the modelled text class, as the constraint walk reads it.
static M_MODEL_TEXT: Schema = Schema::new_member(
    ShapeId::from_static(
        "com.amazonaws.identitystore#AppliedConstraints$ModelText",
        NAMESPACE,
        "ModelText",
    ),
    ShapeType::String,
    "ModelText",
    3,
)
.with_traits(&MODEL_TEXT_TRAITS);

/// The same value read against the WIDENED class, for the one question this check asks of
/// the layer outside it: would the framework refuse this value?
static M_WIDENED_TEXT: Schema = Schema::new_member(
    ShapeId::from_static(
        "com.amazonaws.identitystore#AppliedConstraints$WidenedText",
        NAMESPACE,
        "WidenedText",
    ),
    ShapeType::String,
    "WidenedText",
    4,
)
.with_traits(&WIDENED_TEXT_TRAITS);

/// Every text member of the request being served that THIS service refuses: the values
/// whose out-of-class characters are all Unicode format characters, which the FRAMEWORK's
/// own class admits, and the values past the maximum the member's shape declares, which
/// this API states as the attribute's size.
///
/// A value whose characters the framework refuses is left to the framework, which states
/// its own class for them — so a value is refused once, by the layer whose class it is
/// outside, and the clause quotes that layer's class. The members are the ones whose target
/// is one of this model's two sensitive text shapes
/// (`crate::service::validation::ATTRIBUTE_TEXT_MEMBERS`), wherever in the request they
/// sit, each named by the path the validating walk spells for it.
///
/// Every one of them targets a `@sensitive` shape, so each violation is recorded as one
/// whose value is WITHHELD: the clause names the member and the constraint it failed, and
/// never echoes what was sent.
fn text_class_violations(request: &RequestValues) -> Vec<Violation> {
    request
        // How many such members a request carries is the CALLER's, so the values evaluated —
        // and with them the clauses a message can carry — are held to the ceiling one
        // refusal states clauses under.
        .member_texts(
            crate::service::validation::ATTRIBUTE_TEXT_MEMBERS,
            MAX_VIOLATIONS,
        )
        .into_iter()
        .filter(|(path, _)| !is_document_valued(path))
        .filter(|(path, value)| string_violations(&M_WIDENED_TEXT, value, path, true).is_empty())
        .flat_map(|(path, value)| string_violations(&M_MODEL_TEXT, value, &path, true))
        .collect()
}

/// The member name this model gives BOTH a text-valued member and two `document` ones:
/// `Filter$AttributeValue` is the sensitive text shape, while
/// `AttributeOperation$AttributeValue` and `UniqueAttribute$AttributeValue` are `document`
/// (`smithy_query(query="shape",shape="Filter,AttributeOperation,UniqueAttribute")`).
const ATTRIBUTE_VALUE_MEMBER: &str = "attributeValue";

/// The list member whose elements carry a FILTER, the one `attributeValue` of this model
/// that is text.
const FILTERS_MEMBER: &str = "filters";

/// Whether the member at `path` carries a `document` rather than the text shape its name
/// carries elsewhere.
///
/// A `document` declares no class and no length of its own: WHICH member's value it is is
/// named by the request itself — an `AttributeOperation`'s `attributePath`, a
/// `UniqueAttribute`'s — so the constraints of the member being written are applied where
/// that value is read ([`super::attribute_text`], which holds an attribute to the same two
/// classes under the attribute's own name) and not here, where a clause could only name a
/// position in a list.
fn is_document_valued(path: &str) -> bool {
    path.rsplit('.').next() == Some(ATTRIBUTE_VALUE_MEMBER)
        && !path.starts_with(&format!("{FILTERS_MEMBER}."))
}

/// The `@length` of `VpcArn`: 12..128 characters
/// (`smithy_query(query="shape",shape="VpcArn")`).
const VPC_ARN_LENGTH: (Option<i64>, Option<i64>) = (Some(12), Some(128));

/// The expression an entry of `NetworkConfiguration$ApiRestrictSourceVpcs` is APPLIED:
/// the `VpcArn` pattern with its ARN prefix REQUIRED rather than optional, because the
/// member holds "a list of virtual private cloud (VPC) ARNs"
/// (`smithy_query(query="doc",shape="NetworkConfiguration",member="ApiRestrictSourceVpcs")`)
/// and a bare VPC id is no ARN. Everything else is the model's text character for
/// character, anchors included, so the expression reported to the caller is the one
/// applied ([`crate::service::validation`] drops the anchors as it reports it).
const VPC_ARN_PATTERN: &str = r"^arn:aws(-[a-z]{1,5}){0,3}:ec2:[a-z]{2,4}(-[a-z]{1,10}){1,3}-[0-9]{1,2}:[0-9]{12}:vpc/vpc-([0-9a-f]){8}(([0-9a-f]){9})?$";

/// The applied `VpcArn` constraints.
static VPC_ARN_TRAITS: LazyLock<TraitMap> =
    LazyLock::new(|| constraint_traits(VPC_ARN_LENGTH, VPC_ARN_PATTERN));

/// A VPC ARN, as the constraint walk reads it.
static M_VPC_ARN: Schema = Schema::new_member(
    ShapeId::from_static(
        "com.amazonaws.identitystore#AppliedConstraints$VpcArn",
        NAMESPACE,
        "VpcArn",
    ),
    ShapeType::String,
    "VpcArn",
    1,
)
.with_traits(&VPC_ARN_TRAITS);

/// Why the VPC ARNs at `member` are not values this API stores, or `None` when every one
/// of them is.
///
/// The clause is the one a collection member carries: the constraint SET its elements
/// must satisfy, over the member's value as the caller sent it — so a caller sees which
/// list was refused and what its entries have to be, rather than which position happened
/// to hold a bad one.
pub fn vpc_arns_message(entries: &[String], member: &str) -> Option<String> {
    let offending = entries
        .iter()
        .any(|entry| !string_violations(&M_VPC_ARN, entry, member, false).is_empty());
    offending.then(|| {
        constrained_part_message(
            member,
            &rendered_list(entries),
            ConstrainedPart::Elements,
            &element_constraint_set(VPC_ARN_LENGTH, VPC_ARN_PATTERN),
        )
    })
}

/// The `@length` of `ExtensionName`: 1..50 characters
/// (`smithy_query(query="shape",shape="ExtensionName")`).
const EXTENSION_NAME_LENGTH: (Option<i64>, Option<i64>) = (Some(1), Some(50));

/// The `@pattern` of `ExtensionName`, the shape an `Extensions` key targets
/// (`smithy_query(query="shape",shape="Extensions,ExtensionName")`), the model's text
/// character for character.
const EXTENSION_NAME_PATTERN: &str = r"^aws:identitystore:[a-z]{1,20}$";

/// `ExtensionName`'s modelled constraints.
static EXTENSION_NAME_TRAITS: LazyLock<TraitMap> =
    LazyLock::new(|| constraint_traits(EXTENSION_NAME_LENGTH, EXTENSION_NAME_PATTERN));

/// An extension name, as the constraint walk reads it.
static M_EXTENSION_NAME: Schema = Schema::new_member(
    ShapeId::from_static(
        "com.amazonaws.identitystore#AppliedConstraints$ExtensionName",
        NAMESPACE,
        "ExtensionName",
    ),
    ShapeType::String,
    "ExtensionName",
    2,
)
.with_traits(&EXTENSION_NAME_TRAITS);

/// Why the keys of the extension map at `member` are not names this API stores, or `None`
/// when every one of them is.
///
/// A map's keys are constrained through the map SHAPE, and no codec writes a key as a
/// value of its own, so the boundary walk never visits one: the check is this service's.
/// The clause states the constraint set the KEYS must satisfy, over the map as the caller
/// sent it.
pub fn extension_keys_message(
    extensions: &HashMap<String, Document>,
    member: &str,
) -> Option<String> {
    let offending = extensions
        .keys()
        .any(|key| !string_violations(&M_EXTENSION_NAME, key, member, false).is_empty());
    offending.then(|| {
        constrained_part_message(
            member,
            &rendered_map(extensions),
            ConstrainedPart::MapKeys,
            // A key is not an element of a collection, so no "must not be null" closes
            // the set: a map carries no null key to refuse.
            &[
                ViolationKind::MaxLength(EXTENSION_NAME_LENGTH.1.unwrap_or_default()),
                ViolationKind::MinLength(EXTENSION_NAME_LENGTH.0.unwrap_or_default()),
                ViolationKind::Pattern(EXTENSION_NAME_PATTERN.to_string()),
            ],
        )
    })
}

/// The constraint set the ELEMENTS of a collection member must satisfy, in the order a
/// service states it: the length maximum, the length minimum, the pattern, and last that
/// an element must not be null — which every element shape requires and no trait records.
fn element_constraint_set(
    length: (Option<i64>, Option<i64>),
    pattern: &'static str,
) -> Vec<ViolationKind> {
    let mut set = Vec::new();
    if let Some(max) = length.1 {
        set.push(ViolationKind::MaxLength(max));
    }
    if let Some(min) = length.0 {
        set.push(ViolationKind::MinLength(min));
    }
    set.push(ViolationKind::Pattern(pattern.to_string()));
    set.push(ViolationKind::MissingRequiredMember);
    set
}

/// A list member's value as a refusal quotes it: its entries, in the order the request
/// sent them, bracketed and comma-separated — each elided, and the whole stopped, on the
/// ceilings a clause states a value within
/// ([`crate::service::refused_request::elided_value`]).
fn rendered_list(entries: &[String]) -> String {
    let mut rendered = String::from("[");
    for (index, entry) in entries.iter().enumerate() {
        if rendered.len() >= refused_request::MAX_RENDERED_COLLECTION {
            return format!("{rendered}... [{} entries]", entries.len());
        }
        if index > 0 {
            rendered.push_str(", ");
        }
        rendered.push_str(&refused_request::elided_value(entry));
    }
    rendered.push(']');
    rendered
}

/// A map member's value as a refusal quotes it: `{<key>=<value>, …}`, its entries ordered
/// by key so one request is quoted one way however the map was built, on the same
/// ceilings.
fn rendered_map(entries: &HashMap<String, Document>) -> String {
    let ordered: BTreeMap<&String, &Document> = entries.iter().collect();
    let mut rendered = String::from("{");
    for (index, (key, value)) in ordered.into_iter().enumerate() {
        if rendered.len() >= refused_request::MAX_RENDERED_COLLECTION {
            return format!("{rendered}... [{} entries]", entries.len());
        }
        if index > 0 {
            rendered.push_str(", ");
        }
        rendered.push_str(key);
        rendered.push('=');
        rendered.push_str(&rendered_document(value, 0));
    }
    rendered.push('}');
    rendered
}

/// A `document` value as a refusal quotes it: its JSON contents without the quoting a
/// JSON text puts around a string or a member name, which is how this API's refusals
/// render the extension data a key carried.
///
/// A caller chooses both the size and the NESTING of a document, so both are bounded: a
/// value is elided past the ceiling a clause states one within, and a structure deeper
/// than [`crate::service::refused_request::MAX_RENDERED_DEPTH`] renders as that elision
/// alone rather than as another frame of recursion.
fn rendered_document(value: &Document, depth: usize) -> String {
    let rendered = match value {
        Document::Number(number) => match number {
            ::aws_smithy_types::Number::PosInt(value) => value.to_string(),
            ::aws_smithy_types::Number::NegInt(value) => value.to_string(),
            ::aws_smithy_types::Number::Float(value) => value.to_string(),
        },
        Document::String(text) => text.clone(),
        Document::Bool(value) => value.to_string(),
        Document::Null => "null".to_string(),
        _ if depth >= refused_request::MAX_RENDERED_DEPTH => {
            refused_request::ELIDED.to_string()
        }
        Document::Object(members) => {
            let ordered: BTreeMap<&String, &Document> = members.iter().collect();
            let members: Vec<String> = ordered
                .into_iter()
                .map(|(key, value)| format!("{key}={}", rendered_document(value, depth + 1)))
                .collect();
            format!("{{{}}}", members.join(", "))
        }
        Document::Array(entries) => {
            let entries: Vec<String> = entries
                .iter()
                .map(|entry| rendered_document(entry, depth + 1))
                .collect();
            format!("[{}]", entries.join(", "))
        }
    };
    refused_request::elided_value(&rendered)
}
