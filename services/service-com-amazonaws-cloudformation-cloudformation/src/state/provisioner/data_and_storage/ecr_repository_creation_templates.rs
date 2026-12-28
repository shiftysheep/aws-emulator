// SPDX-License-Identifier: CC0-1.0

//! The `AWS::ECR::RepositoryCreationTemplate` provider: one REPOSITORY CREATION TEMPLATE of the
//! private Amazon ECR registry, created, re-stated and removed through that registry's own API.
//!
//! A repository creation template is the standing instruction that decides how a repository the
//! registry creates FOR ITSELF is configured — the one a pull through the cache rule of a
//! matching prefix creates, the one a replication creates, the one a push creates
//! (`RCTAppliedFor`: `REPLICATION | PULL_THROUGH_CACHE | CREATE_ON_PUSH`). A stack that reported
//! this resource created while nothing registered the template leaves every such repository
//! configured the registry's own way instead of the template's: no encryption configuration, no
//! lifecycle policy, no resource policy and none of the tags the declaration asked for. So the
//! deployment makes the call, and the stack fails the resource when that registry refuses it (a
//! prefix a template already covers, a key the encryption type does not take).
//!
//! The type's properties are `CreateRepositoryCreationTemplate`'s own members under the names the
//! resource reference publishes, so the declaration reaches that registry as written: `Prefix` is
//! the repository namespace the template applies to — the primary identifier of the type, which
//! makes it this resource's physical id and what its `Ref` returns — and every other property is
//! that call's own member but for its first letter
//! (`smithy_query(query="operation", operation="CreateRepositoryCreationTemplate")`).

use super::*;

/// The resource type this module provisions, as a template spells it.
pub(in crate::state) const ECR_REPOSITORY_CREATION_TEMPLATE: &str =
    "AWS::ECR::RepositoryCreationTemplate";

/// The property naming the repository namespace the template applies to, which is
/// `CreateRepositoryCreationTemplate`'s own `prefix` member and this resource's physical id.
pub(in crate::state) const ECR_TEMPLATE_PREFIX_PROPERTY: &str = "Prefix";
/// The member that prefix travels under, and the one every call addresses a template by.
const ECR_TEMPLATE_PREFIX_MEMBER: &str = "prefix";

/// The scalar properties the type publishes, each against the member the create takes it as.
///
/// The nested documents and the policy texts are not here: an `EncryptionConfiguration` is a
/// structure whose members are mapped one by one ([`TEMPLATE_ENCRYPTION_MEMBERS`]), the two
/// policies are documents a template may spell either as text or as the document itself
/// ([`TEMPLATE_POLICY_MEMBERS`]), and the filter list is a list of structures
/// ([`TEMPLATE_EXCLUSION_FILTER_MEMBERS`]).
const TEMPLATE_SCALAR_MEMBERS: &[(&str, &str)] = &[
    ("AppliedFor", "appliedFor"),
    ("CustomRoleArn", "customRoleArn"),
    ("Description", "description"),
    ("ImageTagMutability", "imageTagMutability"),
    ("ResourceTags", "resourceTags"),
];

/// The members of the `EncryptionConfiguration` the type publishes, as the property each is
/// declared under against the member
/// `EncryptionConfigurationForRepositoryCreationTemplate` spells it
/// (`smithy_query(query="shape", shape="EncryptionConfigurationForRepositoryCreationTemplate")`).
const TEMPLATE_ENCRYPTION_MEMBERS: &[(&str, &str)] =
    &[("EncryptionType", "encryptionType"), ("KmsKey", "kmsKey")];

/// The property the encryption configuration is declared under, against the member it is sent as.
const TEMPLATE_ENCRYPTION_PROPERTY: &str = "EncryptionConfiguration";
/// See [`TEMPLATE_ENCRYPTION_PROPERTY`].
const TEMPLATE_ENCRYPTION_MEMBER: &str = "encryptionConfiguration";

