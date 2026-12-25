// SPDX-License-Identifier: CC0-1.0

//! AWS Service Catalog's TAG OPTIONS and the PRINCIPALS of a portfolio: the tag option an
//! `AWS::ServiceCatalog::TagOption` declares, the binding of one to a portfolio or a product an
//! `AWS::ServiceCatalog::TagOptionAssociation` declares, and the access to a portfolio an
//! `AWS::ServiceCatalog::PortfolioPrincipalAssociation` grants. One file of [`super`]'s
//! per-type arms, dispatched to by its `Provisioner`, over the wire identity
//! [`super::service_catalog`] owns.
//!
//! ## Why the resources are really created
//!
//! A TAG OPTION is a resource of that service's own: `CreateTagOption` takes the key and the
//! value, takes no identifier at all and answers the `TagOptionDetail` Service Catalog MINTED —
//! whose `Id` is what `DescribeTagOption`, `UpdateTagOption`, `DeleteTagOption` and every
//! association of that option address it by. So that id is the resource's physical id,
//! replacing the stand-in the naming rules computed, and
//! [`super::super::template::identity_is_service_assigned`] names the type.
//!
//! The two ASSOCIATIONS are no resources of that service's own: each IS the call that makes it
//! — `AssociateTagOptionWithResource` and `AssociatePrincipalWithPortfolio` — and that service
//! mints no identifier for either, so each keeps the identity CloudFormation computed for it
//! and the declaration's own members are what every call about it takes.
//!
//! ## What travels onto each call
//!
//! Every property of each type is a member of its own call under the name of the same spelling,
//! so the declaration IS the request. A property outside the published set is REFUSED rather
//! than dropped ([`refuse_unmapped_properties`]), so a stack never reports a resource
//! configured with less than its declaration asked for. None of the three types publishes a tag
//! property, so there is no tag set for CloudFormation to propagate to any of them.
//!
//! A tag option's `Active` is no member of `CreateTagOption`: that call creates every option
//! active, and `UpdateTagOption` is what deactivates one — so a declaration asking for an
//! INACTIVE option is deactivated through that call once the create has answered
//! ([`create_service_catalog_tag_option`]), which is the pair of calls a client makes.

use super::service_catalog::{
    call_service_catalog, declared_properties, delete_by_id, read_by_id, ID_MEMBER,
    PORTFOLIO_ID_MEMBER, SERVICE_CATALOG_RESOURCE_NOT_FOUND,
};
use super::*;

/// The three resource types this file's arms serve, as a template declares them.
pub(in crate::state) const SERVICECATALOG_TAG_OPTION: &str = "AWS::ServiceCatalog::TagOption";
pub(in crate::state) const SERVICECATALOG_TAG_OPTION_ASSOCIATION: &str =
    "AWS::ServiceCatalog::TagOptionAssociation";
pub(in crate::state) const SERVICECATALOG_PORTFOLIO_PRINCIPAL_ASSOCIATION: &str =
    "AWS::ServiceCatalog::PortfolioPrincipalAssociation";

/// Which of the three a resource type is, or `None` for a type that is not one of this
/// family's — the catalogue [`super::provisioner_for`] falls through to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resource {
    /// `AWS::ServiceCatalog::TagOption`.
    TagOption,
    /// `AWS::ServiceCatalog::TagOptionAssociation`.
    TagOptionAssociation,
    /// `AWS::ServiceCatalog::PortfolioPrincipalAssociation`.
    PortfolioPrincipalAssociation,
}

/// The ONE reading of those names, so the registry of recognised types and the provisioning
/// arms cannot disagree about which type is which resource.
pub(in crate::state) fn resource_of(resource_type: &str) -> Option<Resource> {
    match resource_type {
        SERVICECATALOG_TAG_OPTION => Some(Resource::TagOption),
        SERVICECATALOG_TAG_OPTION_ASSOCIATION => Some(Resource::TagOptionAssociation),
        SERVICECATALOG_PORTFOLIO_PRINCIPAL_ASSOCIATION => {
            Some(Resource::PortfolioPrincipalAssociation)
        }
        _ => None,
    }
}

/// Every `AWS::ServiceCatalog::*` type these arms register, in one list: the catalogue of
/// recognised types ([`crate::state::resource_types`]) is checked against it, so a type this
/// file registers is recognised at submit AND provisioned.
#[cfg(test)]
pub(in crate::state) const EVERY_TAG_OPTION_TYPE: &[&str] = &[
    SERVICECATALOG_PORTFOLIO_PRINCIPAL_ASSOCIATION,
    SERVICECATALOG_TAG_OPTION,
    SERVICECATALOG_TAG_OPTION_ASSOCIATION,
];

