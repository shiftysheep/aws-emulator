// SPDX-License-Identifier: CC0-1.0

//! WHO a build records as the entity that started it.
//!
//! # The rule this module implements
//!
//! `Build$initiator` is "the entity that started the build": "if a user started the build,
//! the user's name (for example, `MyUserName`)", and a build a role started is recorded under
//! the SESSION of that role, `<role name>/<session name>` — the two halves an assumed-role
//! session's own principal is named by. So the value is a NAME of the identity that made the
//! call, read from the credential the call was signed with and from nothing in the request
//! body: no member of a start names the initiator, and a client cannot ask for one.
//!
//! Which identity a presented credential speaks for is the question
//! [`super::identity_authorization`] already answers for the authorization decision, so it is
//! asked there and not again here: the principal a refusal of a start blames and the principal
//! the build it started reports are one answer, and a session this emulator minted for another
//! service's work reports that service's role exactly as a session a client assumed does.
//!
//! What a name is read out of is the principal's ARN alone, through the tree's shared readings
//! of an identity ARN (`::service_common::iam_role`), so the same spelling IAM holds an entity
//! under is the spelling a build reports.
//!
//! # What this does not report
//!
//! A credential whose principal carries no name at all — an expired session, which speaks for
//! nobody — leaves the access key id that was presented, because there is no identity to name
//! and the start still has to say what asked for it.

/// What separates the role from the session in the name a build started by a role session is
/// recorded under.
const SESSION_SEPARATOR: char = '/';

/// WHO started a build this request starts: the name of the identity the request was signed
/// as.
///
/// The principal is resolved once, where every other decision about the caller resolves it
/// ([`super::identity_authorization::request_principal`]), and then NAMED
/// ([`initiator_of_principal`]).
pub fn request_initiator<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> String {
    let principal = super::identity_authorization::request_principal(engine, ctx);
    initiator_of_principal(&principal.arn)
        .unwrap_or_else(|| super::request_access_key_id(ctx.parts()))
}

/// The name a build started by the principal `principal_arn` is recorded under, or `None`
/// where that value names no identity this reading can take a name out of.
///
/// * an assumed-role session (`arn:<partition>:sts::<account>:assumed-role/<role>/<session>`)
///   is named `<role>/<session>`, the two halves of the session itself — which is why the
///   first segment of such an initiator is the name of the role the call was made under;
/// * an IAM user (`arn:<partition>:iam::<account>:user<path><name>`) is named by its name,
///   which is what the model's own example of a user-started build carries (`MyUserName`) —
///   a user held under a path is named the way IAM holds it, without the path.
#[must_use]
pub fn initiator_of_principal(principal_arn: &str) -> Option<String> {
    let session = ::service_common::iam_role::assumed_role_session_role_name(principal_arn)
        .zip(::service_common::iam_role::assumed_role_session_name(
            principal_arn,
        ));
    if let Some((role, session)) = session {
        return Some(format!("{role}{SESSION_SEPARATOR}{session}"));
    }
    ::service_common::iam_role::user_name(principal_arn).map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The account every ARN below names, which is the one this emulator serves: the shared
    /// readings of an identity ARN answer about THIS account's identities.
    fn account() -> String {
        ::emulator_server::emulator_account_id().to_string()
    }

    /// RULE: a build is recorded under the NAME of the identity that started it — a role
    /// session as `<role>/<session>`, a user as its own name — and under nothing else.
    ///
    /// The rows span the class rather than one recorded case: they differ along the kind of
    /// identity (session, user), the PATH the entity is held under, the characters its name
    /// carries, the partition, and the values that name no identity at all.
    #[test]
    fn a_build_is_recorded_under_the_name_of_the_identity_that_started_it() {
        let account = account();
        // (case, the principal's ARN, the initiator it is recorded under)
        let rows: [(&str, String, Option<&str>); 9] = [
            (
                "a session of a role",
                format!("arn:aws:sts::{account}:assumed-role/nightly-builder/a-session"),
                Some("nightly-builder/a-session"),
            ),
            (
                // A role's PATH is not part of its session's ARN, so the first segment is the
                // name IAM holds the role under either way.
                "a session whose role is held under a path",
                format!("arn:aws:sts::{account}:assumed-role/service-role/9f2c1b"),
                Some("service-role/9f2c1b"),
            ),
            (
                "a session whose name carries the characters a session name may",
                format!("arn:aws:sts::{account}:assumed-role/Build_Role-1/session.name@2"),
                Some("Build_Role-1/session.name@2"),
            ),
            (
                "a session of another partition's role",
                format!("arn:aws-us-gov:sts::{account}:assumed-role/gov-builder/a-session"),
                Some("gov-builder/a-session"),
            ),
            (
                "an IAM user at the account root",
                format!("arn:aws:iam::{account}:user/MyUserName"),
                Some("MyUserName"),
            ),
            (
                "an IAM user held under a path",
                format!("arn:aws:iam::{account}:user/engineering/builds/ada"),
                Some("ada"),
            ),
            (
                "the account's own published credential, which is that account's IAM user",
                ::service_common::caller_principal::ambient_user_arn(),
                Some(::service_common::caller_principal::AMBIENT_USER_NAME),
            ),
            (
                "a role's own ARN, which is no identity a call is made as",
                format!("arn:aws:iam::{account}:role/nightly-builder"),
                None,
            ),
            (
                "a credential that speaks for nobody",
                "an expired session credential (AKIAEXAMPLE)".to_string(),
                None,
            ),
        ];
        for (case, arn, expected) in rows {
            let named = initiator_of_principal(&arn);
            assert_eq!(
                named.as_deref(),
                expected,
                "case {case:?}: expected the initiator {expected:?} for {arn}, got {named:?}"
            );
        }
    }
}
