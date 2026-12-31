// SPDX-License-Identifier: CC0-1.0

//! Refusal sentences more than one handler of this service states.
//!
//! Each one is the whole difference a client sees for its class of refusal, and each is
//! raised by several handlers, so it is worded here once rather than in each of them.
//!
//! `InvalidUserGroupStateFault` is "the user group is not in an active state", and several
//! handlers answer it — the change to a user group itself, and the changes and creates that
//! ATTACH one to another resource — so the sentence is stated here once rather than in
//! each of them. Its words are the whole difference a client sees: the message is the only
//! place the service reports WHICH status blocked the call, which is what a caller racing
//! two changes, or waiting to retry, reads.
//!
//! The service states such a gate as two sentences: the group's id as the request named it
//! and the status the group carries now as a describe reports it, then the status that
//! class of call admits. The sibling gate for a DELETE states the same shape over the two
//! statuses a delete admits ([`crate::state::user_group_delete_state_refusal`]). Neither
//! template carries anything from one call's values.

use crate::state::{
    UserGroupRecord, UserRecord, DEFAULT_ENGINE, DEFAULT_USER_ID, STATUS_DELETING,
    USER_STATUS_ACTIVE,
};

/// How this service refuses a call that would CHANGE the built-in `default`
/// user: `default user can't be <action>.`
///
/// `action` is what the call would have done to it (`deleted`, `modified`). The
/// built-in user governs the access every RBAC user group gives a client that
/// authenticates as nobody in particular, so the service keeps it as it ships
/// and the two handlers that could change it refuse with this one sentence. The
/// id in it is the built-in user's own ([`DEFAULT_USER_ID`]) rather than the
/// characters the request wrote it with, so every spelling of that one id is
/// answered the same way.
pub fn built_in_user_refusal(action: &str) -> String {
    format!("{DEFAULT_USER_ID} user can't be {action}.")
}

/// Why `group` cannot take part in a change at this instant, or `None` when it can.
///
/// A group still being created, already carrying a change the clock has not settled, or on
/// its way out takes no further change; the refusal reports the group's own id and its
/// current status, both read off the record the store holds.
pub fn user_group_change_state_refusal(group: &UserGroupRecord) -> Option<String> {
    (group.status != USER_STATUS_ACTIVE).then(|| user_group_state_sentence(group))
}

/// Why `group` cannot be ATTACHED to a resource a create is provisioning, or `None` when it
/// can.
///
/// A narrower gate than a change to the group itself: a group still coming up can be
/// attached, because the create provisions its own resources over a span of its own and the
/// two settle side by side, while a group on its way OUT is about to stop holding anybody —
/// which is the state `InvalidUserGroupStateFault` ("the user group is not in an active
/// state") refuses. The sentence is the same one a blocked change states, so a client reads
/// one wording for the status that blocked its call.
pub fn user_group_attachment_state_refusal(group: &UserGroupRecord) -> Option<String> {
    (group.status == STATUS_DELETING).then(|| user_group_state_sentence(group))
}

/// The sentence both gates above state: the group's own id and the status it carries now,
/// then the status this class of call admits.
fn user_group_state_sentence(group: &UserGroupRecord) -> String {
    format!(
        "User group {} has status {}. Only {} user groups can be modified.",
        group.user_group_id, group.status, USER_STATUS_ACTIVE
    )
}

/// How ElastiCache refuses a `DeleteUserGroup` naming a group a resource still
/// grants access through: `User group <id> can't be deleted because it is still
/// associated with at least 1 replication group or serverless cache.`
///
/// The one variable part is the `UserGroupId` the request named; the count
/// phrase is fixed text, and neither the replication groups nor the serverless
/// caches the group is attached to are named — a group with one attachment and a
/// group with several are refused with the same sentence, which is what a client
/// matching on the text sees.
pub fn user_group_in_use_refusal(user_group_id: &str) -> String {
    format!(
        "User group {user_group_id} can't be deleted because it is still associated with at \
         least 1 replication group or serverless cache."
    )
}

/// How ElastiCache words `DuplicateUserNameFault` for a membership in which two members carry
/// one user name: `User group can't contain users with the same user name. Found conflict for
/// <user name>.`
///
/// The conflict is about the GROUP, not about either user's own id: a user name is what the
/// engine's ACL calls a member of a group by, so a membership carrying one name twice names no
/// single member. The leading sentence is fixed and the one variable part is the shared user
/// name, read off the users the membership resolves to.
///
/// Stated here once because the create that builds a membership and the modify that changes
/// one refuse the same class, and the sentence is the whole difference a client matching on the
/// message sees.
pub fn duplicate_user_name_message(user_name: &str) -> String {
    format!(
        "User group can't contain users with the same user name. Found conflict for {user_name}."
    )
}

/// Why the user `user` cannot be a member of a user group listed for `group_engine` — or `None`
/// when it can.
///
/// A user group lists ONE engine (`CreateUserGroup$Engine`, "the options are valkey or redis")
/// and so does every user the caller creates (`CreateUser$Engine`), and the access control of one
/// engine does not carry the users of the other: a member whose engine is not the group's is
/// refused with the modelled `InvalidParameterValueException`, on the create that would build such
/// a membership and on the modify that would add one to a group that already exists.
///
/// The BUILT-IN user ([`DEFAULT_USER_ID`]) is the one exception, because it is not a user created
/// for an engine of the caller's choosing: it is the `default`-named member a group gets when the
/// caller brings none of its own, and a user group of either engine may hold it.
///
/// `requested` is the id as the request spelled it, which is what the sentence reports; the engine
/// and the identity are read off the stored user. Each engine is named in the prose spelling the
/// service words it with; the rest is fixed text.
pub fn cross_engine_member_refusal(
    user: &UserRecord,
    requested: &str,
    group_engine: &str,
) -> Option<String> {
    if user.user_id == DEFAULT_USER_ID || user.engine.eq_ignore_ascii_case(group_engine) {
        return None;
    }
    Some(format!(
        "{} user {requested} cannot be added to user group with engine {}",
        engine_in_prose(&user.engine),
        engine_in_prose(group_engine)
    ))
}

/// How this service spells a stored engine name inside a sentence: the lowercase name it stores
/// ([`crate::state::USER_ENGINES`]) with its first letter capitalised, which is how ElastiCache
/// names an engine in prose.
fn engine_in_prose(engine: &str) -> String {
    let mut characters = engine.chars();
    match characters.next() {
        Some(first) => first.to_ascii_uppercase().to_string() + characters.as_str(),
        None => String::new(),
    }
}

/// Whether a user group listed for `engine` has to hold a member whose user name is the built-in
/// one ([`crate::state::DEFAULT_USER_NAME`]).
///
/// It is the REDIS OSS access-control rule, which is what the service's own sentence for it
/// states ("Redis user group needs to contain a user with the user name default.", see
/// [`crate::state::DEFAULT_USER_REQUIRED_MESSAGE`]): a group listed for Redis OSS is refused
/// without one, and a group listed for Valkey carries whichever members it was given.
///
/// Asked by both writers of a membership — the create that builds one and the modify that
/// changes one — so the two cannot disagree about which groups the rule is asked of, which would
/// leave a membership one of them accepted and the other could not reach.
pub fn default_user_required_of(engine: &str) -> bool {
    engine.eq_ignore_ascii_case(DEFAULT_ENGINE)
}
