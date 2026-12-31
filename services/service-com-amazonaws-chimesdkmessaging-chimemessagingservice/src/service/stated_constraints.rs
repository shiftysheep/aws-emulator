// SPDX-License-Identifier: CC0-1.0

//! How this service words a request the framework refused before any handler ran: WHERE a
//! constraint broken inside a collection is stated, WHICH value the clause quotes, and in
//! what ORDER an enumerated type's admissible values are listed.
//!
//! The envelope, the member paths, the clause count and every requirement sentence stay the
//! framework's and the shared tree's
//! ([`::service_common::validation_message`]), so nothing about them can drift per crate.
//! Three things are this service's own, and all three are properties of the MODEL rather
//! than of one request:
//!
//! * a `@pattern` requirement quotes the expression the API publishes — the model's text
//!   without the `^`/`$` pair that turns Smithy's find into a whole-value match
//!   ([`unanchored`], the shared rendering);
//! * an enumerated type's value set is listed in the order the layer in front of this
//!   service walks its own table of the admissible values
//!   ([`in_hashed_enum_order`], the shared home for that order) — which is neither the
//!   order the model declares them in nor a sorted one;
//! * a constraint broken by one ELEMENT of a list is stated AT THE LIST, quoting the whole
//!   collection the request carried and nesting every constraint the element shape declares
//!   ([`stated_element_set`]), rather than at the `<list>.<position>.member` path the
//!   framework's walk reports it at over the one constraint that failed. So one offending
//!   element and two are ONE validation error about one member the model declares.
//!
//! The collection such a clause quotes is carried by no violation — only the REQUEST holds
//! it — and [`::smithy_server_runtime::Service::override_refusal`] is handed the violations
//! alone, so it is read where the request still is, around the operation, by the shared
//! wrapper that owns that reading and every bound on what one clause may quote
//! ([`::service_common::quoted_refusals::QuotedRefusals`], wired in
//! [`super::submitted_collections`]). This module only decides what each clause says.

use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::ViolationKind;
use ::service_common::validation::unanchored;
use ::service_common::validation_message::{
    aws_validation_refusal_over_elements_stating, declares_map_member, element_constraint_set,
    element_set_requirement, hashed_enum_order, in_hashed_enum_order,
    quoting_an_empty_submitted_collection, requirement,
};
use ::smithy_server_runtime::{Refusal, Refused};

