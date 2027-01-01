// SPDX-License-Identifier: CC0-1.0

//! Resolving a request's `ContactId` to a contact of the Amazon Connect instance it names —
//! the second half of the address the front door resolves before the request's body is
//! validated against the model's own constraints.
//!
//! # The rule
//!
//! A request to Contact Lens addresses one contact under one instance, and Amazon Connect's
//! front door resolves BOTH halves of that address before anything looks at the body. A value
//! that no contact can be addressed by resolves to no contact, and the call is refused with the
//! front door's own refusal ([`super::unauthorized`]) rather than with a complaint about the
//! member's own `@length` clause, which is never reached. So a request carrying a value too
//! long to be a contact identifier is answered "Unauthorized" and never told what its body
//! said, whatever else the body carries.
//!
//! A contact is addressed by the identifier Amazon Connect's OWN model declares for it — the
//! service that mints contacts: `com.amazonaws.connect#ContactId`, a string of 1 to 256
//! characters with no further form
//! (`smithy_query(query="shape", shape="ContactId", model_path="services/service-com-amazonaws-connect-amazonconnectservice/smithy-model/com-amazonaws-connect-amazonconnectservice.json")`).
//! THIS service's model states its own `ContactId` as `@length 1..256` with `@pattern "\S"`,
//! the same bounds read off the member the request carries, which is why the bound is the one
//! thing that decides resolution here.
//!
//! Resolution is about the identifier's FORM and not about whether the instance holds that
//! contact: a well-formed identifier no contact of the instance was ever minted for clears this
//! stage and is answered by the stage behind it, which is what keeps this refusal from
//! reporting whether a contact exists.

/// The member of this operation's input that names the contact to resolve
/// (`smithy_query(query="operation", operation="ListRealtimeContactAnalysisSegments")`:
/// `ContactId`, `@required`), spelled as the restJson1 body carries it.
pub(super) const CONTACT_ID_MEMBER: &str = "ContactId";

/// The fewest characters a contact identifier has, as Amazon Connect's own model declares the
/// bound (see the module docs).
const CONTACT_ID_MIN_LENGTH: usize = 1;

/// The most characters a contact identifier has, from the same declaration.
const CONTACT_ID_MAX_LENGTH: usize = 256;

/// The `ContactId` the request names, or `None` for a request that names none — a body that is
/// not a JSON object, or one carrying no string under that member.
///
/// Read from the REQUEST's own body (through [`super::front_door::body_members`], the front
/// door's one reader of it), because this stage runs ahead of the walk that builds the
/// operation's input: a request refused here was never deserialized. A request that names none
/// has nothing to resolve, so it is not this stage's to refuse: the member it left out (or gave
/// a value of the wrong type) is a fact about the BODY, which the stage behind this one states.
pub(super) fn named_contact(
    members: Option<&::serde_json::Map<String, ::serde_json::Value>>,
) -> Option<&str> {
    super::front_door::named(members, CONTACT_ID_MEMBER)
}

/// Whether `id` addresses a contact: a value of the length a contact identifier has (see the
/// module docs), measured in CHARACTERS, which is what a Smithy `@length` clause counts.
#[must_use]
pub(super) fn resolves_to_contact(id: &str) -> bool {
    (CONTACT_ID_MIN_LENGTH..=CONTACT_ID_MAX_LENGTH).contains(&id.chars().count())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a value resolves to a contact exactly when it is of the length a contact
    /// identifier has — the bound Amazon Connect's own model declares — whatever its form.
    ///
    /// The rows span what the rule generalises over: the length of the value (each published
    /// bound and one past it), the alphabet it is written in, and the form it takes.
    #[test]
    fn only_a_value_of_a_contact_identifiers_length_resolves() {
        let guid = "b5f87632-2a3b-4c5d-9e8f-0a1b2c3d4e5f";
        // (case, identifier, resolves)
        let rows: [(&str, String, bool); 9] = [
            ("a guid", guid.to_string(), true),
            ("one character", "c".to_string(), true),
            ("a name that is not a guid", "contact-1".to_string(), true),
            // The published bounds, and one past each of them.
            ("the shortest identifier", "a".to_string(), true),
            ("the longest identifier", "a".repeat(256), true),
            ("one character past the longest", "a".repeat(257), false),
            ("far past the longest", "a".repeat(4096), false),
            ("one character short of the shortest", String::new(), false),
            // Characters, not bytes: 256 two-byte characters are 512 bytes and still an
            // identifier of the longest admitted length.
            ("the longest identifier in two-byte characters", "é".repeat(256), true),
        ];

        for (case, id, expected) in rows {
            let resolved = resolves_to_contact(&id);
            assert_eq!(
                resolved, expected,
                "case {case:?}: expected resolves_to_contact(a {}-character value) to be \
                 {expected}, got {resolved}",
                id.chars().count()
            );
        }
    }

    /// RULE: the stage reads the identifier the request NAMES, so a body naming none — or
    /// naming it as something other than a string — has nothing to resolve.
    #[test]
    fn the_named_contact_is_the_string_the_body_carries() {
        // (case, the body the request carried, the identifier named)
        let rows: [(&str, ::serde_json::Value, Option<&str>); 5] = [
            ("a string", ::serde_json::json!({ "ContactId": "c-1" }), Some("c-1")),
            ("no such member", ::serde_json::json!({ "InstanceId": "i-1" }), None),
            ("a number", ::serde_json::json!({ "ContactId": 7 }), None),
            ("null", ::serde_json::json!({ "ContactId": null }), None),
            ("an empty body", ::serde_json::json!({}), None),
        ];

        for (case, body, expected) in rows {
            let members = body.as_object().cloned().expect("a JSON object");
            let named = named_contact(Some(&members));
            assert_eq!(
                named, expected,
                "case {case:?}: expected {expected:?}, got {named:?}"
            );
        }
    }
}
