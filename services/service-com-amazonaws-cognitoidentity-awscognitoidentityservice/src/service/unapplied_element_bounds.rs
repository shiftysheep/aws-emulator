// SPDX-License-Identifier: CC0-1.0

//! The one modelled requirement of this service that the endpoint does not apply as the model
//! writes it: the `@length` MAXIMUM an ELEMENT of the provider-name list `UnlinkIdentity`
//! takes declares.
//!
//! `UnlinkIdentity$LoginsToRemove` targets `LoginsList`, whose element targets
//! `IdentityProviderName` — `@length {min: 1, max: 128}`
//! (`smithy_query(query="shape",shape="LoginsList,IdentityProviderName")`) — and a recorded
//! call carrying an entry PAST that maximum is SERVED past admission: the endpoint answers
//! the modelled `InvalidParameterException` for the provider name it carries
//! ([`crate::state::NO_PUBLIC_PROVIDER_MESSAGE`]), which only a request that reached the
//! handler can be answered with, while a name FURTHER past it is refused by the length rule
//! itself. So the maximum a name of this list is admitted by is the endpoint's own for a
//! provider name ([`crate::state::ADMITTED_PROVIDER_NAME_MAX`], the same figure the one other
//! member whose provider names run long is admitted by — [`super::map_key_constraints`]'s
//! role-mapping keys), and a name between the two maxima is the handler's to answer
//! (`crate::ops::unlink_identity`, which states what such a name is: no provider this service
//! could ever have indexed a login under).
//!
//! Nothing else about the list is relaxed: the element's `@length` MINIMUM keeps its refusal,
//! a name past the admitted maximum keeps its refusal, and every bound the request's other
//! members declare keeps its own. What still bounds the work such a request does: the handler
//! sweeps its login index once whatever the list carries, so a longer entry resolves no
//! provider and unlinks nothing.
//!
//! WHY a judgement in FRONT of the walk rather than a check in the handler: the walk that
//! refuses the request is model-driven and runs inside the framework's own
//! deserialize -> validate -> handle -> serialize sequence, before any handler is reached, so
//! no handler can admit a value it rejects. The only layer that can is one in front of that
//! sequence, which this service already has — [`super::validation::QuotingSubmittedValues`],
//! the per-operation wrapper where its pre-handler refusals are worded. The two steps are the
//! tree's shared ones (`service_common::past_the_walk`): this module only answers WHICH
//! requirement goes unapplied.

use ::aws_smithy_schema_server::{Violation, ViolationKind};
use ::service_common::validation::SubmittedEcho;
use ::service_common::validation_message::{element_set_requirement, requirement, stated_length};

/// The operation whose provider-name list carries the unapplied bound, as the model names it
/// and the routing table keys it.
const UNLINK_IDENTITY: &str = "UnlinkIdentity";

/// The member path a clause names that list at, which is also the prefix each of its elements
/// is reported under (`loginsToRemove.<position>.member`).
const LOGINS_TO_REMOVE: &str = "loginsToRemove";

/// The last segment of the path the constraint walk reports a LIST ELEMENT at.
const ELEMENT: &str = "member";

/// Whether `violation` is the one requirement this service does not apply as the model writes
/// it: the `@length` MAXIMUM of an ELEMENT of the provider-name list `UnlinkIdentity` takes,
/// broken by a name still inside the maximum the endpoint admits a provider name by.
///
/// `submitted` is the length of the value the request carried, which the violation itself does
/// not state ([`stated_length`] reads it off the value beside it). A length NOTHING measured
/// is read as past the admitted maximum, which is the fail-safe direction: the walk's own
/// refusal stands.
///
/// Keyed on the operation, the member, the CLASS of violation and that length — so the
/// element's MINIMUM, a bound broken by the list itself, a name past the admitted maximum and
/// a maximum broken by any other member of any other operation each keep the refusal the walk
/// raises for them.
#[must_use]
pub(super) fn is_unapplied(operation: &str, violation: &Violation, echo: &SubmittedEcho) -> bool {
    operation == UNLINK_IDENTITY
        && matches!(violation.kind, ViolationKind::MaxLength(_))
        && names_an_element_of(&violation.path, LOGINS_TO_REMOVE)
        && stated_length(violation, echo)
            .is_some_and(|submitted| submitted <= crate::state::ADMITTED_PROVIDER_NAME_MAX)
}

/// Whether `path` names an ELEMENT of the list member `member` — `<member>.<position>.member`
/// — rather than the member itself or anything deeper.
fn names_an_element_of(path: &str, member: &str) -> bool {
    let mut segments = path.split('.');
    segments.next() == Some(member)
        && segments
            .next()
            .is_some_and(|position| position.bytes().all(|byte| byte.is_ascii_digit()))
        && segments.next() == Some(ELEMENT)
        && segments.next().is_none()
}