/// The operations this file calls, as that service's own model names them.
const CREATE_TAG_OPTION: &str = "CreateTagOption";
const UPDATE_TAG_OPTION: &str = "UpdateTagOption";
const DELETE_TAG_OPTION: &str = "DeleteTagOption";
const DESCRIBE_TAG_OPTION: &str = "DescribeTagOption";
const ASSOCIATE_TAG_OPTION_WITH_RESOURCE: &str = "AssociateTagOptionWithResource";
const DISASSOCIATE_TAG_OPTION_FROM_RESOURCE: &str = "DisassociateTagOptionFromResource";
const LIST_RESOURCES_FOR_TAG_OPTION: &str = "ListResourcesForTagOption";
const ASSOCIATE_PRINCIPAL_WITH_PORTFOLIO: &str = "AssociatePrincipalWithPortfolio";
const DISASSOCIATE_PRINCIPAL_FROM_PORTFOLIO: &str = "DisassociatePrincipalFromPortfolio";
const LIST_PRINCIPALS_FOR_PORTFOLIO: &str = "ListPrincipalsForPortfolio";

/// The member every answer about one tag option carries its record under, and the members of
/// that record.
const TAG_OPTION_DETAIL_MEMBER: &str = "TagOptionDetail";
const KEY_MEMBER: &str = "Key";
const VALUE_MEMBER: &str = "Value";
const ACTIVE_MEMBER: &str = "Active";

/// The members an association of a tag option takes, which are that type's two properties.
const RESOURCE_ID_MEMBER: &str = "ResourceId";
const TAG_OPTION_ID_MEMBER: &str = "TagOptionId";

/// The members a principal association takes beside the portfolio, which are that type's other
/// two properties, and the member of `ListPrincipalsForPortfolio`'s answer carrying them.
const PRINCIPAL_ARN_MEMBER: &str = "PrincipalARN";
const PRINCIPAL_TYPE_MEMBER: &str = "PrincipalType";
const PRINCIPALS_MEMBER: &str = "Principals";

/// The member `ListResourcesForTagOption` answers the resources of one option under.
const RESOURCE_DETAILS_MEMBER: &str = "ResourceDetails";

/// Every property `AWS::ServiceCatalog::TagOption` publishes.
const TAG_OPTION_PROPERTIES: &[&str] = &[ACTIVE_MEMBER, KEY_MEMBER, VALUE_MEMBER];

/// The two properties `CreateTagOption` takes as members of the same name. `Active` is not
/// among them: that call creates every option active (see the module docs).
const TAG_OPTION_MEMBERS: &[(&str, &str)] = &[(KEY_MEMBER, KEY_MEMBER), (VALUE_MEMBER, VALUE_MEMBER)];

/// Every property `AWS::ServiceCatalog::TagOptionAssociation` publishes, which is the pair it
/// binds and nothing else — and the members both calls on one take, under the same names.
const TAG_OPTION_ASSOCIATION_PROPERTIES: &[&str] = &[RESOURCE_ID_MEMBER, TAG_OPTION_ID_MEMBER];
const TAG_OPTION_ASSOCIATION_MEMBERS: &[(&str, &str)] = &[
    (RESOURCE_ID_MEMBER, RESOURCE_ID_MEMBER),
    (TAG_OPTION_ID_MEMBER, TAG_OPTION_ID_MEMBER),
];

/// Every property `AWS::ServiceCatalog::PortfolioPrincipalAssociation` publishes, and the
/// members the associate takes, under the same names.
const PRINCIPAL_ASSOCIATION_PROPERTIES: &[&str] = &[
    "AcceptLanguage",
    PORTFOLIO_ID_MEMBER,
    PRINCIPAL_ARN_MEMBER,
    PRINCIPAL_TYPE_MEMBER,
];
const PRINCIPAL_ASSOCIATION_MEMBERS: &[(&str, &str)] = &[
    ("AcceptLanguage", "AcceptLanguage"),
    (PORTFOLIO_ID_MEMBER, PORTFOLIO_ID_MEMBER),
    (PRINCIPAL_ARN_MEMBER, PRINCIPAL_ARN_MEMBER),
    (PRINCIPAL_TYPE_MEMBER, PRINCIPAL_TYPE_MEMBER),
];

