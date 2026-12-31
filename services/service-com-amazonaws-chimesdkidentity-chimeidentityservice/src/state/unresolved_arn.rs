// SPDX-License-Identifier: CC0-1.0

//! The ONE rule that decides how a request addressing an ARN this service holds no live
//! resource for is refused.
//!
//! Every resource of this service hangs off exactly one `AppInstance`, so the question a
//! handler has to answer before it can serve a call addressed by an ARN is always the same
//! one: this store holds no resource under that ARN, so which error class and which
//! sentence does the refusal carry. What those handlers cannot share is the error ENUM —
//! each operation's generated enum is its own type — so the decision is stated here once and
//! each handler only wraps it in the variant of its own enum. A change to the rule is then
//! made in one place and the answers of the many operations that make this distinction
//! cannot drift apart.
//!
//! The rule is stated ONCE, by [`classify_unresolved_arn`], over the same
//! [`super::UnresolvedArn`] the tagging routes read — and
//! [`super::tagging_arn::tagging_arn_refusal`] reads its own-store half from that very
//! classifier, so the class and the `Code` a tagging call answers an unresolvable ARN with
//! and the ones a describe/update/delete answers it with are one decision and cannot drift
//! apart:
//!
//! * The `AppInstance` the ARN belongs to has been DELETED — its own ARN, or the ARN of a
//!   resource the delete cascaded away with it — so the instance that would have served the
//!   call is gone and the call is one this caller may no longer make: the modelled
//!   `ForbiddenException`, carrying the service's one forbidden sentence
//!   ([`super::FORBIDDEN_REQUEST_MESSAGE`]).
//! * Nothing this service holds ever carried the ARN, which is a request naming an ABSENT
//!   resource. The absence is reported through the most specific absence shape the SERVING
//!   operation's own model declares — the modelled `NotFoundException` (HTTP 404) where it
//!   declares one, else the modelled `BadRequestException` (HTTP 400) — identified by the
//!   `NotFound` code, with the sentence the classifier's one parameter: the one part of the
//!   refusal that differs between callers, naming the resource the ARN was addressed AS
//!   ([`AddressedResource`]) where the caller is addressed by that ARN.
//!
//! Two spaces of ARNs are answered before that question is even asked — the two IDENTITY
//! spaces of an app instance ([`identity_decision`]). A call ADDRESSED BY the ARN of an
//! `AppInstanceUser` ([`unresolved_user_arn_refusal`]) or of an `AppInstanceBot`
//! ([`unresolved_bot_decision`]) this store holds no such identity under is not told whether
//! that identity is there, so it earns the permanent refusal whichever way the ARN came to
//! resolve to nothing. See [`identity_decision`] for the rule and for what it does NOT cover
//! — an identity ARN carried as a MEMBER of a request addressed to another resource among
//! it, which still earns the absence the classifier decides.
//!
//! Which SHAPE carries each class is therefore the reporting handler's to pick, out of the
//! shapes its own model declares, which is why [`classify_unresolved_arn`] answers in a
//! vocabulary of CAUSES ([`UnresolvedClass`]) and not in any one operation's error enum. Two
//! entry points carry that verdict to a handler, and which one a handler reads follows from
//! the shapes its own model declares:
//!
//! * [`unresolved_arn_refusal`] — and [`unresolved_refusal`], the same answer for a handler
//!   that has ALREADY read [`super::UnresolvedArn`] off the store — answers in the two-shape
//!   [`UnresolvedRefusal`], whose absence arm is the modelled `BadRequestException` every
//!   operation resolved through this rule declares. Every handler addressed by an
//!   `AppInstance`'s ARN reads one of those two, because the one absence shape its model
//!   declares is the one that refusal already names; so does every handler resolving an
//!   identity ARN it merely CARRIES.
//! * [`unresolved_user_arn_refusal`] — and [`unresolved_user_refusal`], the same answer for a
//!   handler that has already read the class off the store — answers in that same two-shape
//!   enum for the handlers addressed BY an `AppInstanceUserArn`, which agree on the one
//!   absence shape their models declare and so need no shape left open.
//! * [`unresolved_bot_decision`] answers in [`UnresolvedDecision`] — the class, the `Code`
//!   and the sentence, with no shape chosen yet — and is what each of the three handlers
//!   addressed BY an `AppInstanceBotArn` reads, because those three do NOT agree on the
//!   absence shape they declare: `DescribeAppInstanceBot`'s model is the only one in this
//!   service declaring a 404 shape, so the absences it is left to report — the ARNs that
//!   space's override does not answer, which name no bot — go through the modelled
//!   `NotFoundException`, while `UpdateAppInstanceBot` and `DeleteAppInstanceBot` convert the
//!   same verdict into [`UnresolvedRefusal`] and report it through the 400 shape. A handler
//!   whose model declares a more specific shape for one of the two classes reads a decision
//!   rather than a refusal for exactly that reason; the class, the code and the sentence are
//!   this one rule's either way.
//!
//! Not every operation reports absence at all, so not every operation resolves an ARN
//! through this rule. `DescribeAppInstanceAdmin` is addressed by a PAIR of ARNs naming a
//! promotion rather than by the ARN of a resource of this store, and holding no promotion for
//! that pair means the caller administers nothing here, so that read answers the permanent
//! refusal and has no absence arm to decide.
//!
//! Reads only: whichever way it answers, nothing is written.

