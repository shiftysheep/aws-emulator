// SPDX-License-Identifier: CC0-1.0

//! The AWS Certificate Manager arms that act on a resource the stack ALREADY has, and the
//! whole lifecycle of the ACME EXTERNAL ACCOUNT BINDING and the ACME DOMAIN VALIDATION types.
//!
//! The create, the readiness walk and the delete of this service's certificate and ACME
//! endpoint live beside the other network-and-delivery arms
//! ([`super::network_and_delivery`]); what lives here is the other half of those two types —
//! the call a changed declaration reaches ACM through, and the calls the tag set a resource
//! is to end up carrying is reconciled with — together with the binding and the domain
//! validation, whose own creates and deletes are here because every one of their arms is.
//!
//! ## The rule these arms implement
//!
//! A property the owning service publishes a call to write on a resource that already
//! exists is applied to that resource IN PLACE, and the deployment completes; a property no
//! call of that service carries for an existing resource is create-only, so a declaration
//! that states it differently asks for a different resource and CloudFormation REPLACES it
//! ([`super::super::template::replacement_properties`] is where each type's create-only list
//! lives). Only a change neither of those two readings can carry out leaves the deployment
//! with a failure.
//!
//! Read against ACM's own model, that splits the three types' properties like this:
//!
//! * a CERTIFICATE takes its transparency-logging preference through
//!   `UpdateCertificateOptions` and its tags through `AddTagsToCertificate` /
//!   `RemoveTagsFromCertificate`; the names it covers, how they are validated, the private CA
//!   that issues it and the key it is generated with are members of `RequestCertificate`
//!   alone;
//! * an ACME ENDPOINT takes its contact requirement and its certificate authority through
//!   `UpdateAcmeEndpoint`, and its tags through this service's own `TagResource` /
//!   `UntagResource`; the `CertificateTags` it stamps issued certificates with are a member of
//!   `CreateAcmeEndpoint` alone, and its AUTHORIZATION BEHAVIOR is fixed when the endpoint is
//!   made even though that update call publishes a member for it, so a declaration stating it
//!   differently replaces the endpoint
//!   ([`super::super::template::replacement_properties`] records why);
//! * an EXTERNAL ACCOUNT BINDING takes only its tags that way: ACM publishes no update of a
//!   binding at all, so the endpoint it belongs to, the role it authorizes and the expiration
//!   it was minted with are create-only;
//! * a DOMAIN VALIDATION takes its PREVALIDATION CONFIGURATION through
//!   `UpdateAcmeDomainValidation` and its tags through that same generic pair; the endpoint it
//!   authorizes and the domain name it validates are members of `CreateAcmeDomainValidation`
//!   alone.

use super::*;

// ---------------------------------------------------------------------------
// AWS Certificate Manager: AWS::CertificateManager::AcmeExternalAccountBinding
// ---------------------------------------------------------------------------

/// The ACME external account binding type: the binding `CreateAcmeExternalAccountBinding`
/// mints under an ACME endpoint, which authorizes one IAM role to enrol an ACME account
/// against that endpoint.
///
/// Its identity is the `AcmeExternalAccountBindingArn` ACM ASSIGNS — the create takes no
/// identifier and the type declares no name property, so no naming rule could compute it
/// ([`super::super::template::identity_is_service_assigned`]) — and that ARN is what every
/// later call of that service on the binding takes (`DescribeAcmeExternalAccountBinding`,
/// `GetAcmeExternalAccountBindingCredentials`, `RevokeAcmeExternalAccountBinding`,
/// `DeleteAcmeExternalAccountBinding`).
pub(in crate::state) const ACM_ACME_EXTERNAL_ACCOUNT_BINDING: &str =
    "AWS::CertificateManager::AcmeExternalAccountBinding";

/// The member every call of that service on a binding addresses it by, which is also the
/// member the create answers it under and the attribute the type publishes.
pub(in crate::state) const ACME_EXTERNAL_ACCOUNT_BINDING_ARN: &str =
    "AcmeExternalAccountBindingArn";

/// The properties of the type that are `CreateAcmeExternalAccountBinding`'s own members,
/// spelled identically on both sides: the endpoint the binding belongs to, the role it
/// authorizes and the expiration it is minted with
/// (`smithy_query(operation="CreateAcmeExternalAccountBinding")`). `Tags` is the create's
/// other member and is built from the tag set CloudFormation gives the resource rather than
/// copied.
pub(in crate::state) const ACME_EXTERNAL_ACCOUNT_BINDING_MEMBERS: &[(&str, &str)] = &[
    ("AcmeEndpointArn", "AcmeEndpointArn"),
    ("RoleArn", "RoleArn"),
    ("Expiration", "Expiration"),
];

