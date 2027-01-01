// SPDX-License-Identifier: CC0-1.0

//! Resolving a request's `InstanceId` to an Amazon Connect instance — half of the address the
//! front door resolves BEFORE the request's body is validated against the model's own
//! constraints.
//!
//! # The rule
//!
//! Contact Lens is reached through Amazon Connect's own front door, which resolves the
//! `InstanceId` the request names to an Amazon Connect instance before anything else looks
//! at the request. An identifier that is not one an Amazon Connect instance can be
//! addressed by resolves to no instance, and such a request is refused with the front door's
//! own refusal ([`super::unauthorized`]) — not as a statement about the body's `@length` or
//! `@pattern` clauses, which are never reached, and not as a statement about whether the
//! contact has a live analysis session, which is the stage behind this one. The other half of
//! the address, the contact under that instance, is [`super::contact_id`].
//!
//! An Amazon Connect instance is addressed by the identifier Amazon Connect's OWN model
//! declares for it: a GUID, optionally prefixed by the instance's ARN
//! (`^(arn:(aws|aws-us-gov):connect:[a-z]{2}-[a-z]+-[0-9]{1}:[0-9]{1,20}:instance/)?[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$`,
//! the `InstanceId` member of `com.amazonaws.connect#DescribeContactFlowAliasRequest` and
//! of every other operation of that service that declares the member's form —
//! `smithy_query(query="operation", operation="DescribeContactFlowAlias", model_path="services/service-com-amazonaws-connect-amazonconnectservice/smithy-model/com-amazonaws-connect-amazonconnectservice.json")`).
//! THIS service's model states `InstanceId` only as `@length 1..256` with `@pattern "\S"`,
//! which is why the form has to be read off the service that mints the instance.
//!
//! Resolution is about the identifier's FORM and not about whether the account holds that
//! instance: a well-formed identifier the account never created clears this stage and is
//! answered by the stage behind it, which is what keeps this refusal from reporting whether
//! an instance exists.
//!
//! Both forms address the SAME instance, so what the rest of this service derives from the
//! identifier is derived from the instance itself ([`addressed_instance`]) rather than from the
//! spelling the request used: otherwise one instance would be two resources to ask IAM about
//! and two namespaces to hold its state under.

use ::regex::Regex;

/// The member of this operation's input that names the instance to resolve
/// (`smithy_query(query="operation", operation="ListRealtimeContactAnalysisSegments")`:
/// `InstanceId`, `@required`), spelled as the restJson1 body carries it.
const INSTANCE_ID_MEMBER: &str = "InstanceId";

/// The `InstanceId` the request names, or `None` for a request that names none — a body
/// that is not a JSON object, or one carrying no string under that member.
///
/// Read from the REQUEST's own body (through [`super::front_door::body_members`], this
/// layer's one reader of it), because this stage runs ahead of the walk that builds the
/// operation's input: a request refused here was never deserialized. A request that names
/// none has nothing to resolve, so it is not this stage's to refuse: the member it left out
/// (or gave a value of the wrong type) is a fact about the BODY, which the stage behind this
/// one states.
pub(super) fn named_instance(
    members: Option<&::serde_json::Map<String, ::serde_json::Value>>,
) -> Option<&str> {
    super::front_door::named(members, INSTANCE_ID_MEMBER)
}

/// Whether `id` addresses an Amazon Connect instance: the GUID an instance is identified
/// by, on its own or as the resource of that instance's ARN (see the module docs).
#[must_use]
pub(super) fn resolves_to_instance(id: &str) -> bool {
    CONNECT_INSTANCE_ID.is_match(id)
}

/// Amazon Connect's own `InstanceId` expression, verbatim as that service's model declares
/// it (see the module docs): a GUID, optionally prefixed by the instance's ARN, anchored at
/// both ends so the WHOLE identifier has to satisfy it.
const CONNECT_INSTANCE_ID_PATTERN: &str = concat!(
    r"^(arn:(aws|aws-us-gov):connect:[a-z]{2}-[a-z]+-[0-9]{1}:[0-9]{1,20}:instance/)?",
    r"[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$"
);

/// The Amazon Connect instance `id` addresses, as that instance's OWN identifier: the GUID,
/// whichever of the two forms above the request spelled it in.
///
/// This is what every value this service builds from a request's `InstanceId` is built from —
/// the contact ARN IAM is asked about and the key the instance's stored state is held under —
/// so the two forms the front door resolves to one instance address one resource and one
/// namespace (see the module docs).
///
/// An identifier no instance can be addressed by (the form this stage refuses) addresses no
/// instance to resolve, so it is answered as given.
#[must_use]
pub(crate) fn addressed_instance(id: &str) -> &str {
    let Some(captures) = CONNECT_INSTANCE_ID.captures(id) else {
        return id;
    };
    // Group 1 of the expression above is its optional ARN prefix, so what follows that prefix
    // is the instance's own identifier; a bare GUID matched without it and is already that.
    match captures.get(1) {
        Some(prefix) => &id[prefix.end()..],
        None => id,
    }
}

