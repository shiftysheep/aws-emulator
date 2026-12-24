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
//! One space of ARNs is answered before that question is even asked: a call ADDRESSED BY the
//! ARN of an `AppInstanceBot` this store holds no bot under ([`unresolved_bot_decision`]) is
//! not told whether a bot is there, so it earns the permanent refusal whichever way the ARN
//! came to resolve to nothing. See that function for the rule and for what it does NOT cover.
//!
//! Which SHAPE carries each class is therefore the reporting handler's to pick, out of the
//! shapes its own model declares, which is why [`classify_unresolved_arn`] answers in a
//! vocabulary of CAUSES ([`UnresolvedClass`]) and not in any one operation's error enum: the
//! operations that REPORT an absence read the two-shape [`UnresolvedRefusal`], whose absence
//! arm is the modelled `BadRequestException` every one of them declares, and a handler whose
//! model declares a more specific absence shape may read the decision itself
//! ([`unresolved_arn_decision`]) and report that class through its own shape.
//!
//! Not every operation reports absence at all, so not every operation resolves an ARN
//! through this rule. `DescribeAppInstanceAdmin` is addressed by a PAIR of ARNs naming a
//! promotion rather than by the ARN of a resource of this store, and holding no promotion for
//! that pair means the caller administers nothing here, so that read answers the permanent
//! refusal and has no absence arm to decide. `DescribeAppInstanceBot` is the one caller of
//! [`unresolved_arn_decision`] that reads the decision rather than [`UnresolvedRefusal`]: its
//! own model is the only one in this service declaring a 404 shape, so the absences it is left
//! to report — the ARNs [`unresolved_bot_decision`] does not answer, which name no bot — go
//! through that shape, while the class, the code and the sentence are this one rule's like
//! every other caller's.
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
/// Every caller of this rule — the operations addressed by an ARN of their own
/// ([`unresolved_refusal`]) and the three generic tagging routes
/// ([`super::tagging_arn::tagging_arn_refusal`], which also PUBLISHES it on a delete) —
/// reads the class and the code from here and only wraps them in its own reporting enum, so
/// a tagging call and a describe/update/delete cannot answer the same unresolvable ARN with
/// different `Code`s.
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
/// This is the entry point for a handler whose OWN model declares a more specific shape for
/// one of the two classes than the two-shape [`UnresolvedRefusal`] names, so that it reports
/// that class through its own shape while reading the class, the code and the sentence from
/// the same one rule as every other caller.
///
/// `store` is this service's own state, already locked by the caller; the verdict is read
/// under that guard, so it belongs to the same snapshot as the lookup that found nothing.
#[must_use]
pub fn unresolved_arn_decision(
    store: &ComAmazonawsChimesdkidentityChimeidentityserviceState,
    addressed: AddressedResource,
    arn: &str,
) -> UnresolvedDecision {
    classify_unresolved_arn(store.unresolved_arn(arn), || {
        absent_resource_message(addressed, arn)
    })
}

/// The verdict for a call ADDRESSED BY `bot_arn`, the ARN of an `AppInstanceBot` — the one
/// resource of this service whose own operations do not report whether it is there.
///
/// A request whose addressed resource is a bot of an app instance that this store holds no
/// bot under is one the caller is not allowed to make: it is answered with the modelled
/// permanent refusal ([`forbidden_decision`] — HTTP 403, naming no ARN and no reason),
/// whether no bot was ever minted under that ARN, one was minted and deleted, or the app
/// instance it hangs off is gone. So the answer is the same for every ARN of that space and a
/// caller learns nothing from it about which bots exist, while the bots of an app instance it
/// may read are still listed and described through the operations addressed by the INSTANCE.
///
/// It covers the bot's SPACE and nothing beyond it ([`super::addresses_app_instance_bot`]):
/// an ARN handed to one of these operations that names no bot at all — an app instance's own
/// ARN, an `AppInstanceUser`, another member's or another service's resource — withholds
/// nothing about any bot, so it stays the ABSENCE the shared rule above decides, reported
/// through the most specific absence shape the serving operation declares. Nor does it reach
/// an operation that merely CARRIES a bot ARN as a member of a request addressed to another
/// resource (the identity `CreateAppInstanceAdmin` promotes under an app instance it is
/// addressed by): the refusal is about the resource the request addresses.
///
/// `store` is this service's own state, already locked by the caller; the verdict is read
/// under that guard, so it belongs to the same snapshot as the lookup that found nothing.
#[must_use]
pub fn unresolved_bot_decision(
    store: &ComAmazonawsChimesdkidentityChimeidentityserviceState,
    bot_arn: &str,
) -> UnresolvedDecision {
    if super::addresses_app_instance_bot(bot_arn) {
        return forbidden_decision();
    }
    unresolved_arn_decision(store, AddressedResource::AppInstanceBot, bot_arn)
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
