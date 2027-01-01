// SPDX-License-Identifier: CC0-1.0

//! RESOLVING the template a request NAMES, which is what an operation that takes a template
//! source does before the version it describes is stored.
//!
//! A provisioning artifact names its CloudFormation template rather than holding one, and the
//! operation that takes that name validates it: the account's administrator stages the
//! template in the object store and then names it, so a name that addresses an object the
//! object store will not hand over describes no version at all and the request is refused for
//! the parameter it carried, with nothing created. The same reading of the same member serves
//! every operation that takes one, so a create of a product and a create of a version for one
//! cannot judge the same source two ways.
//!
//! Both the ADDRESS and the READ are the owning services': the address is read by the reading
//! of an Amazon S3 location CloudFormation makes of its own `TemplateURL`, and the object is
//! fetched from this emulator's own Amazon S3 through the framework's in-process callback
//! (`cloudformation_state::template_url`) — so an object this service refuses a create for is
//! exactly one the service that deploys the template cannot read either, and nothing here
//! opens a socket or parses an address of its own. What the REFUSAL says is this service's
//! own, naming the template the request named ([`unreadable_template_message`]): the other
//! service's exception is the reason the read failed, not the answer to this request.
//!
//! What the request may switch OFF is validation itself: `DisableTemplateValidation` — "if set
//! to true, Service Catalog stops validating the specified provisioning artifact even if it is
//! invalid" — and the version types whose configuration file is no CloudFormation template at
//! all, which that same member's documentation states Service Catalog does not validate.

use std::collections::BTreeMap;

use ::service_com_amazonaws_cloudformation_cloudformation::state as cloudformation_state;

use crate::ops::types::ProvisioningArtifactProperties;

use super::cloudformation::{template_source, TemplateSource};

/// The sentence a request naming `properties` as a product version is refused with, or `None`
/// when nothing about that version's template source gives ground to refuse it.
///
/// `product_type` is the `ProductType` of the product the version belongs to, which is what
/// decides the version's own type where the request states none — the same derivation the
/// stored version carries ([`super::artifact_type_for_product_type`]).
///
/// The sentence is SERVICE CATALOG's own ([`unreadable_template_message`]), naming the
/// template the request named; the caller wraps it in its own modelled parameter error.
pub async fn refused_artifact_template<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    properties: &ProvisioningArtifactProperties,
    product_type: &str,
) -> Option<String> {
    let artifact_type = properties
        .r#type
        .clone()
        .or_else(|| super::artifact_type_for_product_type(product_type));
    if !validates_artifact_template(
        artifact_type.as_deref(),
        properties.disable_template_validation,
    ) {
        return None;
    }
    let info: BTreeMap<String, String> = properties
        .info
        .clone()
        .unwrap_or_default()
        .into_iter()
        .collect();
    unreadable_staged_template(engine, ctx, region, &template_source(&info)).await
}

/// Whether Service Catalog VALIDATES the template a version of `artifact_type` names.
///
/// Two things in the request switch that off, both stated on `DisableTemplateValidation`
/// (`smithy_query query="shape" shape="ProvisioningArtifactProperties"`): the member itself,
/// "if set to true, Service Catalog stops validating the specified provisioning artifact even
/// if it is invalid", and the version types whose artifact is no CloudFormation template —
/// "Service Catalog does not support template validation for the TERRAFORM_OS product type",
/// which with the Terraform Cloud and external configuration files of
/// `ProvisioningArtifactType` are the three that are configuration files rather than
/// CloudFormation templates. A version whose type is unstated carries whichever one its
/// product's type names, and a product type that names none is a Marketplace product, which
/// is a CloudFormation template.
pub fn validates_artifact_template(
    artifact_type: Option<&str>,
    disable_template_validation: bool,
) -> bool {
    !disable_template_validation
        && artifact_type.is_none_or(|artifact_type| !UNVALIDATED_TYPES.contains(&artifact_type))
}

/// The `ProvisioningArtifactType` values whose artifact is a configuration file of another
/// provisioning tool rather than a CloudFormation template; see [`validates_artifact_template`]
/// for the documentation that states it.
const UNVALIDATED_TYPES: &[&str] = &["TERRAFORM_OPEN_SOURCE", "TERRAFORM_CLOUD", "EXTERNAL"];

