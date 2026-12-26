// SPDX-License-Identifier: CC0-1.0

//! A wafv2 resource ARN: what each of its segments says about the resource it names, and
//! whether a request can use a reference it carries at all.
//!
//! An ARN names a resource completely — the account that owns it, the region whose
//! endpoint serves it, the namespace its `Scope` names, its kind, its name and its id —
//! and [`crate::state::resource_arn`] is what mints every one of those segments. These
//! readers are the other direction: they take a value a REQUEST carried and say what it
//! names, so an operation handed an ARN can judge it before it resolves anything (see
//! `crate::ops::get_web_acl`).
//!
//! One of those readings is a judgement in its own right: a reference naming a namespace
//! other than the one the request addresses is one the request cannot use
//! ([`reference_of_another_namespace`]).
//!
//! Each reader answers `None` for a value that is no wafv2 resource ARN at all, so a
//! caller that needs to tell "not an ARN" from "an ARN of the wrong X" asks
//! [`is_wafv2_resource_arn`] first.
//!
//! The `judge_*` functions at the end are that first reading stated as the refusal WAF
//! answers for it, so the one judgement can be made wherever WAF makes it: by the handler
//! that resolves the reference, and ahead of the request boundary for the member carrying
//! it (`crate::service::reference_gate`).

use super::*;

/// Whether `value` is a reference to a resource of the namespace a request naming
/// `scope`, made at an endpoint in `request_region`, addresses.
///
/// A REGIONAL resource lives in the region of the endpoint that created it, and a
/// CLOUDFRONT-scoped one in the single global namespace reached through one endpoint
/// ([`namespace_region`]) — which is the pair [`resource_arn`] mints an ARN's region and
/// `global`/`regional` segments from. So a reference belongs to the namespace a request
/// addresses exactly when both segments match what a resource created in that namespace
/// would carry.
pub fn addresses_namespace(value: &str, scope: &str, request_region: &str) -> bool {
    arn_resource_region(value) == Some(namespace_region(scope, request_region))
        && arn_scope(value) == Some(scope)
}

/// Whether `value` is a resource reference of a namespace OTHER than the one a request
/// naming `scope` at an endpoint in `request_region` addresses.
///
/// A WAFv2 resource lives in the namespace its own ARN names, and an endpoint cannot act
/// on another one — so such a reference is one the request cannot use: "your request
/// references an ARN that is malformed, or corresponds to a resource with which [it]
/// can't be [used]", `WAFInvalidParameterException`'s own doc
/// ([`invalid_arn_exception`]). Both halves of the comparison come from the REQUEST — the
/// ARN it carried, and the `Scope` it named at the endpoint it reached — so the
/// judgement needs no store, and whether the referenced resource EXISTS is a separate
/// question only the store can answer. `GetWebACL` makes the same judgement about the
/// ARN it addresses a web ACL by (`crate::ops::get_web_acl`).
///
/// `false` for a value that is no wafv2 resource ARN at all: what KIND of value it is,
/// and what kind of resource it names, are separate readings of the same reference
/// ([`is_wafv2_resource_arn`], [`arn_resource_kind`]) that each member judges for
/// itself.
pub fn reference_of_another_namespace(value: &str, scope: &str, request_region: &str) -> bool {
    is_wafv2_resource_arn(value) && !addresses_namespace(value, scope, request_region)
}

/// The longest value WAF reads as a resource ARN at all, which is the ceiling every
/// member carrying one declares (`smithy_query(query="shape",shape="ResourceArn")` →
/// `@length(20..2048)`).
///
/// A longer value is not an ARN that is merely too long for the member: WAF answers it
/// the way it answers every other value it cannot read as an ARN
/// ([`invalid_arn_exception`]), which is why the bound is part of the form below rather
/// than left to the member's own length clause.
pub const RESOURCE_ARN_MAX_LENGTH: usize = 2048;