use super::{
    ComAmazonawsChimesdkidentityChimeidentityserviceState, IdentityKind, UnresolvedArn,
    FORBIDDEN_REQUEST_MESSAGE,
};

/// The `Code` a report of an ARN this service holds no resource under carries, whichever
/// absence shape the serving operation's model declares it through — the modelled
/// `NotFoundException` (HTTP 404) where it declares one, else the modelled
/// `BadRequestException` (HTTP 400).
pub const NOT_FOUND_CODE: &str = "NotFound";

/// The `Code` of the modelled permanent refusal (`ForbiddenException`).
pub const FORBIDDEN_CODE: &str = "Forbidden";

/// Which resource of this service an unresolvable ARN was addressed AS, which is what the
/// sentence an absent resource earns names.
///
/// The three kinds a call is addressed BY: an `AppInstanceArn`, or the ARN of one of the
/// `AppInstanceUser`s or `AppInstanceBot`s it owns ([`IdentityKind`], which a handler that
/// has already resolved the kind converts straight into). An endpoint has no kind of its own
/// here because it is not addressed by an ARN — every call on one names its owning user's
/// ARN plus an `EndpointId` — so such a call resolves the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressedResource {
    /// The `AppInstance` an `AppInstanceArn` names, or whose children a call lists.
    AppInstance,
    /// The `AppInstanceUser` an `AppInstanceUserArn` names.
    AppInstanceUser,
    /// The `AppInstanceBot` an `AppInstanceBotArn` names.
    AppInstanceBot,
}

impl From<IdentityKind> for AddressedResource {
    /// The kind an identity ARN resolves to, as the resource this rule is asked about: a
    /// handler that has already read the kind off the ARN hands it straight over rather
    /// than naming the variant again.
    fn from(kind: IdentityKind) -> Self {
        match kind {
            IdentityKind::AppInstanceUser => Self::AppInstanceUser,
            IdentityKind::AppInstanceBot => Self::AppInstanceBot,
        }
    }
}

impl AddressedResource {
    /// The resource's name as the model spells its shape, which is how the refusal's
    /// sentence names it — for an identity, the one [`IdentityKind`] already states.
    fn shape_name(self) -> &'static str {
        match self {
            Self::AppInstance => "AppInstance",
            Self::AppInstanceUser => IdentityKind::AppInstanceUser.resource_name(),
            Self::AppInstanceBot => IdentityKind::AppInstanceBot.resource_name(),
        }
    }
}

/// Which of the two client-error shapes the operations resolved through this rule declare
/// the refusal belongs to, with the `Code` and `Message` it carries.
///
/// The CLASS rather than an error value: the handler that serves the call wraps this in the
/// matching variant of its own generated error enum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnresolvedRefusal {
    /// The modelled `BadRequestException` (HTTP 400).
    BadRequest {
        /// The refusal's `Code` member, which is what a client branches on.
        code: &'static str,
        /// The refusal's `Message` member.
        message: String,
    },
    /// The modelled `ForbiddenException` (HTTP 403).
    Forbidden {
        /// The refusal's `Code` member.
        code: &'static str,
        /// The refusal's `Message` member.
        message: String,
    },
}

