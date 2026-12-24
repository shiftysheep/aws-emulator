// SPDX-License-Identifier: CC0-1.0

//! The sentence this service answers a parameter it will not take with.
//!
//! Every operation of this service declares `InvalidParameterException` ("the operation
//! failed because a parameter you specified isn't valid") and none declares the synthetic
//! constraint error, so a value outside a declared value set is refused as that error — and
//! the SENTENCE it carries is Resource Access Manager's own: the value as the request
//! supplied it, followed by fixed text naming what the service takes there. A clause stating
//! a member path and the shape's whole value set is a rendering of the model, not of this
//! service.
//!
//! One function per value SET rather than per member, because the sentence belongs to the
//! set: every member of this service that targets `ResourceOwner` is answered the owner
//! sentence, wherever in the API it appears. The fixed half is written out as the service
//! words it, which is not always the shape's whole value set — the association-status
//! sentence names the statuses a caller can filter associations by, a subset of the eight
//! `ResourceShareAssociationStatus` declares — so it is stated here rather than rendered
//! from the catalogue.
//!
//! The name a managed permission may carry is the same story for the three requirements
//! declared on it rather than for a value set: its spelling, its length and its presence each
//! have a sentence, none of which reports the expression or the bound behind the rule the way
//! a constraint clause does.
//!
//! Last, a parameter can be one the service will not take BESIDE another: a read told which
//! resource shares it is about does not also filter them by status
//! ([`share_arns_with_status_rejection`]), and the sentence names the two members rather than
//! either value.
//!
//! The echoed value is shortened like every other value this service echoes back
//! ([`super::truncate`]).

/// The message a refusal of an association status outside the set carries.
///
/// `ResourceShareAssociationStatus`
/// (`smithy_query(query="shape",shape="ResourceShareAssociationStatus")`) declares eight
/// values; the sentence names the five a caller filters associations by.
pub fn invalid_association_status_message(value: &str) -> String {
    format!(
        "{} is not a valid association status. Valid values are ASSOCIATING, ASSOCIATED, \
         DISASSOCIATING, DISASSOCIATED, and FAILED.",
        super::truncate(value)
    )
}

/// The message a refusal of a resource owner outside the set carries.
///
/// The fixed half names the two values `ResourceOwner` declares
/// ([`super::RESOURCE_OWNER_SELF`], [`super::RESOURCE_OWNER_OTHER_ACCOUNTS`]), which is what
/// the caller has to choose between.
pub fn invalid_resource_owner_message(value: &str) -> String {
    format!(
        "{} is not a valid resource owner. Specify either {} or {} and try again.",
        super::truncate(value),
        super::RESOURCE_OWNER_SELF,
        super::RESOURCE_OWNER_OTHER_ACCOUNTS
    )
}

/// The message a refusal of a resource region scope outside the set carries.
///
/// `ResourceRegionScopeFilter` declares `ALL`, `GLOBAL` and `REGIONAL`; the sentence names
/// none of them and asks for a valid one.
pub fn invalid_resource_region_scope_message(value: &str) -> String {
    format!(
        "{} is not a valid resource region scope value. Specify a valid value and try again.",
        super::truncate(value)
    )
}

/// The message a refusal of a permission feature set outside the set carries.
///
/// The fixed half names the three values `PermissionFeatureSet` declares, in the order the
/// service states them.
pub fn invalid_permission_feature_set_message(value: &str) -> String {
    format!(
        "{} is not a valid feature set. Valid values are STANDARD, PROMOTING_TO_STANDARD, and \
         CREATED_FROM_POLICY.",
        super::truncate(value)
    )
}

/// The message a refusal of a resource share status outside the set carries.
///
/// `ResourceShareStatus` (`smithy_query(query="shape",shape="ResourceShareStatus")`) declares
/// `PENDING`, `ACTIVE`, `FAILED`, `DELETING` and `DELETED`; the sentence names none of them
/// and asks for a valid one.
pub fn invalid_resource_share_status_message(value: &str) -> String {
    format!(
        "{} is not a valid resource share status. Specify a valid value and try again.",
        super::truncate(value)
    )
}

/// The message a refusal of a managed permission's name carries when the name is longer than
/// the service takes.
///
/// `max` is the declared maximum of `PermissionName`, the only value the sentence carries
/// from outside it; the name itself is not reported.
pub fn permission_name_too_long_message(max: i64) -> String {
    format!(
        "The permission name is too long. Enter a name that is less than {max} characters and \
         try again."
    )
}

/// The message a refusal of a name carries when the request carried the member but left it
/// empty.
///
/// The member is named in the service's own prose casing rather than as the wire spells it,
/// which is how this service names a parameter in a sentence
/// ([`share_arns_with_status_rejection`] does the same).
pub const EMPTY_NAME_MESSAGE: &str = "Name cannot be empty. Specify a value for Name and try again.";

/// The member a read is told which resource shares it is about in, named in the prose casing
/// a refusal of this service states a parameter in (`resourceShareArns` on the wire).
pub const SHARE_ARNS_PARAMETER: &str = "ResourceShareArns";

/// Why a read may not be told both which resource shares it is about and which status to
/// filter them by, or `None` when it names at most one of the two.
///
/// A read of this service takes the shares it is about OR a status to filter by, never both:
/// the shares named are the answer to "which", so a status filter has nothing left to narrow.
/// `status_parameter` is the status member of THAT read, in the prose casing a refusal names a
/// parameter in — `AssociationStatus` for a read of associations, `ResourceShareStatus` for a
/// read of shares — and nothing of either value reaches the sentence.
pub fn share_arns_with_status_rejection(
    status_parameter: &str,
    share_arns: &[String],
    status: Option<&str>,
) -> Option<String> {
    (!share_arns.is_empty() && status.is_some()).then(|| {
        format!(
            "You cannot use {SHARE_ARNS_PARAMETER} and {status_parameter} in one request. \
             Specify one parameter and try again."
        )
    })
}

/// The status member of a read of resource share ASSOCIATIONS, in that prose casing
/// (`associationStatus` on the wire).
pub const ASSOCIATION_STATUS_PARAMETER: &str = "AssociationStatus";

/// The status member of a read of resource SHARES, in that prose casing
/// (`resourceShareStatus` on the wire).
pub const SHARE_STATUS_PARAMETER: &str = "ResourceShareStatus";

/// The message a refusal of a managed permission's name carries when the name is spelled
/// with something the service does not take there.
///
/// `CreatePermission$name` targets `PermissionName`, whose declared pattern admits word
/// characters, periods and dashes. The sentence states that rule in words and interpolates
/// NOTHING: it reports neither the name it refused nor the expression behind the rule.
pub const INVALID_PERMISSION_NAME_MESSAGE: &str =
    "Permission name can contain only alphabetic characters, numbers, periods, and dashes.";