/// The shapes a member path of this service can name a collection member of: every
/// operation input shape, and the structures those inputs NEST a collection on.
///
/// Read off the model rather than off the violations, because codegen attaches a collection
/// member's element constraints to that member's own schema while a refusal carries only the
/// constraints that FAILED — a set read off the violations would be missing every constraint
/// the value satisfied.
///
/// Every input, rather than the ones whose refusals a recording covers, because the rule is
/// the service's and not one operation's: a member path no shape here declares a collection
/// of constrained scalars at keeps the framework's own clause. [`SearchField`] and
/// [`MessageAttributeValue`] are here for the two collections this model declares on
/// structures its inputs NEST rather than on an input itself (a search field's `Values`,
/// reported under `fields.<position>.member`, and a message attribute's `StringValues`,
/// reported under `messageAttributes.<key>`): a member schema carries its own name and type
/// rather than its target shape's members, so such a member is not reachable from the inputs.
const DECLARING_SHAPES: &[&Schema] = &[
    crate::ops::types::ASSOCIATE_CHANNEL_FLOW_INPUT_SCHEMA,
    crate::ops::types::BATCH_CREATE_CHANNEL_MEMBERSHIP_INPUT_SCHEMA,
    crate::ops::types::CHANNEL_FLOW_CALLBACK_INPUT_SCHEMA,
    crate::ops::types::CREATE_CHANNEL_INPUT_SCHEMA,
    crate::ops::types::CREATE_CHANNEL_BAN_INPUT_SCHEMA,
    crate::ops::types::CREATE_CHANNEL_FLOW_INPUT_SCHEMA,
    crate::ops::types::CREATE_CHANNEL_MEMBERSHIP_INPUT_SCHEMA,
    crate::ops::types::CREATE_CHANNEL_MODERATOR_INPUT_SCHEMA,
    crate::ops::types::DELETE_CHANNEL_INPUT_SCHEMA,
    crate::ops::types::DELETE_CHANNEL_BAN_INPUT_SCHEMA,
    crate::ops::types::DELETE_CHANNEL_FLOW_INPUT_SCHEMA,
    crate::ops::types::DELETE_CHANNEL_MEMBERSHIP_INPUT_SCHEMA,
    crate::ops::types::DELETE_CHANNEL_MESSAGE_INPUT_SCHEMA,
    crate::ops::types::DELETE_CHANNEL_MODERATOR_INPUT_SCHEMA,
    crate::ops::types::DELETE_MESSAGING_STREAMING_CONFIGURATIONS_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_CHANNEL_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_CHANNEL_BAN_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_CHANNEL_FLOW_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_CHANNEL_MEMBERSHIP_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_CHANNEL_MEMBERSHIP_FOR_APP_INSTANCE_USER_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_CHANNEL_MODERATED_BY_APP_INSTANCE_USER_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_CHANNEL_MODERATOR_INPUT_SCHEMA,
    crate::ops::types::DISASSOCIATE_CHANNEL_FLOW_INPUT_SCHEMA,
    crate::ops::types::GET_CHANNEL_MEMBERSHIP_PREFERENCES_INPUT_SCHEMA,
    crate::ops::types::GET_CHANNEL_MESSAGE_INPUT_SCHEMA,
    crate::ops::types::GET_CHANNEL_MESSAGE_STATUS_INPUT_SCHEMA,
    crate::ops::types::GET_MESSAGING_SESSION_ENDPOINT_INPUT_SCHEMA,
    crate::ops::types::GET_MESSAGING_STREAMING_CONFIGURATIONS_INPUT_SCHEMA,
    crate::ops::types::LIST_CHANNEL_BANS_INPUT_SCHEMA,
    crate::ops::types::LIST_CHANNEL_FLOWS_INPUT_SCHEMA,
    crate::ops::types::LIST_CHANNEL_MEMBERSHIPS_INPUT_SCHEMA,
    crate::ops::types::LIST_CHANNEL_MEMBERSHIPS_FOR_APP_INSTANCE_USER_INPUT_SCHEMA,
    crate::ops::types::LIST_CHANNEL_MESSAGES_INPUT_SCHEMA,
    crate::ops::types::LIST_CHANNEL_MODERATORS_INPUT_SCHEMA,
    crate::ops::types::LIST_CHANNELS_INPUT_SCHEMA,
    crate::ops::types::LIST_CHANNELS_ASSOCIATED_WITH_CHANNEL_FLOW_INPUT_SCHEMA,
    crate::ops::types::LIST_CHANNELS_MODERATED_BY_APP_INSTANCE_USER_INPUT_SCHEMA,
    crate::ops::types::LIST_SUB_CHANNELS_INPUT_SCHEMA,
    crate::ops::types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::PUT_CHANNEL_EXPIRATION_SETTINGS_INPUT_SCHEMA,
    crate::ops::types::PUT_CHANNEL_MEMBERSHIP_PREFERENCES_INPUT_SCHEMA,
    crate::ops::types::PUT_MESSAGING_STREAMING_CONFIGURATIONS_INPUT_SCHEMA,
    crate::ops::types::REDACT_CHANNEL_MESSAGE_INPUT_SCHEMA,
    crate::ops::types::SEARCH_CHANNELS_INPUT_SCHEMA,
    crate::ops::types::SEND_CHANNEL_MESSAGE_INPUT_SCHEMA,
    crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UPDATE_CHANNEL_INPUT_SCHEMA,
    crate::ops::types::UPDATE_CHANNEL_FLOW_INPUT_SCHEMA,
    crate::ops::types::UPDATE_CHANNEL_MESSAGE_INPUT_SCHEMA,
    crate::ops::types::UPDATE_CHANNEL_READ_MARKER_INPUT_SCHEMA,
    &crate::ops::types::SearchField::SCHEMA,
    &crate::ops::types::MessageAttributeValue::SCHEMA,
];