/// `true` when `value` has the shape of a wafv2 resource ARN:
/// `arn:<partition>:wafv2:<region>:<account>:<global|regional>/<kind>/<name>/<id>`, no
/// longer than [`RESOURCE_ARN_MAX_LENGTH`].
///
/// Every segment of that layout has to carry something: an ARN names a resource
/// COMPLETELY — the partition, the region whose endpoint serves it and the account that
/// owns it as much as its namespace, kind, name and id — and [`resource_arn`] mints every
/// one of them, so a value leaving one empty names no resource and is an ARN WAF cannot
/// read, whatever else it carries.
///
/// `GetWebACL` separates the two ARN failures the model names: an ARN that is
/// malformed is `WAFInvalidParameterException` ("Your request references an ARN
/// that is malformed", from that error's own doc), while a well-formed ARN naming
/// nothing stored is `WAFNonexistentItemException`.
pub fn is_wafv2_resource_arn(value: &str) -> bool {
    if value.len() > RESOURCE_ARN_MAX_LENGTH {
        return false;
    }
    let mut segments = value.split(':');
    let (
        Some("arn"),
        Some(partition),
        Some("wafv2"),
        Some(region),
        Some(account),
        Some(resource),
        None,
    ) = (
        segments.next(),
        segments.next(),
        segments.next(),
        segments.next(),
        segments.next(),
        segments.next(),
        segments.next(),
    )
    else {
        return false;
    };
    let resource_parts: Vec<&str> = resource.split('/').collect();
    !partition.is_empty()
        && !region.is_empty()
        && !account.is_empty()
        && resource_parts.len() == 4
        && matches!(resource_parts[0], "global" | "regional")
        && resource_parts[1..].iter().all(|part| !part.is_empty())
}

/// The resource-kind segment of a wafv2 resource ARN (`webacl`, `ipset`,
/// `rulegroup`, …), or `None` when `value` is not one at all.
///
/// The ARN layout is the one [`is_wafv2_resource_arn`] pins:
/// `arn:<partition>:wafv2:<region>:<account>:<global|regional>/<kind>/<name>/<id>`,
/// so the kind is the second slash-separated segment of the resource part.
pub fn arn_resource_kind(value: &str) -> Option<&str> {
    if !is_wafv2_resource_arn(value) {
        return None;
    }
    value.split(':').nth(5)?.split('/').nth(1)
}

/// The REGION segment of a wafv2 resource ARN, or `None` when `value` is not one at all.
///
/// Same layout as [`arn_resource_kind`], so the region is the ARN's fourth
/// colon-separated field. A resource is reached through the endpoint of the region its
/// ARN names — [`resource_arn`] mints that segment from the scope and the endpoint the
/// create arrived at — so this is what a request addressing a resource BY ARN is judged
/// against: an endpoint cannot act on an ARN naming another region's namespace.
pub fn arn_resource_region(value: &str) -> Option<&str> {
    if !is_wafv2_resource_arn(value) {
        return None;
    }
    value.split(':').nth(3)
}

/// The ACCOUNT segment of a wafv2 resource ARN, or `None` when `value` is not one at
/// all.
///
/// Same layout as [`arn_resource_kind`], so the account is the ARN's fifth
/// colon-separated field. A resource belongs to the account that created it, and WAF
/// resolves an ARN for the CALLER's account: an ARN naming another account names an
/// account WAF cannot resolve for this caller (see
/// [`crate::scaffolded::UNRECOGNIZED_CLIENT_CODE`]).
pub fn arn_account(value: &str) -> Option<&str> {
    if !is_wafv2_resource_arn(value) {
        return None;
    }
    value.split(':').nth(4)
}

/// `true` when `value` is a wafv2 resource ARN whose account segment is not the
/// account this emulator serves — the account every call it answers is made for.
pub fn arn_names_another_account(value: &str) -> bool {
    arn_account(value).is_some_and(|account| account != ::engine::emulator_account_id())
}

/// `Ok(())` when `arn` is a wafv2 resource ARN a request may address a resource by, else
/// the refusal WAF answers for one it cannot use at all
/// ([`invalid_arn_exception`]).
///
/// The FORM alone ([`is_wafv2_resource_arn`], which the length a value can still be an
/// ARN at is part of) — what the ARN names, and whether what it names exists, are later
/// readings each operation makes for itself. WAF takes this one before the request
/// boundary reports the ARN member's own modelled `@length` or `@pattern`, which is why it
/// is stated as a judgement a gate can make from the input alone
/// (`crate::service::reference_gate`): every value a caller can send that is no usable ARN
/// is answered the same way, whatever its length.
pub fn judge_resource_arn(arn: &str) -> Result<(), WAFInvalidParameterException> {
    if is_wafv2_resource_arn(arn) {
        return Ok(());
    }
    Err(invalid_arn_exception(arn))
}