/// Every property of the type a binding cannot take a NEW value for while it goes on
/// existing: all three members above. ACM publishes no `UpdateAcmeExternalAccountBinding` —
/// the only calls it has for a binding that exists read it, revoke it or delete it — so a
/// declaration stating one of them differently asks for a DIFFERENT binding, which
/// CloudFormation replaces. The `Tags` left out of the list are the one property a
/// deployment changes without replacing the binding ([`retag_acme_resource`]).
pub(in crate::state) const ACME_EXTERNAL_ACCOUNT_BINDING_REPLACEMENT_PROPERTIES: &[&str] =
    &["AcmeEndpointArn", "Expiration", "RoleArn"];

/// Create the external account binding an `AWS::CertificateManager::AcmeExternalAccountBinding`
/// declares, so a client that reads the stack's physical resource id holds the ARN ACM minted
/// and can call that service with it rather than an identifier no binding answers to.
///
/// The type's properties ARE the create's own members ([`ACME_EXTERNAL_ACCOUNT_BINDING_MEMBERS`]),
/// so the declared values travel as written; `Tags` carries the set CloudFormation gives the
/// resource beside the declared ones ([`tags_of`]), as the `[{Key, Value}]` list ACM's own
/// `Tag` shape spells.
///
/// The binding's identifier is ACM's OWN to mint, and the create answers the whole
/// `ExternalAccountBinding` record it made, so the ARN is read off that answer and reported
/// as the resource's physical id and as the ARN attributes read off the resource.
pub(super) async fn create_acme_external_account_binding(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let properties = resource
        .properties
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new);
    let mut request = Map::new();
    copy_members(
        &properties,
        ACME_EXTERNAL_ACCOUNT_BINDING_MEMBERS,
        &mut request,
    );
    let tags = tags_of(&resource.properties, propagated);
    if !tags.is_empty() {
        request.insert("Tags".to_string(), tags_as_list(&tags, UPPER_CASED_TAG));
    }
    let reported = call_json_rpc(
        ctx,
        ACM_SIGNING_NAME,
        region,
        AWS_JSON_1_1,
        &format!("{ACM_TARGET_PREFIX}.CreateAcmeExternalAccountBinding"),
        &Value::Object(request),
    )
    .await?;
    let Some(arn) = reported
        .get("ExternalAccountBinding")
        .and_then(|binding| binding.get(ACME_EXTERNAL_ACCOUNT_BINDING_ARN))
        .and_then(Value::as_str)
    else {
        // The create answered 2xx without the ARN its output models. Nothing addresses a
        // binding without one, so this is reported as a failure rather than recorded as a
        // resource with an identifier nothing minted.
        return Err(Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!(
                "CreateAcmeExternalAccountBinding answered no \
                 {ACME_EXTERNAL_ACCOUNT_BINDING_ARN}"
            ),
        });
    };
    let mut attributes = BTreeMap::new();
    attributes.insert("Arn".to_string(), arn.to_string());
    attributes.insert(
        ACME_EXTERNAL_ACCOUNT_BINDING_ARN.to_string(),
        arn.to_string(),
    );
    Ok(Created {
        physical_resource_id: Some(arn.to_string()),
        attributes,
    })
}

/// Delete the external account binding a stack created.
///
/// `DeleteAcmeExternalAccountBinding` is `@idempotent` and its model declares no not-found
/// error: an ARN ACM holds no binding for is already in the state the delete asks for, and
/// ACM answers that call successfully, so there is no not-found code to read here.
pub(super) async fn delete_acme_external_account_binding(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let request = addressed_binding(physical_resource_id);
    call_json_rpc(
        ctx,
        ACM_SIGNING_NAME,
        region,
        AWS_JSON_1_1,
        &format!("{ACM_TARGET_PREFIX}.DeleteAcmeExternalAccountBinding"),
        &request,
    )
    .await
    .map(|_| ())
}