/// The property the exclusion filters are declared under, against the member they are sent as,
/// and the members of one such filter
/// (`smithy_query(query="shape", shape="ImageTagMutabilityExclusionFilter")` — `filter` and
/// `filterType`, both `@required`).
const TEMPLATE_EXCLUSION_FILTERS_PROPERTY: &str = "ImageTagMutabilityExclusionFilters";
/// See [`TEMPLATE_EXCLUSION_FILTERS_PROPERTY`].
const TEMPLATE_EXCLUSION_FILTERS_MEMBER: &str = "imageTagMutabilityExclusionFilters";
/// See [`TEMPLATE_EXCLUSION_FILTERS_PROPERTY`].
const TEMPLATE_EXCLUSION_FILTER_MEMBERS: &[(&str, &str)] =
    &[("Filter", "filter"), ("FilterType", "filterType")];

/// The two policy properties the type publishes, each against the member the call takes it as:
/// documents a template may spell either as text or as the document itself, so each is rendered
/// with the one JSON-to-text rule this catalogue has ([`document_text`]).
const TEMPLATE_POLICY_MEMBERS: &[(&str, &str)] = &[
    ("LifecyclePolicy", "lifecyclePolicy"),
    ("RepositoryPolicy", "repositoryPolicy"),
];

/// The four calls on such a template, as Amazon ECR's own model names them.
const CREATE_REPOSITORY_CREATION_TEMPLATE: &str = "CreateRepositoryCreationTemplate";
const UPDATE_REPOSITORY_CREATION_TEMPLATE: &str = "UpdateRepositoryCreationTemplate";
const DELETE_REPOSITORY_CREATION_TEMPLATE: &str = "DeleteRepositoryCreationTemplate";
const DESCRIBE_REPOSITORY_CREATION_TEMPLATES: &str = "DescribeRepositoryCreationTemplates";

/// The member the create and the update answer the stored template in
/// (`CreateRepositoryCreationTemplateResponse$repositoryCreationTemplate`).
const REPOSITORY_CREATION_TEMPLATE_MEMBER: &str = "repositoryCreationTemplate";

/// The two instants the type publishes as `Fn::GetAtt` attributes, each against the member that
/// registry answers it in: "the date and time, in JavaScript date format, when the repository
/// creation template was created" and when it "was last updated"
/// (`smithy_query(query="shape", shape="RepositoryCreationTemplate")`).
///
/// They are values only that registry can produce — its own clock recorded them — so each is
/// read off the answer rather than computed here.
const TEMPLATE_INSTANT_ATTRIBUTES: &[(&str, &str)] =
    &[("CreatedAt", "createdAt"), ("UpdatedAt", "updatedAt")];

/// The error code that registry answers for a template it does not hold
/// (`TemplateNotFoundException`, the modelled refusal of the update and the delete), which is
/// what says a removal has nothing left to take off.
const TEMPLATE_NOT_FOUND: &str = "TemplateNotFoundException";

/// The member the answers carry the stored templates in
/// (`DescribeRepositoryCreationTemplatesResponse$repositoryCreationTemplates`).
const REPOSITORY_CREATION_TEMPLATES_MEMBER: &str = "repositoryCreationTemplates";

/// Register the repository creation template an `AWS::ECR::RepositoryCreationTemplate` declares,
/// in Amazon ECR itself — so a repository that registry creates under the declared prefix really
/// carries the configuration the template asked for.
///
/// `Err` is that registry's own refusal of the call: a prefix a template already covers, an
/// encryption configuration it will not take, or a policy it cannot read.
pub(crate) async fn create_repository_creation_template(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    let request = template_request(resource, &resource.properties)?;
    let answered = call_ecr(
        ctx,
        region,
        CREATE_REPOSITORY_CREATION_TEMPLATE,
        &request,
    )
    .await?;
    // The template was registered under the prefix CloudFormation decided, which is its primary
    // identifier; what the answer adds are the two instants that registry's own clock recorded
    // for it, which are the attributes the type publishes.
    Ok(Created::attributes(reported_instants(&answered)))
}