/// [`judge_resource_arn`] for an ARN member a request may leave out: a request that
/// carries none addresses its target some other way, so there is no reference to judge.
pub fn judge_optional_resource_arn(arn: Option<&str>) -> Result<(), WAFInvalidParameterException> {
    match arn {
        Some(arn) => judge_resource_arn(arn),
        None => Ok(()),
    }
}

/// [`judge_resource_arn`] for an ARN naming a resource of ANOTHER service that a web ACL
/// is put in front of: the same refusal, against the catalogue of forms a web ACL can
/// front ([`protected_resource_type`]) and the same ceiling
/// ([`RESOURCE_ARN_MAX_LENGTH`]) rather than against the wafv2 ARN form.
pub fn judge_protected_resource_arn(arn: &str) -> Result<(), WAFInvalidParameterException> {
    if arn.len() <= RESOURCE_ARN_MAX_LENGTH && protected_resource_type(arn).is_some() {
        return Ok(());
    }
    Err(invalid_arn_exception(arn))
}

/// Whether the protected resource `resource_arn` names is served somewhere a web ACL
/// addressed by `web_acl_arn` could never be put in front of it.
///
/// A REGIONAL web ACL belongs to ONE Region and ONE partition — its own ARN carries both
/// ([`resource_arn`]) — and it inspects only the traffic of resources served there, so a
/// `ResourceArn` naming another Region or another partition names a resource that web ACL
/// can never front. That is a reference the request cannot use at all, which is the
/// invalid-ARN refusal ([`invalid_arn_exception`]) and not the transient
/// "couldn't retrieve the resource, retry" one: no retry makes a resource of another
/// Region resolvable here.
///
/// `false` for a web ACL of the GLOBAL namespace, which belongs to no Region: the edge
/// serves the traffic of resources wherever they are provisioned, so there is no Region
/// to compare against — and `false` for a value that is no protected resource ARN, which
/// is the reading [`judge_protected_resource_arn`] makes. The ACCOUNT segment is not
/// compared here: some of the forms a web ACL can front carry none at all (an API Gateway
/// stage is `arn:<partition>:apigateway:<region>::/restapis/…`), and whether the resource
/// belongs to this caller is the owning service's own resolution.
pub fn protected_resource_outside_web_acl_region(web_acl_arn: &str, resource_arn: &str) -> bool {
    if arn_scope(web_acl_arn) != Some(SCOPE_REGIONAL) {
        return false;
    }
    // Both ARNs are read by the ONE parse this tree shares, so the two sides of the
    // comparison are read the same way.
    let (Some(web_acl), Some(resource)) = (
        ::service_common::arn::parse(web_acl_arn),
        ::service_common::arn::parse(resource_arn),
    ) else {
        return false;
    };
    resource.partition != web_acl.partition || resource.region != web_acl.region
}

/// `Ok(())` when the members a request identifies its target by resolve to a resource ARN
/// at all, else the refusal WAF answers for a reference it cannot resolve
/// ([`unresolvable_arn_exception`]).
///
/// A request that names no ARN addresses its target by its name and its id inside a
/// namespace, and the ARN of that resource is composed from exactly those
/// ([`resource_arn`]): `…:<global|regional>/<kind>/<name>/<id>`. A name or an id that
/// carries nothing contributes no segment, so the reference composes no ARN at all — and
/// [`is_wafv2_resource_arn`] admits none with an empty segment. A value that is merely
/// outside its member's modelled form still composes an ARN, so it is the request
/// boundary that reports it, against the member it was sent in.
pub fn judge_composed_reference(
    name: &str,
    id: &str,
) -> Result<(), WAFInvalidParameterException> {
    if name.is_empty() || id.is_empty() {
        return Err(unresolvable_arn_exception());
    }
    Ok(())
}