/// The binding's configuration as ACM reports it, for drift detection. An ARN ACM no longer
/// holds a binding for (`ResourceNotFoundException`) was deleted.
///
/// Only the members `DescribeAcmeExternalAccountBinding` reports in the SAME shape the type
/// declares them in are reported, because a property the actual document does not carry is
/// not evidence of anything (`super::drift::differs`): the endpoint the binding belongs to
/// and the role it authorizes, each the identical member on both sides. The declared
/// `Expiration` is not reported — the record carries the INSTANT the binding expires at
/// (`ExpiresAt`), not the value-and-unit pair the declaration states — and neither is `Tags`,
/// which that read does not carry at all.
pub(super) async fn describe_acme_external_account_binding(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let request = addressed_binding(physical_resource_id);
    let reported = match call_json_rpc(
        ctx,
        ACM_SIGNING_NAME,
        region,
        AWS_JSON_1_1,
        &format!("{ACM_TARGET_PREFIX}.DescribeAcmeExternalAccountBinding"),
        &request,
    )
    .await
    {
        Ok(reported) => reported,
        Err(refusal) if refusal.code == RESOURCE_NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let Some(binding) = reported.get("ExternalAccountBinding") else {
        return Ok(Some(Value::Object(Map::new())));
    };
    Ok(Some(reported_as_properties(
        binding,
        &[
            ("AcmeEndpointArn", "AcmeEndpointArn"),
            ("RoleArn", "RoleArn"),
        ],
    )))
}

/// One request that addresses a binding and carries nothing else: every call of that service
/// on a binding that exists takes exactly its ARN.
fn addressed_binding(arn: &str) -> Value {
    let mut request = Map::new();
    request.insert(
        ACME_EXTERNAL_ACCOUNT_BINDING_ARN.to_string(),
        Value::String(arn.to_string()),
    );
    Value::Object(request)
}

// ---------------------------------------------------------------------------
// AWS Certificate Manager: AWS::CertificateManager::AcmeDomainValidation
// ---------------------------------------------------------------------------

/// The ACME domain validation type: the validation `CreateAcmeDomainValidation` mints under an
/// ACME endpoint, which "authorize[s] the endpoint to issue certificates for specified domain
/// names" once the prevalidation it is configured with has proved ownership of the domain.
///
/// Its identity is the `AcmeDomainValidationArn` ACM ASSIGNS — the create takes no identifier
/// and the type declares no name property, so no naming rule could compute it
/// ([`super::super::template::identity_is_service_assigned`]) — and that ARN is what every
/// later call of that service on the validation takes (`DescribeAcmeDomainValidation`,
/// `UpdateAcmeDomainValidation`, `DeleteAcmeDomainValidation`).
pub(in crate::state) const ACM_ACME_DOMAIN_VALIDATION: &str =
    "AWS::CertificateManager::AcmeDomainValidation";

/// The member every call of that service on a domain validation addresses it by, which is
/// also the member the create answers it under and the attribute the type publishes.
pub(in crate::state) const ACME_DOMAIN_VALIDATION_ARN: &str = "AcmeDomainValidationArn";

/// The properties of the type that are `CreateAcmeDomainValidation`'s own members, spelled
/// identically on both sides: the endpoint the validation authorizes, the domain name it
/// validates and the prevalidation configuration ownership is proved with
/// (`smithy_query(operation="CreateAcmeDomainValidation")`). `Tags` is the create's other
/// member and is built from the tag set CloudFormation gives the resource rather than copied.
pub(super) const ACME_DOMAIN_VALIDATION_MEMBERS: &[(&str, &str)] = &[
    ("AcmeEndpointArn", "AcmeEndpointArn"),
    ("DomainName", "DomainName"),
    (
        ACME_DOMAIN_VALIDATION_PREVALIDATION,
        ACME_DOMAIN_VALIDATION_PREVALIDATION,
    ),
];

/// The property the prevalidation configuration is stated in, which is also the member
/// `CreateAcmeDomainValidation` and `UpdateAcmeDomainValidation` both carry it as.
pub(in crate::state) const ACME_DOMAIN_VALIDATION_PREVALIDATION: &str = "PrevalidationOptions";

/// Every property of the type a domain validation cannot take a NEW value for while it goes on
/// existing: the ACME ENDPOINT it authorizes and the DOMAIN NAME it validates. Neither is a
/// member of `UpdateAcmeDomainValidation`, the one call ACM publishes for a validation that
/// exists — that call takes the validation's ARN and its prevalidation configuration and
/// nothing else (`smithy_query(operation="UpdateAcmeDomainValidation")`) — so a declaration
/// stating either differently asks for a DIFFERENT validation, which CloudFormation replaces.
///
/// The prevalidation configuration is NOT among them: that call applies it to the validation
/// the stack has. The value INSIDE it that the validation cannot take anew is the condition a
/// change to that property recreates the resource under
/// ([`ACME_DOMAIN_VALIDATION_CONDITIONALLY_REPLACING`]), and the tags are reconciled through
/// that service's tagging calls ([`retag_acme_resource`]).
pub(in crate::state) const ACME_DOMAIN_VALIDATION_REPLACEMENT_PROPERTIES: &[&str] =
    &["AcmeEndpointArn", "DomainName"];

/// The create-only VALUE inside the prevalidation configuration: the Route 53 HOSTED ZONE the
/// DNS prevalidation record is published into.
///
/// The record whose publication proves ownership is server-managed and lives in that zone from
/// the moment the validation is created, so the zone is fixed when the validation is made
/// while the SCOPE of domains the prevalidation covers is applied to the validation that
/// exists. A change to the property is therefore reported as a recreation whose condition is
/// which value inside it changed (`Replacement` `Conditional` rather than `True`), which is
/// what the recorded preview of such a change answers — recorded behavior, read from the plan
/// of a change set whose declared prevalidation differs (in the behavioral corpus
/// `simparity-behavioral-aws-v1`, check `acm__cloudformation.deploy-cfn-acme-domain-\
/// validation-prevalidation-change-plans-a-conditional-replacement`, against the endpoint
/// change of `…-endpoint-change-plans-a-replacement`, which the create-only list above
/// answers `True` for).
pub(in crate::state) const ACME_DOMAIN_VALIDATION_CONDITIONALLY_REPLACING:
    &[&[&str]] = &[&[
    ACME_DOMAIN_VALIDATION_PREVALIDATION,
    "DnsPrevalidation",
    "HostedZoneId",
]];

/// Create the domain validation an `AWS::CertificateManager::AcmeDomainValidation` declares, so
/// a client that reads the stack's physical resource id holds the ARN ACM minted and can call
/// that service with it rather than an identifier no validation answers to.
///
/// The type's properties ARE the create's own members ([`ACME_DOMAIN_VALIDATION_MEMBERS`]), so
/// the declared values travel as written; `Tags` carries the set CloudFormation gives the
/// resource beside the declared ones ([`tags_of`]), as the `[{Key, Value}]` list ACM's own
/// `Tag` shape spells.
///
/// The validation's identifier is ACM's OWN to mint — the create takes none and answers the
/// `AcmeDomainValidationArn` it assigned, an ARN whose path runs under the endpoint's — so
/// that answer is reported as the resource's physical id and as the ARN attributes read off
/// the resource.
pub(super) async fn create_acme_domain_validation(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let properties = resource
        .properties
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new);
    let mut request = Map::new();
    copy_members(&properties, ACME_DOMAIN_VALIDATION_MEMBERS, &mut request);
    let tags = tags_of(&resource.properties, propagated);
    if !tags.is_empty() {
        request.insert("Tags".to_string(), tags_as_list(&tags, UPPER_CASED_TAG));
    }
    let reported = call_json_rpc(
        ctx,
        ACM_SIGNING_NAME,
        region,
        AWS_JSON_1_1,
        &format!("{ACM_TARGET_PREFIX}.CreateAcmeDomainValidation"),
        &Value::Object(request),
    )
    .await?;
    let Some(arn) = reported
        .get(ACME_DOMAIN_VALIDATION_ARN)
        .and_then(Value::as_str)
    else {
        // The create answered 2xx without the ARN its output models. Nothing addresses a
        // domain validation without one, so this is reported as a failure rather than
        // recorded as a resource with an identifier nothing minted.
        return Err(Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!("CreateAcmeDomainValidation answered no {ACME_DOMAIN_VALIDATION_ARN}"),
        });
    };
    Ok(Created {
        physical_resource_id: Some(arn.to_string()),
        attributes: acme_arn_attributes(ACME_DOMAIN_VALIDATION_ARN, arn),
    })
}

