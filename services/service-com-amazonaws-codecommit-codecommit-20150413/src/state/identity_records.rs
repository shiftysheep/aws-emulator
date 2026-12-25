// SPDX-License-Identifier: CC0-1.0

//! Whether an identity a request NAMES is one the account holds.
//!
//! Two reads of this service filter by an identity the caller states as an ARN — the
//! events of a pull request by the actor that made them, and a repository's pull
//! requests by their author — and each models its own
//! `…DoesNotExistException` for an ARN that names no identity of the account. That is
//! a question about the ACCOUNT's identities, so it is answered from the records IAM
//! holds, exactly as the git gate reads a principal
//! ([`crate::service::git_authorization`]): an IAM user ARN resolves against the users
//! `iam:CreateUser` wrote (which include the user this emulator's own published
//! credential speaks for, held from the moment the account exists), a role ARN and an
//! assumed-role session ARN against the roles `iam:CreateRole` wrote.
//!
//! The reading is shared here so the two operations cannot resolve one ARN
//! differently, and so neither of them decides existence from the events or pull
//! requests it is about to filter — an identity exists whether or not it has acted.

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;

/// Does the account hold the identity `arn` names?
///
/// Answered only where the ARN names an IAM entity this account's records can be asked
/// about — an IAM user, an IAM role, or an STS assumed-role session of one of its
/// roles. Every other well-formed identity ARN (a federated user, a principal of
/// another account, a service principal) is reported as HELD: this reads the evidence
/// the account carries and never refuses on the absence of a record it does not keep,
/// which is the same position [`crate::service::git_authorization`] takes. An engine
/// carrying no IAM store at all holds no record of any identity, and is read the same
/// way.
pub fn identity_arn_is_held<Eng: Send + Sync + 'static>(engine: &Eng, arn: &str) -> bool {
    let Some(iam) = iam_store::service_state(engine) else {
        return true;
    };
    let store = iam.lock();
    if let Some(role_name) = ::service_common::iam_role::assumed_role_session_role_name(arn) {
        return store.roles.contains_key(&iam_store::name_key(role_name));
    }
    if let Some(role_name) = ::service_common::iam_role::role_name(arn) {
        return store.roles.contains_key(&iam_store::name_key(role_name));
    }
    if let Some(user_name) = ::service_common::iam_role::user_name(arn) {
        return store.users.contains_key(&iam_store::name_key(user_name));
    }
    true
}

/// `ActorDoesNotExistException`'s message: what could not be done, the identity the
/// request named — the one value in the sentence — and what to provide instead.
pub fn actor_does_not_exist_message(actor_arn: &str) -> String {
    format!(
        "The pull request events could not be filtered because the specified user identity does \
         not exist. Specified identity: {actor_arn}. Verify that you provided a valid Amazon \
         Resource Name (ARN) for this user, and then try again."
    )
}

/// `AuthorDoesNotExistException`'s message: the same sentence for the same cause, with
/// the subject of the read that could not be filtered — a repository's pull requests
/// rather than one pull request's events.
pub fn author_does_not_exist_message(author_arn: &str) -> String {
    format!(
        "The pull requests could not be filtered because the specified user identity does not \
         exist. Specified identity: {author_arn}. Verify that you provided a valid Amazon \
         Resource Name (ARN) for this user, and then try again."
    )
}