impl From<UnresolvedDecision> for UnresolvedRefusal {
    /// The one decision, reported in the enum the operations that declare no 404 shape answer
    /// with: for those, the absence is the modelled `BadRequestException`. Only the class
    /// picks the variant: the `Code` and the sentence are the decision's, carried through
    /// unchanged.
    fn from(decision: UnresolvedDecision) -> Self {
        let UnresolvedDecision {
            class,
            code,
            message,
        } = decision;
        match class {
            UnresolvedClass::Absence => Self::BadRequest { code, message },
            UnresolvedClass::Forbidden => Self::Forbidden { code, message },
        }
    }
}

/// Which error class an ARN this service holds no live resource under earns, named apart
/// from any one caller's enum.
///
/// The classifier below answers in this vocabulary rather than in any reporting enum, so
/// that the class/code decision is made once however the caller reports it — the CAUSE, with
/// the shape left to the operation that serves the call, which picks the one its own model
/// declares for that class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnresolvedClass {
    /// Nothing this service holds ever carried the ARN: an ABSENCE, reported through the most
    /// specific absence shape the serving operation's model declares — the modelled
    /// `NotFoundException` (HTTP 404) where it declares one, else the modelled
    /// `BadRequestException` (HTTP 400).
    Absence,
    /// The modelled `ForbiddenException` (HTTP 403).
    Forbidden,
}

/// The whole verdict for one unresolvable ARN: the error class, the `Code` a client branches
/// on, and the sentence the refusal carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnresolvedDecision {
    /// Which client-error shape the refusal belongs to.
    pub class: UnresolvedClass,
    /// The refusal's `Code` member.
    pub code: &'static str,
    /// The refusal's `Message` member.
    pub message: String,
}

/// The one permanent refusal this service answers with: the class, the `Code` a client
/// branches on, and the one fixed sentence it carries — which names nothing of the request
/// and nothing of this store, so it discloses neither the resource nor the reason.
#[must_use]
fn forbidden_decision() -> UnresolvedDecision {
    UnresolvedDecision {
        class: UnresolvedClass::Forbidden,
        code: FORBIDDEN_CODE,
        message: FORBIDDEN_REQUEST_MESSAGE.to_string(),
    }
}

/// THE statement of the rule: which class and which `Code` an ARN this service holds no live
/// resource under earns, for each reason it can hold none.
///
/// Every caller of this rule reads the class and the code from here and only wraps them in
/// its own reporting enum, so a tagging call, a describe/update/delete and the record a
/// SIBLING of this family serves off one of this service's ARNs cannot answer the same
/// unresolvable ARN with different `Code`s. There are three groups of them:
///
/// * the operations addressed by an ARN of their own ([`unresolved_refusal`]);
/// * the family's three generic tagging routes
///   ([`super::tagging_arn::tagging_arn_refusal`]);
/// * the PUBLICATION of the same verdict in the family's shared tag directory, which this
///   service makes in each of the three directions that directory's owner-side protocol has
///   (see [`super::tagging_arn`]'s header): as it is MOUNTED and from every CREATE it states,
///   per resource KIND, the refusal an ARN of that kind naming none of the resources it holds
///   earns ([`super::tagging_arn::absent_resource_refusal`]), and every DELETE withdraws the
///   one ARN it has just stopped holding ([`super::tagging_arn::withdrawal_for`]).
///
/// The one part that differs between callers is the sentence an ABSENT resource earns, so it
/// is the parameter: the operations addressed by an ARN name the resource the ARN was
/// addressed as, while a tagging call — which this service serves for every family member's
/// resource, so the kind is not its to name — says only that the resource does not exist.
/// It is a closure because the deleted-`AppInstance` arm serves the service's one forbidden
/// sentence and never asks for it.
#[must_use]
pub fn classify_unresolved_arn(
    unresolved: UnresolvedArn,
    absent_resource_sentence: impl FnOnce() -> String,
) -> UnresolvedDecision {
    match unresolved {
        // The `AppInstance` this ARN belongs to has been deleted — its own ARN, or the ARN
        // of a resource the delete cascaded away with it — so the instance that would have
        // served the call is gone and the call is one this caller may no longer make: the
        // modelled permanent refusal.
        UnresolvedArn::DeletedAppInstance => forbidden_decision(),
        // Nothing this service holds ever carried the ARN, so the answer is an ABSENCE,
        // carrying the `NotFound` code; the serving operation reports it through the most
        // specific absence shape its own model declares.
        UnresolvedArn::NeverExisted => UnresolvedDecision {
            class: UnresolvedClass::Absence,
            code: NOT_FOUND_CODE,
            message: absent_resource_sentence(),
        },
    }
}