/// Delete the domain validation a stack created.
///
/// `DeleteAcmeDomainValidation` is `@idempotent` and its model declares no not-found error: an
/// ARN ACM holds no validation for is already in the state the delete asks for, and ACM
/// answers that call successfully, so there is no not-found code to read here.
pub(super) async fn delete_acme_domain_validation(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    call_json_rpc(
        ctx,
        ACM_SIGNING_NAME,
        region,
        AWS_JSON_1_1,
        &format!("{ACM_TARGET_PREFIX}.DeleteAcmeDomainValidation"),
        &addressed_domain_validation(physical_resource_id),
    )
    .await
    .map(|_| ())
}

/// The validation's configuration as ACM reports it, for drift detection. An ARN ACM no longer
/// holds a validation for (`ResourceNotFoundException`) was deleted.
///
/// Only the members `DescribeAcmeDomainValidation` reports in the SAME shape the type declares
/// them in are reported, because a property the actual document does not carry is not evidence
/// of anything (`super::drift::differs`): the endpoint the validation authorizes and the domain
/// name it validates, each the identical member on both sides. The declared
/// `PrevalidationOptions` is not reported — the record carries the prevalidation ACM applied as
/// `PrevalidationDetails` beside the `PrevalidationType` it resolved to, not the options
/// structure the declaration states — and neither is `Tags`, which that read does not carry at
/// all.
pub(super) async fn describe_acme_domain_validation(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let reported = match call_json_rpc(
        ctx,
        ACM_SIGNING_NAME,
        region,
        AWS_JSON_1_1,
        &format!("{ACM_TARGET_PREFIX}.DescribeAcmeDomainValidation"),
        &addressed_domain_validation(physical_resource_id),
    )
    .await
    {
        Ok(reported) => reported,
        Err(refusal) if refusal.code == RESOURCE_NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let Some(validation) = reported.get("AcmeDomainValidation") else {
        return Ok(Some(Value::Object(Map::new())));
    };
    Ok(Some(reported_as_properties(
        validation,
        &[
            ("AcmeEndpointArn", "AcmeEndpointArn"),
            ("DomainName", "DomainName"),
        ],
    )))
}

/// Apply a changed `AWS::CertificateManager::AcmeDomainValidation` declaration to the
/// validation the stack already has, through `UpdateAcmeDomainValidation`.
///
/// That call takes the `AcmeDomainValidationArn` — this resource's physical id — together with
/// the one property of the type it applies to a live validation, the prevalidation
/// configuration (`smithy_query(operation="UpdateAcmeDomainValidation")`), the identical
/// property on both sides. The call is made only where the new declaration states it
/// differently from the one in force: that call is `@idempotent`, but a change to another
/// property alone is no reason to reach ACM about this one.
///
/// The validation keeps the identity ACM minted — the call answers nothing at all — so the
/// resource's physical id stands and the ARN attributes it publishes are reported off it. The
/// endpoint the validation authorizes and the domain it validates are create-only
/// ([`ACME_DOMAIN_VALIDATION_REPLACEMENT_PROPERTIES`]), which is why a declaration restating
/// either replaces the resource instead of reaching here with a new value for it; the
/// validation's own tags travel separately ([`retag_acme_resource`]).
pub(super) async fn update_acme_domain_validation(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let stated = declared.get(ACME_DOMAIN_VALIDATION_PREVALIDATION);
    if stated != resource.properties.get(ACME_DOMAIN_VALIDATION_PREVALIDATION) {
        // A declaration that no longer states the prevalidation at all asks for no particular
        // configuration, and that call has no way to say that, so there is nothing to put in
        // force and ACM is not asked about it.
        if let Some(prevalidation) = stated {
            let mut request = match addressed_domain_validation(&resource.physical_resource_id) {
                Value::Object(object) => object,
                _ => Map::new(),
            };
            request.insert(
                ACME_DOMAIN_VALIDATION_PREVALIDATION.to_string(),
                prevalidation.clone(),
            );
            call_json_rpc(
                ctx,
                ACM_SIGNING_NAME,
                region,
                AWS_JSON_1_1,
                &format!("{ACM_TARGET_PREFIX}.UpdateAcmeDomainValidation"),
                &Value::Object(request),
            )
            .await?;
        }
    }
    Ok(Created::attributes(acme_arn_attributes(
        ACME_DOMAIN_VALIDATION_ARN,
        &resource.physical_resource_id,
    )))
}

/// One request that addresses a domain validation and carries nothing else: every call of that
/// service on a validation that exists takes its ARN, the update beside the configuration it
/// writes.
fn addressed_domain_validation(arn: &str) -> Value {
    let mut request = Map::new();
    request.insert(
        ACME_DOMAIN_VALIDATION_ARN.to_string(),
        Value::String(arn.to_string()),
    );
    Value::Object(request)
}

// ---------------------------------------------------------------------------
// Applying a CHANGED declaration of one of this service's types
// ---------------------------------------------------------------------------

/// Apply a changed `AWS::CertificateManager::AcmeEndpoint` declaration to the endpoint the
/// stack already has, through `UpdateAcmeEndpoint`.
///
/// That call takes the `AcmeEndpointArn` — this resource's physical id — together with the
/// two properties of the type this provider applies to a live endpoint: `Contact` and
/// `CertificateAuthority` (`smithy_query(operation="UpdateAcmeEndpoint")`), each the
/// identical property on both sides. Only the ones the declaration STATES travel, so a member
/// it leaves out is not sent as an empty value, and the call is made only where the new
/// declaration states one of them differently from the one in force: `UpdateAcmeEndpoint` is
/// `@idempotent`, but a change to another property alone is no reason to reach ACM about
/// these two.
///
/// The endpoint keeps the identity ACM minted — the call answers nothing at all — so the
/// resource's physical id stands and the values it publishes are read off the ENDPOINT
/// ([`acme_endpoint_attributes`]), exactly as the create reports them.
/// `CertificateTags` is no member of that call, and `AuthorizationBehavior` is one this type
/// fixes when the endpoint is made, which is why a declaration restating either replaces the
/// resource ([`super::super::template::replacement_properties`]) instead of reaching here with
/// a new value for it; the endpoint's own tags travel separately ([`retag_acme_resource`]).
pub(super) async fn update_acme_endpoint(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let changed = mapped_members(declared, ACME_ENDPOINT_UPDATE_MEMBERS);
    if changed != mapped_members(&resource.properties, ACME_ENDPOINT_UPDATE_MEMBERS) {
        let mut request = match changed {
            Value::Object(object) => object,
            _ => Map::new(),
        };
        request.insert(
            "AcmeEndpointArn".to_string(),
            Value::String(resource.physical_resource_id.clone()),
        );
        call_json_rpc(
            ctx,
            ACM_SIGNING_NAME,
            region,
            AWS_JSON_1_1,
            &format!("{ACM_TARGET_PREFIX}.UpdateAcmeEndpoint"),
            &Value::Object(request),
        )
        .await?;
    }
    Ok(Created::attributes(
        acme_endpoint_attributes(ctx, region, &resource.physical_resource_id).await?,
    ))
}

/// The member of an endpoint's record that carries the address ACM SERVES it on, which is
/// also the attribute of that name the type publishes (`AcmeEndpoint$EndpointUrl`, "the URL
/// of the ACME endpoint").
///
/// It is ACM's OWN to assign: no member of `CreateAcmeEndpoint` or of `UpdateAcmeEndpoint`
/// carries a URL, so a declaration stating one states a value that reaches nothing
/// ([`super::super::template::read_only_properties`] records it as the type's read-only
/// property) and what the resource publishes is the address that service reports
/// ([`acme_endpoint_attributes`]).
pub(in crate::state) const ACME_ENDPOINT_URL_ATTRIBUTE: &str = "EndpointUrl";

/// The `Fn::GetAtt` values an ACME endpoint publishes, every one of them read off the
/// ENDPOINT ITSELF: the ARN ACM minted ([`acme_arn_attributes`]) and the `EndpointUrl` it
/// serves the endpoint on.
///
/// "Fn::GetAtt returns the value of an attribute from a resource in the template", and the
/// attribute of a value the OWNING SERVICE computes is that service's answer: the endpoint's
/// address is read through `DescribeAcmeEndpoint` — the same read a client makes of it, so
/// the stack publishes the URL an ACME client dialling it really reaches — rather than taken
/// from a property of the same name, which is a value no call of that service accepts. The
/// create and the update of an endpoint both report it, so a deployment of a resource that
/// already exists publishes what the endpoint carries NOW.
///
/// A record that answers no URL at all publishes none, leaving the attribute off rather than
/// reporting an address nothing serves.
pub(super) async fn acme_endpoint_attributes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    arn: &str,
) -> Result<BTreeMap<String, String>, Refusal> {
    let mut attributes = acme_arn_attributes(ACME_ENDPOINT_ARN, arn);
    // Read ON THE CALLER'S BEHALF: the address published for an endpoint is minted for the
    // caller being answered — an ACME client dials the URL as it stands — so the read states
    // the endpoint this stack's caller reached, and the stack publishes the very URL that
    // caller's own `DescribeAcmeEndpoint` answers
    // (`crate::state::provisioning::call_json_rpc_for_the_caller`).
    let reported = crate::state::provisioning::call_json_rpc_for_the_caller(
        ctx,
        ACM_SIGNING_NAME,
        region,
        AWS_JSON_1_1,
        &format!("{ACM_TARGET_PREFIX}.DescribeAcmeEndpoint"),
        &serde_json::json!({ ACME_ENDPOINT_ARN: arn }),
    )
    .await?;
    if let Some(url) = reported
        .get("AcmeEndpoint")
        .and_then(|endpoint| endpoint.get(ACME_ENDPOINT_URL_ATTRIBUTE))
        .and_then(Value::as_str)
        .filter(|url| !url.is_empty())
    {
        attributes.insert(
            ACME_ENDPOINT_URL_ATTRIBUTE.to_string(),
            url.to_string(),
        );
    }
    Ok(attributes)
}