/// The attributes the tag option publishes, as `(attribute, member of the answered detail)`:
/// the `Id` Service Catalog minted for it, which is also what its `Ref` returns.
const TAG_OPTION_ATTRIBUTES: &[(&str, &str)] = &[("Id", ID_MEMBER)];

/// Create the tag option an `AWS::ServiceCatalog::TagOption` declares, in Service Catalog
/// itself — so a client that deployed the stack reads it back through that service's own
/// `DescribeTagOption` under the id the stack published and finds it in `ListTagOptions`.
///
/// A declaration asking for an INACTIVE option is deactivated through `UpdateTagOption` once
/// the create has answered: `CreateTagOption` creates every option active, so the two calls
/// together are what an inactive option takes. A deactivation that service refuses fails the
/// resource rather than leaving an option active the declaration asked to be off.
pub(super) async fn create_service_catalog_tag_option(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, TAG_OPTION_PROPERTIES)?;
    let properties = declared_properties(resource);
    let mut request = Map::new();
    copy_members(&properties, TAG_OPTION_MEMBERS, &mut request);
    let answered =
        call_service_catalog(ctx, region, CREATE_TAG_OPTION, &Value::Object(request)).await?;
    let detail = answered
        .get(TAG_OPTION_DETAIL_MEMBER)
        .cloned()
        .unwrap_or(Value::Null);
    let Some(id) = reported_text(&detail, ID_MEMBER) else {
        return Err(Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!("{CREATE_TAG_OPTION} answered no TagOptionDetail Id"),
        });
    };
    if properties.get(ACTIVE_MEMBER).and_then(Value::as_bool) == Some(false) {
        let mut update = Map::new();
        update.insert(ID_MEMBER.to_string(), Value::String(id.clone()));
        update.insert(ACTIVE_MEMBER.to_string(), Value::Bool(false));
        call_service_catalog(ctx, region, UPDATE_TAG_OPTION, &Value::Object(update)).await?;
    }
    Ok(Created {
        physical_resource_id: Some(id),
        attributes: reported_attributes(&detail, TAG_OPTION_ATTRIBUTES),
    })
}

/// Delete the tag option a stack created, by the id Service Catalog minted for it — this
/// resource's physical id. One that service no longer holds is already in the state the delete
/// asks for.
pub(super) async fn delete_service_catalog_tag_option(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    delete_by_id(ctx, region, DELETE_TAG_OPTION, physical_resource_id).await
}

/// The tag option's configuration as Service Catalog reports it, for drift detection: that
/// service's own `DescribeTagOption` of the id the stack published, under the property names
/// the type declares those members as. One it no longer holds was deleted, which is what `None`
/// reports.
pub(super) async fn describe_service_catalog_tag_option(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let Some(answered) =
        read_by_id(ctx, region, DESCRIBE_TAG_OPTION, physical_resource_id).await?
    else {
        return Ok(None);
    };
    let detail = answered
        .get(TAG_OPTION_DETAIL_MEMBER)
        .cloned()
        .unwrap_or(Value::Null);
    Ok(Some(reported_as_properties(
        &detail,
        &[
            (ACTIVE_MEMBER, ACTIVE_MEMBER),
            (KEY_MEMBER, KEY_MEMBER),
            (VALUE_MEMBER, VALUE_MEMBER),
        ],
    )))
}

/// Bind the tag option an `AWS::ServiceCatalog::TagOptionAssociation` declares to the resource
/// it names, through `AssociateTagOptionWithResource` — the one call that makes that binding,
/// and the whole deployment of this resource.
///
/// The identity is the one CloudFormation computed: that service mints none for a binding, so
/// nothing here replaces it.
pub(super) async fn associate_service_catalog_tag_option(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, TAG_OPTION_ASSOCIATION_PROPERTIES)?;
    let properties = declared_properties(resource);
    let mut request = Map::new();
    copy_members(&properties, TAG_OPTION_ASSOCIATION_MEMBERS, &mut request);
    call_service_catalog(
        ctx,
        region,
        ASSOCIATE_TAG_OPTION_WITH_RESOURCE,
        &Value::Object(request),
    )
    .await?;
    Ok(Created::attributes(BTreeMap::new()))
}