/// The sentence a refusal of an ARN this service holds no resource under carries, for the
/// callers that are addressed BY that ARN and so name the resource it was addressed as.
fn absent_resource_message(addressed: AddressedResource, arn: &str) -> String {
    format!("{} {arn} does not exist", addressed.shape_name())
}

/// How a call addressed by `arn`, which `store` holds no live resource under, is refused, for
/// an operation whose model declares no 404 shape — so its absence class is the modelled
/// `BadRequestException`.
///
/// `store` is this service's own state, already locked by the caller; the verdict is read
/// under that guard, so it belongs to the same snapshot as the lookup that found nothing.
#[must_use]
pub fn unresolved_arn_refusal(
    store: &ComAmazonawsChimesdkidentityChimeidentityserviceState,
    addressed: AddressedResource,
    arn: &str,
) -> UnresolvedRefusal {
    unresolved_arn_decision(store, addressed, arn).into()
}

/// The rule's whole verdict for `arn`, which `store` holds no live resource under: the CAUSE
/// class, the `Code` and the sentence, with no shape chosen yet.
///
/// Module-internal: it is the step the two entry points a handler reads are built from —
/// [`unresolved_arn_refusal`] converts it into the two-shape [`UnresolvedRefusal`], and
/// [`unresolved_bot_decision`] hands it on as the verdict for the ARNs the bot space's
/// override does not answer. No handler reads it directly, because the bot space is the only
/// one whose handlers disagree on the absence shape they declare and that space has its own
/// entry point; a handler that needs the verdict for another space reads it through one of
/// those two, or this function is published to it then.
///
/// `store` is this service's own state, already locked by the caller; the verdict is read
/// under that guard, so it belongs to the same snapshot as the lookup that found nothing.
#[must_use]
fn unresolved_arn_decision(
    store: &ComAmazonawsChimesdkidentityChimeidentityserviceState,
    addressed: AddressedResource,
    arn: &str,
) -> UnresolvedDecision {
    classify_unresolved_arn(store.unresolved_arn(arn), || {
        absent_resource_message(addressed, arn)
    })
}

/// The verdict for a call ADDRESSED BY `identity_arn`, an ARN spelled in the space of the
/// identity `kind` — the resources of this service whose own operations never say whether
/// one is there.
///
/// A request whose addressed resource is an identity of an app instance that this store
/// holds no such identity under is one the caller is not allowed to make: it is answered
/// with the modelled permanent refusal ([`forbidden_decision`] — HTTP 403, naming no ARN
/// and no reason), whether nothing was ever minted under that ARN, one was minted and
/// deleted, or the app instance it hangs off is gone. So the answer is the same for every
/// ARN of that space and a caller learns nothing from it about which identities exist, while
/// the identities of an app instance it may read are still listed through the operations
/// addressed by the INSTANCE.
///
/// It covers the addressed kind's own SPACE and nothing beyond it
/// ([`super::addresses_identity_space`]): an ARN handed to one of these operations that
/// names no identity of that kind at all — an app instance's own ARN, the other kind's,
/// another member's or another service's resource — withholds nothing about that kind, so it
/// stays the ABSENCE the shared rule above decides, reported through the most specific
/// absence shape the serving operation declares. Nor does it reach an operation that merely
/// CARRIES an identity ARN as a member of a request addressed to another resource (the
/// identity `CreateAppInstanceAdmin` promotes under an app instance it is addressed by): the
/// refusal is about the resource the request addresses.
#[must_use]
fn identity_decision(
    unresolved: UnresolvedArn,
    kind: IdentityKind,
    identity_arn: &str,
) -> UnresolvedDecision {
    if super::addresses_identity_space(kind, identity_arn) {
        return forbidden_decision();
    }
    classify_unresolved_arn(unresolved, || {
        absent_resource_message(kind.into(), identity_arn)
    })
}

/// The verdict for a call ADDRESSED BY `bot_arn`, the ARN of an `AppInstanceBot`
/// ([`identity_decision`] for that kind).
///
/// `store` is this service's own state, already locked by the caller; the verdict is read
/// under that guard, so it belongs to the same snapshot as the lookup that found nothing.
#[must_use]
pub fn unresolved_bot_decision(
    store: &ComAmazonawsChimesdkidentityChimeidentityserviceState,
    bot_arn: &str,
) -> UnresolvedDecision {
    identity_decision(
        store.unresolved_arn(bot_arn),
        IdentityKind::AppInstanceBot,
        bot_arn,
    )
}