/// The properties of `AWS::CertificateManager::AcmeEndpoint` this provider applies to an
/// endpoint that already exists, spelled identically on both sides and both of them
/// `UpdateAcmeEndpoint`'s own members.
///
/// That call publishes a third member, `AuthorizationBehavior`, which is NOT here: this type
/// fixes that property when the endpoint is made, so a declaration stating it differently asks
/// for another endpoint and is carried out as a replacement
/// ([`super::super::template::replacement_properties`]) rather than sent to that call.
pub(super) const ACME_ENDPOINT_UPDATE_MEMBERS: &[(&str, &str)] = &[
    ("Contact", "Contact"),
    ("CertificateAuthority", "CertificateAuthority"),
];

/// The member an ACME endpoint is addressed by, which is also the ARN attribute the type
/// publishes beside the uniform `Arn` — and the property a declaration NAMES the endpoint it
/// asks for in ([`super::super::template::declared_name_property`] reads it there).
pub(in crate::state) const ACME_ENDPOINT_ARN: &str = "AcmeEndpointArn";

/// Apply a changed `AWS::CertificateManager::Certificate` declaration to the certificate the
/// stack already has.
///
/// The one property of that type a live certificate can be given a new value for is its
/// transparency-logging preference, which is a member of the `Options` structure
/// `UpdateCertificateOptions` takes beside the `CertificateArn` — this resource's physical id
/// (`smithy_query(operation="UpdateCertificateOptions")`). The call is made only where the
/// new declaration states that preference differently from the one in force, so a change to
/// another property alone reaches ACM about nothing.
///
/// Every other property of the type is a member of `RequestCertificate` alone, which is why a
/// declaration restating one replaces the resource
/// ([`super::super::template::replacement_properties`]); the certificate's tags travel
/// separately ([`retag_certificate`]). The certificate keeps the ARN ACM minted, which is what
/// its `Ref` returns, so nothing about its identity moves.
pub(super) async fn update_acm_certificate(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let preference = declared.get(ACM_TRANSPARENCY_LOGGING);
    if preference != resource.properties.get(ACM_TRANSPARENCY_LOGGING) {
        // A declaration that no longer states the preference at all asks for no particular
        // one, and `UpdateCertificateOptions` has no way to say that — its `Options` is
        // required — so there is nothing to put in force and ACM is not asked about it.
        if let Some(preference) = preference {
            let mut options = Map::new();
            options.insert(ACM_TRANSPARENCY_LOGGING.to_string(), preference.clone());
            call_json_rpc(
                ctx,
                ACM_SIGNING_NAME,
                region,
                AWS_JSON_1_1,
                &format!("{ACM_TARGET_PREFIX}.UpdateCertificateOptions"),
                &serde_json::json!({
                    "CertificateArn": resource.physical_resource_id,
                    "Options": Value::Object(options),
                }),
            )
            .await?;
        }
    }
    Ok(Created::default())
}