/// The requirement a clause of `operation` states at the collection member `path` for a
/// constraint its ELEMENTS broke, where that is not the set the model declares — and `None`
/// everywhere else, which keeps the set read off the operation's own input shape.
///
/// The one member it answers for is the provider-name list `UnlinkIdentity` takes: a name of
/// that list is held to the length this endpoint admits a provider name by
/// ([`crate::state::ADMITTED_PROVIDER_NAME_MAX`]) rather than to the maximum
/// `IdentityProviderName` declares, so the clause states THAT maximum — a caller is answered
/// with the bounds its value was really held to rather than with one nothing applied, which is
/// the same rule the one other member whose provider names run long is stated under
/// ([`super::map_key_constraints`]).
#[must_use]
pub(super) fn stated_element_requirement(operation: &str, path: &str) -> Option<String> {
    (operation == UNLINK_IDENTITY && path == LOGINS_TO_REMOVE).then(|| {
        let admitted = ::std::convert::TryFrom::try_from(crate::state::ADMITTED_PROVIDER_NAME_MAX)
            .unwrap_or(i64::MAX);
        let floor = *crate::state::IDENTITY_PROVIDER_NAME_LENGTH.start();
        let floor = ::std::convert::TryFrom::try_from(floor).unwrap_or(i64::MAX);
        element_set_requirement(&[
            requirement(ViolationKind::MaxLength(admitted)),
            requirement(ViolationKind::MinLength(floor)),
        ])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation at `path` of class `kind`, as the collecting walk builds one.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: None,
            sensitive: false,
        }
    }

    /// The value the request carried for it, as the collecting walk hands one back beside the
    /// violation.
    fn echo(length: usize) -> SubmittedEcho {
        SubmittedEcho::Rendered("p".repeat(length))
    }

    /// One name past the modelled maximum and inside the admitted one.
    const PAST_THE_MODELLED_MAXIMUM: usize = 129;

    /// RULE: only the `@length` maximum of an ELEMENT of the provider-name list the unlink
    /// takes goes unapplied, and only up to the maximum this endpoint admits a provider name
    /// by — not that element's minimum, not a bound of the list itself, not the same class at
    /// the same member on another operation, and not another member.
    #[test]
    fn only_the_unlinks_admitted_provider_names_go_unapplied() {
        let far_past_the_admitted_maximum = crate::state::ADMITTED_PROVIDER_NAME_MAX * 4;
        let rows: Vec<(&str, &str, Violation, SubmittedEcho, bool)> = vec![
            (
                "an entry one character past the element maximum",
                UNLINK_IDENTITY,
                violation("loginsToRemove.0.member", ViolationKind::MaxLength(128)),
                echo(PAST_THE_MODELLED_MAXIMUM),
                true,
            ),
            (
                "an entry past that maximum at a later position",
                UNLINK_IDENTITY,
                violation("loginsToRemove.7.member", ViolationKind::MaxLength(128)),
                echo(PAST_THE_MODELLED_MAXIMUM),
                true,
            ),
            (
                "an entry AT the maximum the endpoint admits",
                UNLINK_IDENTITY,
                violation("loginsToRemove.0.member", ViolationKind::MaxLength(128)),
                echo(crate::state::ADMITTED_PROVIDER_NAME_MAX),
                true,
            ),
            (
                "an entry one character past the maximum the endpoint admits",
                UNLINK_IDENTITY,
                violation("loginsToRemove.0.member", ViolationKind::MaxLength(128)),
                echo(crate::state::ADMITTED_PROVIDER_NAME_MAX + 1),
                false,
            ),
            (
                "an entry far past the maximum the endpoint admits",
                UNLINK_IDENTITY,
                violation("loginsToRemove.0.member", ViolationKind::MaxLength(128)),
                echo(far_past_the_admitted_maximum),
                false,
            ),
            (
                "an entry whose length nothing at hand measured",
                UNLINK_IDENTITY,
                violation("loginsToRemove.0.member", ViolationKind::MaxLength(128)),
                SubmittedEcho::Unrendered,
                false,
            ),
            (
                "an empty entry, under the element minimum",
                UNLINK_IDENTITY,
                violation("loginsToRemove.0.member", ViolationKind::MinLength(1)),
                SubmittedEcho::Rendered(String::new()),
                false,
            ),
            (
                "a bound broken by the list itself",
                UNLINK_IDENTITY,
                violation("loginsToRemove", ViolationKind::MaxLength(128)),
                echo(PAST_THE_MODELLED_MAXIMUM),
                false,
            ),
            (
                "the identity id past its maximum",
                UNLINK_IDENTITY,
                violation("identityId", ViolationKind::MaxLength(55)),
                echo(56),
                false,
            ),
            (
                "a Logins token past its maximum",
                UNLINK_IDENTITY,
                violation("logins.graph.facebook.com", ViolationKind::MaxLength(50_000)),
                echo(50_001),
                false,
            ),
            (
                "a list element past its maximum on another operation",
                "GetId",
                violation("loginsToRemove.0.member", ViolationKind::MaxLength(128)),
                echo(PAST_THE_MODELLED_MAXIMUM),
                false,
            ),
            (
                "a member whose name only starts with the list's",
                UNLINK_IDENTITY,
                violation("loginsToRemoveLater.0.member", ViolationKind::MaxLength(128)),
                echo(PAST_THE_MODELLED_MAXIMUM),
                false,
            ),
            (
                "a value deeper than one element of the list",
                UNLINK_IDENTITY,
                violation(
                    "loginsToRemove.0.member.name",
                    ViolationKind::MaxLength(128),
                ),
                echo(PAST_THE_MODELLED_MAXIMUM),
                false,
            ),
        ];

        for (case, operation, violation, echo, expected) in &rows {
            let actual = is_unapplied(operation, violation, echo);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected is_unapplied == {expected}, got {actual}"
            );
        }
    }
}