/// How a call ADDRESSED BY `user_arn`, the ARN of an `AppInstanceUser` this `store` holds no
/// live user under, is refused ([`identity_decision`] for that kind), in the two-shape
/// [`UnresolvedRefusal`] every handler addressed by a user's ARN reports through.
///
/// `store` is this service's own state, already locked by the caller; the verdict is read
/// under that guard, so it belongs to the same snapshot as the lookup that found nothing.
#[must_use]
pub fn unresolved_user_arn_refusal(
    store: &ComAmazonawsChimesdkidentityChimeidentityserviceState,
    user_arn: &str,
) -> UnresolvedRefusal {
    unresolved_user_refusal(store.unresolved_arn(user_arn), user_arn)
}

/// The same answer for a handler that has ALREADY read [`UnresolvedArn`] off the store —
/// one that decides the refusal before it borrows the store for writing.
#[must_use]
pub fn unresolved_user_refusal(unresolved: UnresolvedArn, user_arn: &str) -> UnresolvedRefusal {
    identity_decision(unresolved, IdentityKind::AppInstanceUser, user_arn).into()
}

/// The same rule for a caller that has ALREADY read [`UnresolvedArn`] from the store —
/// a handler that decides the refusal before it borrows the store for writing.
///
/// Reports [`classify_unresolved_arn`]'s one verdict in this module's enum; it states no
/// class, code or sentence of its own beyond the absent-resource sentence that names the
/// addressed resource.
#[must_use]
pub fn unresolved_refusal(
    unresolved: UnresolvedArn,
    addressed: AddressedResource,
    arn: &str,
) -> UnresolvedRefusal {
    classify_unresolved_arn(unresolved, || absent_resource_message(addressed, arn)).into()
}

#[cfg(test)]
mod tests {
    //! The one verdict the entry points of this module hand a handler.
    //!
    //! The RULE pinned here: whichever entry point a handler reads — the two-shape
    //! [`UnresolvedRefusal`] for the handlers whose model declares one absence shape, the
    //! [`UnresolvedDecision`] for the bot-addressed handlers, which do not agree on theirs,
    //! and the user-addressed handlers' own refusal — the CLASS, the `Code` and the sentence
    //! are the one rule's for that ARN, and the entry point adds only the shape (or leaves it
    //! unchosen) and the identity spaces' permanent-refusal override.
    //!
    //! The rows span what the rule generalises over: WHY the ARN resolves to no live resource
    //! (nothing here ever carried it, or the `AppInstance` it hangs off has been deleted),
    //! which SPACE the ARN is spelled in (an app instance's own ARN, its user space, its bot
    //! space with an id and with none, a path running deeper, a sibling service's child of the
    //! same instance, another AWS service's resource) and which resource the caller addressed
    //! it AS.

    use std::collections::BTreeMap;
    use std::time::SystemTime;

    use super::*;
    use crate::state::AppInstanceRecord;

    /// The `AppInstance` whose children a row names when nothing here ever carried the ARN.
    const LIVE_INSTANCE: &str =
        "arn:aws:chime:us-east-1:000000000000:app-instance/11111111-1111-1111-1111-111111111111";

    /// The `AppInstance` this store has DELETED, whose own ARN and whose children earn the
    /// permanent refusal.
    const DELETED_INSTANCE: &str =
        "arn:aws:chime:us-east-1:000000000000:app-instance/22222222-2222-2222-2222-222222222222";

    /// A bare `AppInstance` record, enough for a store to have held the ARN and then deleted
    /// it: this rule reads nothing off the instance but whether it is gone.
    fn app_instance_record(arn: &str) -> AppInstanceRecord {
        AppInstanceRecord {
            arn: arn.to_string(),
            name: "pinned".to_string(),
            metadata: None,
            created_timestamp: SystemTime::UNIX_EPOCH,
            last_updated_timestamp: None,
            users: BTreeMap::new(),
            bots: BTreeMap::new(),
            retention_settings: None,
            retention_deletion_initiated_at: None,
        }
    }