/// Apply a changed `AWS::CertificateManager::AcmeExternalAccountBinding` declaration to the
/// binding the stack already has.
///
/// ACM publishes no update of a binding, so the only property of the type a change to can
/// reach it is the tag set, which travels separately ([`retag_acme_resource`]): every other
/// property is create-only, and a declaration restating one of them replaces the binding
/// before this arm is reached
/// ([`ACME_EXTERNAL_ACCOUNT_BINDING_REPLACEMENT_PROPERTIES`]). A change this arm IS handed
/// that states one of them differently is therefore one nothing here can carry out, and is
/// reported as not applied rather than as a success that dropped it.
pub(super) async fn update_acme_external_account_binding(
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    let create_only = ACME_EXTERNAL_ACCOUNT_BINDING_REPLACEMENT_PROPERTIES
        .iter()
        .any(|property| declared.get(*property) != resource.properties.get(*property));
    if create_only {
        return Ok(None);
    }
    Ok(Some(Created::attributes(acme_arn_attributes(
        ACME_EXTERNAL_ACCOUNT_BINDING_ARN,
        &resource.physical_resource_id,
    ))))
}

/// The ARN attributes an ACME resource publishes: the uniform `Arn` and the type's own
/// `<Type>Arn` member, both the identity ACM minted for it — which is the resource's physical
/// id — so the create and the update of one report the same pair.
pub(super) fn acme_arn_attributes(member: &str, arn: &str) -> BTreeMap<String, String> {
    [
        ("Arn".to_string(), arn.to_string()),
        (member.to_string(), arn.to_string()),
    ]
    .into_iter()
    .collect()
}