/// Apply a CHANGED declaration to the template the stack already registered, through
/// `UpdateRepositoryCreationTemplate` — the one call that changes a template that exists.
///
/// Every property but the prefix is a member of that call, so a changed declaration reaches the
/// template the stack created rather than replacing it; a declaration stating another PREFIX asks
/// for a DIFFERENT template, which the deployment replaces rather than bringing here
/// ([`crate::state::template::name_is_create_only`]).
pub(crate) async fn update_repository_creation_template(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let request = template_request(resource, declared)?;
    let answered = call_ecr(
        ctx,
        region,
        UPDATE_REPOSITORY_CREATION_TEMPLATE,
        &request,
    )
    .await?;
    // The template keeps its prefix, which is its identity and its physical id; the instant that
    // registry recorded for the change is what the update publishes anew.
    Ok(Created::attributes(reported_instants(&answered)))
}

/// The instants that registry's own clock recorded for the template, as the text a published
/// return value carries one as: an awsJson timestamp is a VALUE on the wire while a
/// CloudFormation attribute is text, so each is read as the instant it denotes and rendered at
/// the width that registry documents for the member it came from — "the date and time, in
/// JavaScript date format", which is ISO 8601 with three fractional digits
/// ([`millisecond_instant_text`]) — rather than at the width the wire number happened to round
/// to. A client comparing the attribute the stack published against its own read of the template
/// then reads one instant spelled one way.
///
/// A member that registry does not report contributes no attribute, so the resource keeps what
/// the naming rules computed for it.
fn reported_instants(answered: &Value) -> BTreeMap<String, String> {
    let mut attributes = BTreeMap::new();
    let Some(reported) = answered.get(REPOSITORY_CREATION_TEMPLATE_MEMBER) else {
        return attributes;
    };
    for (attribute, member) in TEMPLATE_INSTANT_ATTRIBUTES {
        if let Some(instant) = reported.get(*member).and_then(millisecond_instant_text) {
            attributes.insert((*attribute).to_string(), instant);
        }
    }
    attributes
}