    /// A store holding one live `AppInstance` and remembering one it deleted, so a row can
    /// name an ARN of either reason.
    fn store() -> ComAmazonawsChimesdkidentityChimeidentityserviceState {
        let mut store = ComAmazonawsChimesdkidentityChimeidentityserviceState::default();
        store.app_instances.insert(
            DELETED_INSTANCE.to_string(),
            app_instance_record(DELETED_INSTANCE),
        );
        assert!(
            store.remove_app_instance(DELETED_INSTANCE).is_some(),
            "the store has to have deleted the instance whose ARNs the deleted rows name"
        );
        store.app_instances.insert(
            LIVE_INSTANCE.to_string(),
            app_instance_record(LIVE_INSTANCE),
        );
        store
    }

    /// One row: an ARN this store holds no live resource under, the resource the caller
    /// addressed it as, and the class and sentence the rule owes it.
    struct Row {
        case: &'static str,
        arn: String,
        addressed: AddressedResource,
        /// How the refusal's sentence names the addressed resource, spelled as the model
        /// spells the shape (`smithy_query(query="digest")`: `AppInstance`,
        /// `AppInstanceUser`, `AppInstanceBot`) rather than read back off the code under test.
        shape_name: &'static str,
        class: UnresolvedClass,
    }

    /// The decision the rule owes a row, built from the row's own expectation.
    fn expected_decision(
        shape_name: &str,
        arn: &str,
        class: UnresolvedClass,
    ) -> UnresolvedDecision {
        match class {
            UnresolvedClass::Absence => UnresolvedDecision {
                class: UnresolvedClass::Absence,
                code: NOT_FOUND_CODE,
                message: format!("{shape_name} {arn} does not exist"),
            },
            UnresolvedClass::Forbidden => UnresolvedDecision {
                class: UnresolvedClass::Forbidden,
                code: FORBIDDEN_CODE,
                message: FORBIDDEN_REQUEST_MESSAGE.to_string(),
            },
        }
    }