// ---------------------------------------------------------------------------
// The tags a resource of one of this service's types is to end up carrying
// ---------------------------------------------------------------------------

/// Bring the tags of the ACME resource a record names — an endpoint or an external account
/// binding — to the ones this deployment gives it, through ACM's own `TagResource` and
/// `UntagResource`.
///
/// Those are the calls that change the tags of a resource that already EXISTS: the `Tags`
/// member of `CreateAcmeEndpoint` and of `CreateAcmeExternalAccountBinding` applies to the
/// resource that call creates and to no resource that already exists, and neither
/// `UpdateAcmeEndpoint` nor any call on a binding carries a tag at all — so this is where the
/// set either resource is to end up carrying is reconciled.
///
/// The set is the declaration's own `Tags` beside the ones CloudFormation propagates
/// ([`tags_of`]) — the same set the create applied — so a key outside it is one this
/// deployment no longer gives the resource and is removed, and one in it with another value is
/// re-valued. Where the two already agree nothing is called at all, which is what makes this
/// safe to ask on every deployment; a resource ACM no longer holds has no tags to reconcile.
///
/// All three calls address the resource by its ARN, which for either type is the physical id
/// ACM minted.
pub(super) async fn retag_acme_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    if resource.physical_resource_id.is_empty() {
        return Ok(());
    }
    reconcile_acm_tags(
        ctx,
        region,
        &AcmTagCalls {
            resource_member: "ResourceArn",
            list: "ListTagsForResource",
            tag: "TagResource",
            untag: "UntagResource",
            dropped: Dropped::Keys,
        },
        &resource.physical_resource_id,
        &tags_of(declared, propagated),
    )
    .await
}

/// Bring the tags of the certificate a record names to the ones this deployment gives it,
/// through ACM's own `AddTagsToCertificate` and `RemoveTagsFromCertificate`.
///
/// Those are the calls that change the tags of a certificate that already exists —
/// `RequestCertificate`'s own `Tags` list applies to the certificate that call mints, and
/// `UpdateCertificateOptions` carries no tag at all — and both address the certificate by the
/// `CertificateArn` that is this resource's physical id. The arithmetic is the one every
/// re-tagging arm shares ([`tag_delta`]), so a certificate whose tags already agree with the
/// set has nothing called about it.
///
/// `RemoveTagsFromCertificate` takes TAGS rather than keys: "if you do not specify a value,
/// the tag is removed regardless of value", so each key to drop travels as the pair the
/// certificate carries it under.
pub(super) async fn retag_certificate(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    if resource.physical_resource_id.is_empty() {
        return Ok(());
    }
    reconcile_acm_tags(
        ctx,
        region,
        &AcmTagCalls {
            resource_member: "CertificateArn",
            list: "ListTagsForCertificate",
            tag: "AddTagsToCertificate",
            untag: "RemoveTagsFromCertificate",
            dropped: Dropped::Pairs,
        },
        &resource.physical_resource_id,
        &tags_of(declared, propagated),
    )
    .await
}