/// Take that binding away again, by the pair the declaration states. One Service Catalog no
/// longer holds is already in the state the delete asks for.
pub(super) async fn disassociate_service_catalog_tag_option(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let properties = declared_properties(resource);
    let mut request = Map::new();
    copy_members(&properties, TAG_OPTION_ASSOCIATION_MEMBERS, &mut request);
    match call_service_catalog(
        ctx,
        region,
        DISASSOCIATE_TAG_OPTION_FROM_RESOURCE,
        &Value::Object(request),
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == SERVICE_CATALOG_RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The binding as Service Catalog reports it, for drift detection: that service publishes no
/// read of ONE association, so the binding is read out of the resources it reports for the tag
/// option the declaration names (`ListResourcesForTagOption`). An option it no longer holds is
/// an option nothing is bound to, which is the same answer.
pub(super) async fn describe_service_catalog_tag_option_association(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let properties = declared_properties(resource);
    let resource_id = properties
        .get(RESOURCE_ID_MEMBER)
        .and_then(scalar_text)
        .unwrap_or_default();
    let tag_option_id = properties
        .get(TAG_OPTION_ID_MEMBER)
        .and_then(scalar_text)
        .unwrap_or_default();
    let request = ::serde_json::json!({ TAG_OPTION_ID_MEMBER: tag_option_id.clone() });
    let answered =
        match call_service_catalog(ctx, region, LIST_RESOURCES_FOR_TAG_OPTION, &request).await {
            Ok(answered) => answered,
            Err(refusal) if refusal.code == SERVICE_CATALOG_RESOURCE_NOT_FOUND => return Ok(None),
            Err(refusal) => return Err(refusal),
        };
    let bound = match answered.get(RESOURCE_DETAILS_MEMBER) {
        Some(Value::Array(details)) => details
            .iter()
            .any(|detail| reported_text(detail, ID_MEMBER).as_deref() == Some(&*resource_id)),
        _ => false,
    };
    if !bound {
        return Ok(None);
    }
    let mut reported = Map::new();
    reported.insert(RESOURCE_ID_MEMBER.to_string(), Value::String(resource_id));
    reported.insert(
        TAG_OPTION_ID_MEMBER.to_string(),
        Value::String(tag_option_id),
    );
    Ok(Some(Value::Object(reported)))
}

/// Grant the principal an `AWS::ServiceCatalog::PortfolioPrincipalAssociation` declares access
/// to the portfolio it names, through `AssociatePrincipalWithPortfolio` — the one call that
/// makes that grant, and the whole deployment of this resource.
pub(super) async fn associate_service_catalog_principal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, PRINCIPAL_ASSOCIATION_PROPERTIES)?;
    let properties = declared_properties(resource);
    let mut request = Map::new();
    copy_members(&properties, PRINCIPAL_ASSOCIATION_MEMBERS, &mut request);
    call_service_catalog(
        ctx,
        region,
        ASSOCIATE_PRINCIPAL_WITH_PORTFOLIO,
        &Value::Object(request),
    )
    .await?;
    Ok(Created::attributes(BTreeMap::new()))
}