/// The refusal for a template source that addresses an object this account's object store will
/// not hand over, or `None` when the source gives nothing to refuse the request for.
///
/// A source is refused only for what the object store ANSWERED about the object the source
/// addresses: text that addresses no object of this store at all — a value that is no location,
/// or a location naming no object in one — is no reference this service can resolve, so it says
/// nothing about whether the template is there and is stored as the request carried it, to be
/// read where a launch reads it. Neither does a read NOTHING answered: the object was then
/// neither found nor found missing. A version that names its template by the PHYSICAL ID of the
/// resource holding it addresses no staged object either: that template is the stack's own,
/// served by the service that holds the stack.
async fn unreadable_staged_template<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    template: &TemplateSource,
) -> Option<String> {
    let TemplateSource::Url(url) = template else {
        return None;
    };
    // WHICH object the URL addresses is CloudFormation's reading of an Amazon S3 location, the
    // one this emulator makes of every template reference; text that addresses no object of
    // this store is not a reference this service can resolve, and its refusal there is worded
    // for that service's own member, so it is not reported from here.
    let object = cloudformation_state::template_url::object(url).ok()?;
    match cloudformation_state::template_url::read_classified(
        engine,
        ctx,
        region,
        &object,
        cloudformation_state::TEMPLATE_MAX_BYTES,
        &cloudformation_state::template_too_large(),
    )
    .await
    {
        Ok(_) => None,
        // The object store answered the read and did not hand the object over: the template
        // the request named is not one this account can be given, so the request is refused
        // for the member that named it. WHAT the store answered is the reason the read was
        // refused for, which this service reports as its own sentence about the template
        // rather than as the other service's exception.
        Err(cloudformation_state::template_url::Unreadable::Answered(answered)) => {
            ::tracing::debug!(
                %url,
                %answered,
                "the object store would not hand over the template this request named"
            );
            Some(unreadable_template_message(url))
        }
        // NOTHING answered the read, so nothing was established about the object: a request is
        // not refused for a template that was neither found nor found missing.
        Err(cloudformation_state::template_url::Unreadable::Unanswered(reason)) => {
            ::tracing::debug!(
                %reason,
                "nothing answered the read of the template this request named"
            );
            None
        }
    }
}

/// The sentence a request naming a template this account's object store will not hand over is
/// refused with.
///
/// Service Catalog's OWN, in the voice it reports a version's unusable template source with
/// everywhere else in this crate (`crate::state::cloudformation`: "The provisioning artifact
/// names no CloudFormation template.", "The stack {id} carries no template."), and the one
/// variable part is the template the request NAMED, taken from that request.
fn unreadable_template_message(url: &str) -> String {
    format!("The provisioning artifact names a CloudFormation template that could not be read: {url}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WHICH versions Service Catalog validates the template of: the CloudFormation-backed
    /// ones whose request did not switch validation off.
    #[test]
    fn validation_covers_cloudformation_backed_versions_only() {
        // The `ProvisioningArtifactType` values, from the model
        // (`smithy_query query="shape" shape="ProvisioningArtifactType"`), each paired with
        // whether a version of that type carries a CloudFormation template.
        let rows: &[(&str, Option<&str>, bool, bool)] = &[
            ("a CloudFormation template", Some("CLOUD_FORMATION_TEMPLATE"), false, true),
            ("a Marketplace AMI product", Some("MARKETPLACE_AMI"), false, true),
            ("a Marketplace CAR product", Some("MARKETPLACE_CAR"), false, true),
            ("a Terraform Open Source configuration", Some("TERRAFORM_OPEN_SOURCE"), false, false),
            ("a Terraform Cloud configuration", Some("TERRAFORM_CLOUD"), false, false),
            ("an external configuration", Some("EXTERNAL"), false, false),
            ("a version of no stated type", None, false, true),
            (
                "a CloudFormation template with validation disabled",
                Some("CLOUD_FORMATION_TEMPLATE"),
                true,
                false,
            ),
            ("a version of no stated type with validation disabled", None, true, false),
        ];
        for (case, artifact_type, disabled, expected) in rows {
            let validated = validates_artifact_template(*artifact_type, *disabled);
            assert_eq!(
                validated, *expected,
                "case {case:?}: expected validates_artifact_template {expected}, got {validated}"
            );
        }
    }
}