/// The collection members of the family's SHARED tagging space, whose refusals state the
/// element shape's declared constraints ALONE.
///
/// The `/tags` space is the one space five of the six Amazon Chime services publish together
/// (`::service_common::chime_family`), and its recorded refusals word the nested set without
/// the presence requirement every other collection of this model carries
/// ([`stated_element_set`]) — so which set a clause nests follows the space the member
/// belongs to rather than the request that reached it.
const SHARED_TAG_SPACE_COLLECTIONS: &[&str] = &["tagKeys"];

/// State `refusal` the way this service states it, or `None` to keep the framework's own
/// wording (an authentication refusal, which is not an input-constraint failure).
///
/// The whole [`::smithy_server_runtime::Service::override_refusal`] body. [`stated_quoting`]
/// is the same body with the collections the request carried in hand, so a refusal the
/// framework's own walk words and one the pre-handler layer words differ in nothing but a
/// clause's value half.
pub fn stated(refusal: &Refusal) -> Option<Refused> {
    stated_quoting(refusal, &|_| None)
}

/// [`stated`], asking `quoted_collection` for the collection a clause stated at a COLLECTION
/// member quotes — the one value no violation carries, because the framework's walk reports
/// a constraint an ELEMENT broke at that element while this service states it at the member
/// the element belongs to.
///
/// The form the pre-handler layer in front of every modelled operation words a refusal
/// through ([`super::submitted_collections`]), which is the only layer still holding the
/// request those collections are read from.
pub fn stated_quoting(
    refusal: &Refusal,
    quoted_collection: &dyn Fn(&str) -> Option<String>,
) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    let stated: Vec<_> = violations
        .iter()
        .cloned()
        // A collection whose own `@length` a request broke is quoted as the collection the
        // request carried. The layer in front reads that collection off the request and has
        // already restored it; this is the one case a seam handed the violations ALONE can
        // still state, because an EMPTY collection is determined completely by the walk's own
        // size summary of it (`quoting_an_empty_submitted_collection`), and it leaves a
        // collection already restored untouched.
        .map(quoting_an_empty_submitted_collection)
        .map(|violation| in_hashed_enum_order(&violation))
        .collect();
    aws_validation_refusal_over_elements_stating(
        &Refusal::Invalid(stated),
        unanchored,
        |collection| quoted_collection(collection),
        stated_element_set,
    )
}

/// The requirement a grouped clause nests for the LIST member `collection`: every constraint
/// its element shape declares, in the order AWS's element clauses state them, closed by the
/// presence requirement an element of a collection that is not `@sparse` carries.
///
/// `None` for a member this model declares a MAP — whose offending entry keeps the clause
/// its own entry earns, and whose caller-chosen key may be spelled exactly like a list
/// position — and for one no shape above declares a collection of constrained scalars at,
/// which keeps the framework's own clause.
fn stated_element_set(collection: &str) -> Option<String> {
    let member = declaring_member(collection);
    if declares_map_member(DECLARING_SHAPES, member) {
        return None;
    }
    let declared = element_constraint_set(DECLARING_SHAPES, member)?;
    let mut requirements: Vec<String> = declared
        .into_iter()
        .map(|kind| requirement(as_this_service_states_it(kind)))
        .collect();
    if !SHARED_TAG_SPACE_COLLECTIONS.contains(&member) {
        requirements.push(requirement(ViolationKind::MissingRequiredMember));
    }
    Some(element_set_requirement(&requirements))
}

/// `kind` as this service states it wherever it appears: a `@pattern` as the expression the
/// API publishes, an enumerated set in the order the layer in front lists one, and every
/// other constraint unchanged.
///
/// The same two renderings [`stated_quoting`] applies to a violation's OWN clause, so a
/// constraint nested inside a collection's clause and one stated at a reported member cannot
/// be worded two ways.
fn as_this_service_states_it(kind: ViolationKind) -> ViolationKind {
    match kind {
        ViolationKind::Pattern(declared) => ViolationKind::Pattern(unanchored(&declared)),
        ViolationKind::EnumValue(declared) => ViolationKind::EnumValue(
            hashed_enum_order(&declared)
                .into_iter()
                .map(str::to_string)
                .collect(),
        ),
        other => other,
    }
}