/// Delete the template a stack registered, addressed by the prefix it was registered under.
///
/// A template that registry no longer holds is already in the state the removal asks for; judged
/// on the CODE and never on a message. The repositories that registry created WHILE the template
/// was in force are repositories of their own and are not touched, exactly as
/// `DeleteRepositoryCreationTemplate` leaves them.
pub(crate) async fn delete_repository_creation_template(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    prefix: &str,
) -> Result<(), Refusal> {
    // A resource whose create never answered holds no prefix, so there is no template to
    // address.
    if prefix.is_empty() {
        return Ok(());
    }
    let request = serde_json::json!({ ECR_TEMPLATE_PREFIX_MEMBER: prefix });
    match call_ecr(
        ctx,
        region,
        DELETE_REPOSITORY_CREATION_TEMPLATE,
        &request,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == TEMPLATE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The registered template as Amazon ECR reports it, for drift detection:
/// `DescribeRepositoryCreationTemplates` narrowed to this template's own prefix, with each member
/// it reports read back under the property that declared it.
///
/// A template that registry no longer holds, and one it reports nothing for, reports nothing
/// here: a member a read does not report is not evidence of anything.
pub(crate) async fn describe_repository_creation_template(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    prefix: &str,
) -> Result<Option<Value>, Refusal> {
    if prefix.is_empty() {
        return Ok(None);
    }
    let request = serde_json::json!({ "prefixes": [prefix] });
    let answered = match call_ecr(
        ctx,
        region,
        DESCRIBE_REPOSITORY_CREATION_TEMPLATES,
        &request,
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == TEMPLATE_NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let Some(held) = answered
        .get(REPOSITORY_CREATION_TEMPLATES_MEMBER)
        .and_then(Value::as_array)
        .and_then(|held| held.first())
    else {
        return Ok(None);
    };
    let mut properties = Map::new();
    let reported = reported_as_properties(held, TEMPLATE_SCALAR_MEMBERS);
    if let Value::Object(reported) = reported {
        properties.extend(reported);
    }
    for (property, member) in TEMPLATE_POLICY_MEMBERS {
        if let Some(value) = held.get(*member).filter(|value| !value.is_null()) {
            properties.insert((*property).to_string(), value.clone());
        }
    }
    if let Some(encryption) = held
        .get(TEMPLATE_ENCRYPTION_MEMBER)
        .filter(|value| !value.is_null())
    {
        properties.insert(
            TEMPLATE_ENCRYPTION_PROPERTY.to_string(),
            reported_as_properties(encryption, TEMPLATE_ENCRYPTION_MEMBERS),
        );
    }
    if let Some(Value::Array(filters)) = held.get(TEMPLATE_EXCLUSION_FILTERS_MEMBER) {
        properties.insert(
            TEMPLATE_EXCLUSION_FILTERS_PROPERTY.to_string(),
            Value::Array(
                filters
                    .iter()
                    .map(|filter| {
                        reported_as_properties(filter, TEMPLATE_EXCLUSION_FILTER_MEMBERS)
                    })
                    .collect(),
            ),
        );
    }
    Ok(Some(Value::Object(properties)))
}

/// The declaration as the request the create and the update both take: every property the type
/// publishes under the member that call takes it as, with the prefix the resource's physical id
/// is rather than the one the declaration spelled — those are the same value, resolved through
/// the template's intrinsics on the way to the physical id.
///
/// A declared property this module does not map is REFUSED rather than dropped, so a template is
/// never reported registered with less than its declaration asked for.
fn template_request(resource: &StoredResource, declared: &Value) -> Result<Value, Refusal> {
    refuse_unmapped_properties_of(&resource.resource_type, declared, &mapped_properties())?;
    if resource.physical_resource_id.is_empty() {
        return Err(Refusal {
            code: INVALID_PROPERTY_CODE.to_string(),
            message: format!(
                "{ECR_REPOSITORY_CREATION_TEMPLATE} requires the \
                 {ECR_TEMPLATE_PREFIX_PROPERTY} property"
            ),
        });
    }
    let mut request = Map::new();
    if let Value::Object(mapped) = mapped_members(declared, TEMPLATE_SCALAR_MEMBERS) {
        request.extend(mapped);
    }
    for (property, member) in TEMPLATE_POLICY_MEMBERS {
        if let Some(text) = declared.get(*property).and_then(document_text) {
            request.insert((*member).to_string(), Value::String(text));
        }
    }
    if let Some(encryption) = declared
        .get(TEMPLATE_ENCRYPTION_PROPERTY)
        .filter(|value| !value.is_null())
    {
        request.insert(
            TEMPLATE_ENCRYPTION_MEMBER.to_string(),
            mapped_members(encryption, TEMPLATE_ENCRYPTION_MEMBERS),
        );
    }
    if let Some(Value::Array(filters)) = declared.get(TEMPLATE_EXCLUSION_FILTERS_PROPERTY) {
        request.insert(
            TEMPLATE_EXCLUSION_FILTERS_MEMBER.to_string(),
            Value::Array(
                filters
                    .iter()
                    .map(|filter| mapped_members(filter, TEMPLATE_EXCLUSION_FILTER_MEMBERS))
                    .collect(),
            ),
        );
    }
    request.insert(
        ECR_TEMPLATE_PREFIX_MEMBER.to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    Ok(Value::Object(request))
}

/// Every property this module maps onto the request, which is every property the type publishes
/// that is not one the registry computes for itself.
fn mapped_properties() -> Vec<&'static str> {
    TEMPLATE_SCALAR_MEMBERS
        .iter()
        .chain(TEMPLATE_POLICY_MEMBERS)
        .map(|(property, _)| *property)
        .chain([
            ECR_TEMPLATE_PREFIX_PROPERTY,
            TEMPLATE_ENCRYPTION_PROPERTY,
            TEMPLATE_EXCLUSION_FILTERS_PROPERTY,
        ])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One resource record carrying `properties` under the physical id `prefix`.
    fn resource(prefix: &str, properties: Value) -> StoredResource {
        StoredResource {
            logical_id: "Template".to_string(),
            resource_type: ECR_REPOSITORY_CREATION_TEMPLATE.to_string(),
            physical_resource_id: prefix.to_string(),
            attributes: ::std::collections::BTreeMap::new(),
            metadata: None,
            properties,
            materialised: false,
            deletion_policy: None,
            update_replace_policy: None,
        }
    }

    /// RULE: every property the type publishes reaches the call under that call's own member
    /// name, with the prefix taken from the resource's physical id.
    ///
    /// The rows differ along what the rule generalises over: the two properties the type requires
    /// alone, a declaration carrying every nested document the type publishes, and a policy
    /// spelled as the document itself rather than as its text.
    #[test]
    fn the_declared_properties_are_carried_under_the_api_member_names() {
        // (case, the declared properties, the members the call must carry)
        let rows: &[(&str, Value, Value)] = &[
            (
                "the two properties the type requires",
                serde_json::json!({
                    "Prefix": "team",
                    "AppliedFor": ["PULL_THROUGH_CACHE"],
                }),
                serde_json::json!({
                    "prefix": "team",
                    "appliedFor": ["PULL_THROUGH_CACHE"],
                }),
            ),
            (
                "every document the type publishes",
                serde_json::json!({
                    "Prefix": "team/sub",
                    "AppliedFor": ["REPLICATION", "CREATE_ON_PUSH"],
                    "Description": "the standing instruction",
                    "ImageTagMutability": "IMMUTABLE",
                    "ImageTagMutabilityExclusionFilters": [
                        {"Filter": "latest", "FilterType": "WILDCARD"},
                    ],
                    "CustomRoleArn": "arn:aws:iam::000000000000:role/ecr-template",
                    "EncryptionConfiguration": {"EncryptionType": "AES256"},
                    "ResourceTags": [{"Key": "team", "Value": "platform"}],
                    "LifecyclePolicy": "{\"rules\":[]}",
                    "RepositoryPolicy": "{\"Version\":\"2012-10-17\"}",
                }),
                serde_json::json!({
                    "prefix": "team/sub",
                    "appliedFor": ["REPLICATION", "CREATE_ON_PUSH"],
                    "description": "the standing instruction",
                    "imageTagMutability": "IMMUTABLE",
                    "imageTagMutabilityExclusionFilters": [
                        {"filter": "latest", "filterType": "WILDCARD"},
                    ],
                    "customRoleArn": "arn:aws:iam::000000000000:role/ecr-template",
                    "encryptionConfiguration": {"encryptionType": "AES256"},
                    "resourceTags": [{"Key": "team", "Value": "platform"}],
                    "lifecyclePolicy": "{\"rules\":[]}",
                    "repositoryPolicy": "{\"Version\":\"2012-10-17\"}",
                }),
            ),
            (
                "a policy spelled as the document itself",
                serde_json::json!({
                    "Prefix": "inline",
                    "AppliedFor": ["CREATE_ON_PUSH"],
                    "RepositoryPolicy": {"Version": "2012-10-17"},
                }),
                serde_json::json!({
                    "prefix": "inline",
                    "appliedFor": ["CREATE_ON_PUSH"],
                    "repositoryPolicy": "{\"Version\":\"2012-10-17\"}",
                }),
            ),
        ];
        for (case, properties, expected) in rows {
            let prefix = properties[ECR_TEMPLATE_PREFIX_PROPERTY]
                .as_str()
                .expect("every row declares its prefix");
            let built = template_request(&resource(prefix, properties.clone()), properties);
            assert_eq!(
                built.as_ref().ok(),
                Some(expected),
                "case {case:?}: expected the call to carry {expected}, got {built:?}"
            );
        }
    }

    /// RULE: the instants this type publishes are rendered at the width that registry documents
    /// for the members they came from — ISO 8601 with THREE fractional digits, whatever the
    /// fraction is.
    ///
    /// The rows differ along what the rule generalises over: the fraction the wire value carries
    /// (none, a tenth, hundredths, thousandths whose last digit is zero, a fraction finer than a
    /// millisecond), whether the answer carried the instant as a number or as text a service
    /// already rendered, and which of the two members it came in.
    #[test]
    fn the_published_instants_keep_three_fractional_digits() {
        // (case, the value the answer carried, the text the attribute must publish)
        let rows: &[(&str, Value, &str)] = &[
            (
                "a whole second",
                serde_json::json!(1_767_000_000.0),
                "2025-12-29T09:20:00.000Z",
            ),
            (
                "a tenth of a second",
                serde_json::json!(1_767_000_000.1),
                "2025-12-29T09:20:00.100Z",
            ),
            (
                "hundredths of a second",
                serde_json::json!(1_767_000_000.07),
                "2025-12-29T09:20:00.070Z",
            ),
            (
                "thousandths whose last digit is zero",
                serde_json::json!(1_767_000_000.72),
                "2025-12-29T09:20:00.720Z",
            ),
            (
                "thousandths of a second",
                serde_json::json!(1_767_000_000.123),
                "2025-12-29T09:20:00.123Z",
            ),
            (
                "a fraction finer than a millisecond",
                serde_json::json!(1_767_000_000.123_456),
                "2025-12-29T09:20:00.123Z",
            ),
            (
                "an instant the answer already rendered as text",
                serde_json::json!("2025-12-29T09:20:00.72Z"),
                "2025-12-29T09:20:00.720Z",
            ),
        ];
        for (case, carried, expected) in rows {
            for (attribute, member) in TEMPLATE_INSTANT_ATTRIBUTES {
                let answered = serde_json::json!({
                    REPOSITORY_CREATION_TEMPLATE_MEMBER: {*member: carried.clone()},
                });
                let published = reported_instants(&answered);
                assert_eq!(
                    published.get(*attribute).map(String::as_str),
                    Some(*expected),
                    "case {case:?} ({attribute}): expected {expected:?}, got {published:?}"
                );
            }
        }

        // A member that registry does not report publishes no attribute at all, so the rows
        // above are about the rendering and not about the attribute always being there.
        let answered = serde_json::json!({REPOSITORY_CREATION_TEMPLATE_MEMBER: {}});
        assert_eq!(
            reported_instants(&answered),
            BTreeMap::new(),
            "case \"an answer reporting no instant\": expected no attribute published"
        );
    }

    /// RULE: a declaration this module cannot apply in full is refused rather than registered
    /// with less than it asked for.
    #[test]
    fn a_declaration_this_module_cannot_apply_is_refused() {
        // (case, the physical id, the declared properties)
        let rows: &[(&str, &str, Value)] = &[
            (
                "a property the type does not publish",
                "team",
                serde_json::json!({
                    "Prefix": "team",
                    "AppliedFor": ["REPLICATION"],
                    "Elsewhere": "x",
                }),
            ),
            (
                "no prefix to register the template under",
                "",
                serde_json::json!({"AppliedFor": ["REPLICATION"]}),
            ),
        ];
        for (case, prefix, properties) in rows {
            let built = template_request(&resource(prefix, properties.clone()), properties);
            assert!(
                built.is_err(),
                "case {case:?}: expected a refusal naming the property, got {built:?}"
            );
        }
    }
}