    /// RULE: every entry point this module hands a handler answers one ARN with one verdict —
    /// the same class, `Code` and sentence — the two-shape refusal choosing the 400 absence
    /// shape its readers declare, and the bot entry point leaving the shape to its reader
    /// while answering the whole bot SPACE with the permanent refusal.
    #[test]
    fn every_entry_point_hands_a_handler_the_one_unresolved_arn_verdict() {
        let store = store();
        let rows = [
            Row {
                case: "an AppInstanceUser the live instance never minted",
                arn: format!("{LIVE_INSTANCE}/user/never-minted"),
                addressed: AddressedResource::AppInstanceUser,
                shape_name: "AppInstanceUser",
                class: UnresolvedClass::Absence,
            },
            Row {
                case: "an AppInstanceBot the live instance never minted",
                arn: format!("{LIVE_INSTANCE}/bot/never-minted"),
                addressed: AddressedResource::AppInstanceBot,
                shape_name: "AppInstanceBot",
                class: UnresolvedClass::Absence,
            },
            Row {
                case: "the bot segment with no id at all",
                arn: format!("{LIVE_INSTANCE}/bot"),
                addressed: AddressedResource::AppInstanceBot,
                shape_name: "AppInstanceBot",
                class: UnresolvedClass::Absence,
            },
            Row {
                case: "an AppInstance that never existed",
                arn: format!("{LIVE_INSTANCE}-never-existed"),
                addressed: AddressedResource::AppInstance,
                shape_name: "AppInstance",
                class: UnresolvedClass::Absence,
            },
            Row {
                case: "a sibling service's child of the live instance",
                arn: format!("{LIVE_INSTANCE}/channel/general"),
                addressed: AddressedResource::AppInstance,
                shape_name: "AppInstance",
                class: UnresolvedClass::Absence,
            },
            Row {
                case: "another AWS service's resource entirely",
                arn: "arn:aws:s3:us-west-2:123456789012:not-an-app-instance".to_string(),
                addressed: AddressedResource::AppInstanceUser,
                shape_name: "AppInstanceUser",
                class: UnresolvedClass::Absence,
            },
            Row {
                case: "the deleted AppInstance's own ARN",
                arn: DELETED_INSTANCE.to_string(),
                addressed: AddressedResource::AppInstance,
                shape_name: "AppInstance",
                class: UnresolvedClass::Forbidden,
            },
            Row {
                case: "an AppInstanceUser the delete cascaded away",
                arn: format!("{DELETED_INSTANCE}/user/cascaded"),
                addressed: AddressedResource::AppInstanceUser,
                shape_name: "AppInstanceUser",
                class: UnresolvedClass::Forbidden,
            },
            Row {
                case: "an AppInstanceBot the delete cascaded away",
                arn: format!("{DELETED_INSTANCE}/bot/cascaded"),
                addressed: AddressedResource::AppInstanceBot,
                shape_name: "AppInstanceBot",
                class: UnresolvedClass::Forbidden,
            },
            Row {
                case: "a path running deeper than a bot of the deleted AppInstance",
                arn: format!("{DELETED_INSTANCE}/bot/cascaded/child"),
                addressed: AddressedResource::AppInstanceBot,
                shape_name: "AppInstanceBot",
                class: UnresolvedClass::Forbidden,
            },
        ];

        for row in &rows {
            let Row {
                case,
                arn,
                addressed,
                shape_name,
                class,
            } = row;
            let owed = expected_decision(shape_name, arn, *class);

            // The entry point the handlers that declare ONE absence shape read: the same
            // verdict, with the 400 shape chosen for an absence.
            let expected_refusal = match class {
                UnresolvedClass::Absence => UnresolvedRefusal::BadRequest {
                    code: owed.code,
                    message: owed.message.clone(),
                },
                UnresolvedClass::Forbidden => UnresolvedRefusal::Forbidden {
                    code: owed.code,
                    message: owed.message.clone(),
                },
            };
            let refusal = unresolved_arn_refusal(&store, *addressed, arn);
            assert_eq!(
                refusal, expected_refusal,
                "case {case:?}: expected the two-shape refusal {expected_refusal:?} for \
                 {arn:?}, got {refusal:?}"
            );

            // The same answer for a handler that has already read the store's verdict before
            // borrowing it to write.
            let already_read = unresolved_refusal(store.unresolved_arn(arn), *addressed, arn);
            assert_eq!(
                already_read, expected_refusal,
                "case {case:?}: expected the already-read path to answer {expected_refusal:?} \
                 for {arn:?}, got {already_read:?}"
            );

            // The entry point the three bot-addressed handlers read, which leaves the shape to
            // its reader: the permanent refusal for every ARN spelled in a bot's space,
            // whatever is or was there, and the shared verdict for an ARN naming no bot.
            let in_bot_space = crate::state::addresses_app_instance_bot(arn);
            let expected_bot = if in_bot_space {
                expected_decision(shape_name, arn, UnresolvedClass::Forbidden)
            } else {
                expected_decision("AppInstanceBot", arn, *class)
            };
            let bot = unresolved_bot_decision(&store, arn);
            assert_eq!(
                bot, expected_bot,
                "case {case:?}: expected the bot entry point to answer {expected_bot:?} for \
                 {arn:?}, got {bot:?}"
            );

            // And outside that space the two entry points are one rule: the decision the bot
            // handlers read carries the class, the code and the sentence the refusal the other
            // handlers read carries.
            if !in_bot_space {
                let as_refusal = UnresolvedRefusal::from(bot);
                let shared =
                    unresolved_arn_refusal(&store, AddressedResource::AppInstanceBot, arn);
                assert_eq!(
                    as_refusal, shared,
                    "case {case:?}: expected both entry points to carry one verdict for \
                     {arn:?}, got {as_refusal:?} and {shared:?}"
                );
            }

            // The entry point the handlers addressed BY a user's ARN read, which is the same
            // rule for the OTHER identity space: the permanent refusal for every ARN spelled
            // in a user's space, whatever is or was there, and the shared verdict, naming the
            // addressed `AppInstanceUser`, for an ARN naming no user.
            let in_user_space = crate::state::addresses_app_instance_user(arn);
            let expected_user = UnresolvedRefusal::from(if in_user_space {
                expected_decision(shape_name, arn, UnresolvedClass::Forbidden)
            } else {
                expected_decision("AppInstanceUser", arn, *class)
            });
            let user = unresolved_user_arn_refusal(&store, arn);
            assert_eq!(
                user, expected_user,
                "case {case:?}: expected the user entry point to answer {expected_user:?} for \
                 {arn:?}, got {user:?}"
            );
            let already_read_user = unresolved_user_refusal(store.unresolved_arn(arn), arn);
            assert_eq!(
                already_read_user, expected_user,
                "case {case:?}: expected the already-read user path to answer \
                 {expected_user:?} for {arn:?}, got {already_read_user:?}"
            );
        }
    }
}