/// That expression, compiled once for the whole process.
static CONNECT_INSTANCE_ID: ::std::sync::LazyLock<Regex> = ::std::sync::LazyLock::new(|| {
    Regex::new(CONNECT_INSTANCE_ID_PATTERN).expect("the model's own expression compiles")
});

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: an identifier resolves to an instance only when it is the GUID an Amazon
    /// Connect instance is identified by, bare or as the resource of that instance's ARN.
    ///
    /// The rows span what the rule generalises over: the form of the identifier (a GUID, a
    /// GUID's ARN, neither), its case, its length, and the ARN's own shape.
    #[test]
    fn only_a_connect_instance_identifier_resolves() {
        let guid = "4cd1aa0d-1f2e-4b3c-8d4e-5f60718293a4";
        // (case, identifier, resolves)
        let rows: [(&str, String, bool); 15] = [
            ("a bare guid", guid.to_string(), true),
            (
                "the instance's own arn",
                format!("arn:aws:connect:us-east-1:000000000000:instance/{guid}"),
                true,
            ),
            (
                "a govcloud instance arn",
                format!("arn:aws-us-gov:connect:us-gov-1:000000000000:instance/{guid}"),
                true,
            ),
            ("whitespace only", "\t\t".to_string(), false),
            ("spaces only", "   ".to_string(), false),
            ("empty", String::new(), false),
            ("a non-guid name", "inst-1".to_string(), false),
            (
                "a 256-character non-guid",
                format!("{guid}{}", "a".repeat(256))[..256].to_string(),
                false,
            ),
            ("an uppercase guid", guid.to_uppercase(), false),
            (
                "a guid with a group too long",
                format!("{guid}0"),
                false,
            ),
            (
                "a guid missing a group",
                guid.rsplit_once('-')
                    .map(|(head, _)| head.to_string())
                    .expect("the guid has five groups"),
                false,
            ),
            (
                "another service's instance arn",
                format!("arn:aws:connectcases:us-east-1:000000000000:instance/{guid}"),
                false,
            ),
            (
                "an arn naming another resource type",
                format!("arn:aws:connect:us-east-1:000000000000:queue/{guid}"),
                false,
            ),
            (
                "an arn with a trailing field",
                format!("arn:aws:connect:us-east-1:000000000000:instance/{guid}:extra"),
                false,
            ),
            (
                "an arn whose account is not digits",
                format!("arn:aws:connect:us-east-1:not-an-account:instance/{guid}"),
                false,
            ),
        ];

        for (case, id, expected) in rows {
            let resolved = resolves_to_instance(&id);
            assert_eq!(
                resolved, expected,
                "case {case:?}: expected resolves_to_instance({id:?}) to be {expected}, got \
                 {resolved}"
            );
        }
    }

    /// RULE: an identifier that addresses an instance addresses it by the instance's own
    /// identifier — the GUID — whichever of the forms it is spelled in, and nothing of the
    /// spelling (the partition, the Region or the account the ARN carries) is part of it.
    ///
    /// The rows span what the rule generalises over: the form of the identifier, and the
    /// partition, Region and account of the ARN form.
    #[test]
    fn an_identifier_addresses_the_instance_by_its_own_identifier() {
        let guid = "4cd1aa0d-1f2e-4b3c-8d4e-5f60718293a4";
        // (case, identifier, the instance it addresses)
        let rows: [(&str, String, &str); 7] = [
            ("a bare guid", guid.to_string(), guid),
            (
                "the instance's own arn",
                format!("arn:aws:connect:us-east-1:000000000000:instance/{guid}"),
                guid,
            ),
            (
                "an arn in another region",
                format!("arn:aws:connect:eu-west-1:000000000000:instance/{guid}"),
                guid,
            ),
            (
                "an arn of another account",
                format!("arn:aws:connect:us-east-1:123456789012:instance/{guid}"),
                guid,
            ),
            (
                "a govcloud instance arn",
                format!("arn:aws-us-gov:connect:us-gov-1:000000000000:instance/{guid}"),
                guid,
            ),
            // An identifier no instance can be addressed by resolves to no instance, so there
            // is nothing to take from it: it is answered as given.
            ("a non-guid name", "inst-1".to_string(), "inst-1"),
            (
                "another service's instance arn",
                format!("arn:aws:connectcases:us-east-1:000000000000:instance/{guid}"),
                "arn:aws:connectcases:us-east-1:000000000000:instance/4cd1aa0d-1f2e-4b3c-8d4e-5f60718293a4",
            ),
        ];

        for (case, id, expected) in rows {
            let addressed = addressed_instance(&id);
            assert_eq!(
                addressed, expected,
                "case {case:?}: expected addressed_instance({id:?}) to be {expected:?}, got \
                 {addressed:?}"
            );
            // Taking the instance of an identifier already reduced to it changes nothing.
            assert_eq!(
                addressed_instance(addressed),
                addressed,
                "case {case:?}: expected addressing the instance to be idempotent, got {:?}",
                addressed_instance(addressed)
            );
        }
    }
}