/// The member a collection path names, as the shape declaring it names it: the LAST step of
/// the path, because a nested collection is declared by the structure that holds it rather
/// than by the operation's input.
fn declaring_member(collection: &str) -> &str {
    collection.rsplit('.').next().unwrap_or(collection)
}

#[cfg(test)]
mod tests {
    use super::{declaring_member, stated_element_set};

    /// RULE: the set a grouped clause nests is every constraint the element shape declares,
    /// in the order AWS's element clauses state them, closed by the presence requirement —
    /// and the tag-key list of the family's shared tagging space states the declared
    /// constraints alone.
    ///
    /// The rows span what the rule generalises over: a list declared on an operation INPUT
    /// whose element carries bounds and an expression, the same list declared by a SECOND
    /// operation, a list declared on a NESTED structure, the shared tagging space's own
    /// list, a MAP member (whose entry is no list element), and a member that is no
    /// collection at all.
    #[test]
    fn a_grouped_clause_nests_the_declared_element_set() {
        let arn_set = "Member must satisfy constraint: [Member must have length less than or \
                       equal to 1600, Member must have length greater than or equal to 5, \
                       Member must satisfy regular expression pattern: \
                       arn:[a-z0-9-\\.]{1,63}:[a-z0-9-\\.]{0,63}:[a-z0-9-\\.]{0,63}:[a-z0-9-\\.]\
                       {0,63}:[^/].{0,1023}, Member must not be null]";
        // (case, the collection a clause is stated at, the set it nests)
        let rows: [(&str, &str, Option<&str>); 7] = [
            (
                "the member ARNs a batch membership add names",
                "memberArns",
                Some(arn_set),
            ),
            (
                "the moderator ARNs a channel create seeds",
                "moderatorArns",
                Some(arn_set),
            ),
            (
                "a search field's values, declared on a nested structure",
                "fields.1.member.values",
                Some(
                    "Member must satisfy constraint: [Member must have length less than or \
                     equal to 512, Member must have length greater than or equal to 1, Member \
                     must satisfy regular expression pattern: [\\s\\S]*, Member must not be \
                     null]",
                ),
            ),
            (
                "the tag keys an untag call names, in the family's shared tagging space",
                "tagKeys",
                Some(
                    "Member must satisfy constraint: [Member must have length less than or \
                     equal to 128, Member must have length greater than or equal to 1]",
                ),
            ),
            (
                "a message attribute's string values, declared on a nested structure",
                "messageAttributes.greeting.stringValues",
                Some(
                    "Member must satisfy constraint: [Member must have length less than or \
                     equal to 512, Member must have length greater than or equal to 1, Member \
                     must satisfy regular expression pattern: [\\s\\S]*, Member must not be \
                     null]",
                ),
            ),
            // A map's entry is not a list's element, however its key is spelled.
            ("the message attribute map itself", "messageAttributes", None),
            ("a member that is no collection", "channelArn", None),
        ];
        for (case, collection, expected) in rows {
            let stated = stated_element_set(collection);
            assert_eq!(
                stated.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: the member a collection path names is its last step, whatever depth the path
    /// reached it at.
    #[test]
    fn the_declaring_member_is_the_paths_last_step() {
        // (case, the path, the member that declares it)
        let rows: [(&str, &str, &str); 4] = [
            ("a top-level list", "tagKeys", "tagKeys"),
            (
                "a list on a structure element",
                "fields.1.member.values",
                "values",
            ),
            (
                "a list on a map's value",
                "messageAttributes.greeting.stringValues",
                "stringValues",
            ),
            ("an empty path", "", ""),
        ];
        for (case, path, expected) in rows {
            let member = declaring_member(path);
            assert_eq!(
                member, expected,
                "case {case:?}: expected {expected:?}, got {member:?}"
            );
        }
    }
}