/// The four calls one of this service's tag reconciliations is made of, and the members they
/// address a resource and name the set to drop by.
///
/// ACM publishes two such triples — the generic `TagResource` / `UntagResource` /
/// `ListTagsForResource` every ACME resource's tags are held by, and the certificate's own
/// `AddTagsToCertificate` / `RemoveTagsFromCertificate` / `ListTagsForCertificate` — which
/// differ in nothing but their names and those two members, so the reconciliation itself is
/// written once ([`reconcile_acm_tags`]).
struct AcmTagCalls {
    /// The member each call addresses the resource by (`ResourceArn`, `CertificateArn`).
    resource_member: &'static str,
    /// The read that reports the tags the resource carries now.
    list: &'static str,
    /// The call that writes a tag onto it.
    tag: &'static str,
    /// The call that takes one away.
    untag: &'static str,
    /// What that call names the set to drop.
    dropped: Dropped,
}

/// How the call that takes a tag AWAY names the set to drop, which is the one way ACM's two
/// untagging calls differ.
#[derive(Debug, Clone, Copy)]
enum Dropped {
    /// A list of KEYS, under `TagKeys` — `UntagResource`'s own member.
    Keys,
    /// The `[{Key, Value}]` list of the PAIRS the resource carries, under `Tags` —
    /// `RemoveTagsFromCertificate` takes tags rather than keys ("if you do not specify a
    /// value, the tag is removed regardless of value").
    Pairs,
}

impl Dropped {
    /// The member that call names the set under.
    fn member(self) -> &'static str {
        match self {
            Self::Keys => "TagKeys",
            Self::Pairs => "Tags",
        }
    }

    /// `removed` as that call takes it, given the pairs the resource carries now.
    fn rendered(self, removed: &[String], held: &[(String, String)]) -> Value {
        match self {
            Self::Keys => tag_keys_as_list(removed),
            Self::Pairs => tags_as_list(
                &held
                    .iter()
                    .filter(|(key, _)| removed.contains(key))
                    .cloned()
                    .collect::<Vec<(String, String)>>(),
                UPPER_CASED_TAG,
            ),
        }
    }
}

/// Bring the tags ACM holds for `arn` to `desired`, through the triple of calls `calls` names.
///
/// The ONE reading of that reconciliation for this service, so two types' arms handed the same
/// answer cannot compare it differently. ACM reports a resource's tags as the `[{Key, Value}]`
/// list a declaration's own `Tags` property is also written as, so one reader serves both
/// sides ([`declared_tags`]); a resource ACM no longer holds (`ResourceNotFoundException`) has
/// no tags to reconcile.
async fn reconcile_acm_tags(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    calls: &AcmTagCalls,
    arn: &str,
    desired: &[(String, String)],
) -> Result<(), Refusal> {
    let addressed = |members: Vec<(String, Value)>| {
        let mut request = Map::new();
        request.insert(
            calls.resource_member.to_string(),
            Value::String(arn.to_string()),
        );
        request.extend(members);
        Value::Object(request)
    };
    let listed = match call_json_rpc(
        ctx,
        ACM_SIGNING_NAME,
        region,
        AWS_JSON_1_1,
        &format!("{ACM_TARGET_PREFIX}.{}", calls.list),
        &addressed(Vec::new()),
    )
    .await
    {
        Ok(listed) => listed,
        Err(refusal) if refusal.code == RESOURCE_NOT_FOUND => return Ok(()),
        Err(refusal) => return Err(refusal),
    };
    let held = declared_tags(&listed);
    let (added, removed) = tag_delta(&held, desired);
    if !added.is_empty() {
        call_json_rpc(
            ctx,
            ACM_SIGNING_NAME,
            region,
            AWS_JSON_1_1,
            &format!("{ACM_TARGET_PREFIX}.{}", calls.tag),
            &addressed(vec![(
                "Tags".to_string(),
                tags_as_list(&added, UPPER_CASED_TAG),
            )]),
        )
        .await?;
    }
    if !removed.is_empty() {
        call_json_rpc(
            ctx,
            ACM_SIGNING_NAME,
            region,
            AWS_JSON_1_1,
            &format!("{ACM_TARGET_PREFIX}.{}", calls.untag),
            &addressed(vec![(
                calls.dropped.member().to_string(),
                calls.dropped.rendered(&removed, &held),
            )]),
        )
        .await?;
    }
    Ok(())
}