/// Take that grant away again, by the portfolio and the principal the declaration states. One
/// Service Catalog no longer holds is already in the state the delete asks for.
pub(super) async fn disassociate_service_catalog_principal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let properties = declared_properties(resource);
    let mut request = Map::new();
    copy_members(&properties, PRINCIPAL_ASSOCIATION_MEMBERS, &mut request);
    match call_service_catalog(
        ctx,
        region,
        DISASSOCIATE_PRINCIPAL_FROM_PORTFOLIO,
        &Value::Object(request),
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == SERVICE_CATALOG_RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The grant as Service Catalog reports it, for drift detection: that service publishes no read
/// of ONE grant, so it is read out of the principals it reports for the portfolio the
/// declaration names (`ListPrincipalsForPortfolio`). A portfolio it no longer holds is a
/// portfolio nobody has access to, which is the same answer.
pub(super) async fn describe_service_catalog_principal_association(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let properties = declared_properties(resource);
    let portfolio_id = properties
        .get(PORTFOLIO_ID_MEMBER)
        .and_then(scalar_text)
        .unwrap_or_default();
    let principal_arn = properties
        .get(PRINCIPAL_ARN_MEMBER)
        .and_then(scalar_text)
        .unwrap_or_default();
    let request = ::serde_json::json!({ PORTFOLIO_ID_MEMBER: portfolio_id.clone() });
    let answered =
        match call_service_catalog(ctx, region, LIST_PRINCIPALS_FOR_PORTFOLIO, &request).await {
            Ok(answered) => answered,
            Err(refusal) if refusal.code == SERVICE_CATALOG_RESOURCE_NOT_FOUND => return Ok(None),
            Err(refusal) => return Err(refusal),
        };
    let granted = match answered.get(PRINCIPALS_MEMBER) {
        Some(Value::Array(principals)) => principals.iter().find(|principal| {
            reported_text(principal, PRINCIPAL_ARN_MEMBER).as_deref() == Some(&*principal_arn)
        }),
        _ => None,
    };
    let Some(principal) = granted else {
        return Ok(None);
    };
    let mut reported = Map::new();
    reported.insert(PORTFOLIO_ID_MEMBER.to_string(), Value::String(portfolio_id));
    reported.insert(
        PRINCIPAL_ARN_MEMBER.to_string(),
        Value::String(principal_arn),
    );
    if let Some(principal_type) = reported_text(principal, PRINCIPAL_TYPE_MEMBER) {
        reported.insert(
            PRINCIPAL_TYPE_MEMBER.to_string(),
            Value::String(principal_type),
        );
    }
    Ok(Some(Value::Object(reported)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every type this family registers is a type a template may DECLARE and a type something
    /// PROVISIONS: a registered type the catalogue of recognised types does not carry would be
    /// refused at submit with "Unrecognized resource types", and a recognised type with no
    /// provisioner would deploy as declared-only — a handle that resolves to nothing in the
    /// service that is supposed to hold it.
    #[test]
    fn every_registered_type_is_recognized_and_provisioned() {
        for resource_type in EVERY_TAG_OPTION_TYPE {
            assert!(
                crate::state::resource_types::is_recognized(resource_type),
                "case {resource_type:?}: expected the catalogue of recognised types to carry \
                 it, it does not"
            );
            assert!(
                resource_of(resource_type).is_some()
                    && crate::state::provisioner::provisioner_for(resource_type).is_some(),
                "case {resource_type:?}: expected a provisioner, got none"
            );
        }
    }

    /// Only the TAG OPTION carries an identity Service Catalog assigns: its create answers the
    /// `Id` it minted, while each association keeps the identity CloudFormation computed for
    /// it, that service minting none for a binding.
    #[test]
    fn only_the_tag_option_has_a_service_assigned_identity() {
        let cases: &[(&str, bool)] = &[
            (SERVICECATALOG_TAG_OPTION, true),
            (SERVICECATALOG_TAG_OPTION_ASSOCIATION, false),
            (SERVICECATALOG_PORTFOLIO_PRINCIPAL_ASSOCIATION, false),
        ];
        for (resource_type, expected) in cases {
            let assigned = crate::state::template::identity_is_service_assigned(resource_type);
            assert_eq!(
                assigned, *expected,
                "case {resource_type:?}: expected service-assigned={expected}, got {assigned}"
            );
        }
    }

    /// Every member an arm maps onto its call is a property the type publishes, so the request
    /// a declaration builds cannot drift from the published list.
    #[test]
    fn mapped_members_are_published_properties() {
        /// One row: the type, the members an arm maps, and the properties it publishes.
        struct Row {
            resource_type: &'static str,
            members: &'static [(&'static str, &'static str)],
            published: &'static [&'static str],
        }

        let cases: &[Row] = &[
            Row {
                resource_type: SERVICECATALOG_TAG_OPTION,
                members: TAG_OPTION_MEMBERS,
                published: TAG_OPTION_PROPERTIES,
            },
            Row {
                resource_type: SERVICECATALOG_TAG_OPTION_ASSOCIATION,
                members: TAG_OPTION_ASSOCIATION_MEMBERS,
                published: TAG_OPTION_ASSOCIATION_PROPERTIES,
            },
            Row {
                resource_type: SERVICECATALOG_PORTFOLIO_PRINCIPAL_ASSOCIATION,
                members: PRINCIPAL_ASSOCIATION_MEMBERS,
                published: PRINCIPAL_ASSOCIATION_PROPERTIES,
            },
        ];
        for row in cases {
            for (property, _) in row.members {
                assert!(
                    row.published.contains(property),
                    "case {:?}: expected {property:?} to be a property the type publishes, the \
                     published list is {:?}",
                    row.resource_type,
                    row.published
                );
            }
        }
    }
}
