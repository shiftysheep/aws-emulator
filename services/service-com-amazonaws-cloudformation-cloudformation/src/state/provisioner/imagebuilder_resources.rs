// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of the EC2 Image Builder estate: the five
//! `AWS::ImageBuilder::*` types a template declares — the COMPONENT a recipe installs, the
//! CONTAINER RECIPE that describes the image, the INFRASTRUCTURE CONFIGURATION the build runs
//! on, the DISTRIBUTION CONFIGURATION the output is published through and the IMAGE PIPELINE
//! that ties them together. One file of [`super`]'s per-type arms and of its catalogue,
//! dispatched to by its `Provisioner::ImageBuilderResource` variant, which carries which of the
//! five the declaration is ([`Resource`]).
//!
//! Each is created by that service's own call — `CreateComponent`, `CreateContainerRecipe`,
//! `CreateInfrastructureConfiguration`, `CreateDistributionConfiguration`,
//! `CreateImagePipeline` — read back by its own `Get…` and removed by its own `Delete…`, on the
//! `restJson1` wire that service's model declares. So a resource a stack creates is the same
//! resource a client's own call would have created, and that service's own read reports it.
//!
//! The namespace segment is the one CloudFormation's resource reference publishes
//! (`ImageBuilder`), not that model's own `awsService.cloudFormationName` (`Imagebuilder`),
//! because the type is what a template spells.
//!
//! ## What addresses one resource
//!
//! Every call of that service on one of these resources takes its ARN — `GetComponent` the
//! `componentBuildVersionArn`, `GetImagePipeline` the `imagePipelineArn`, and so on — and each
//! type's `Ref` returns that ARN. The ARN is the service's to MINT: it carries a normalized
//! form of the name beside the semantic version and, for a component, the build number that
//! service counted, none of which a naming rule could compute. So the create carries the NAME
//! CloudFormation decided ([`super::super::template::naming_rules`]) and the resource's
//! physical id is the ARN the create answered with
//! ([`super::super::template::identity_is_service_assigned`] names all five types for exactly
//! that), which is what the delete and the drift read address it by.
//!
//! ## What travels onto the call
//!
//! A declared property IS the member of the same name with its initial letter lower-cased, all
//! the way down ([`lower_camel_members_except_data_keys`]): that model spells every member of
//! these creates as the resource type spells the property but for the case, nested structures
//! included, so a declared `Logging: {S3Logs: {S3BucketName}}` is that structure's own
//! `logging: {s3Logs: {s3BucketName}}`. The members whose MAP keys are the caller's own
//! ([`DATA_KEYED_MEMBERS`]) keep their keys, and the one property whose API member is not its
//! own name lower-cased is named in [`RENAMED_PROPERTIES`]. A declared property no arm maps
//! onto the request is REFUSED rather than dropped ([`refuse_unmapped_properties`]), so a stack
//! never reports a resource configured with less than its declaration asked for.
//!
//! The tags CloudFormation gives a resource travel beside the declaration's own as the `tags`
//! MAP of key to value each of those creates takes. Each create also REQUIRES a `clientToken`
//! — an `@idempotencyToken`, no property of any of these types — which is derived from the
//! resource's own computed name ([`client_token`]), so a retry of one deployment's create
//! carries the token its first attempt did.

use super::*;

/// Which of the five EC2 Image Builder resources a declaration is, carried by the one
/// `Provisioner` variant these arms are reached through so the five share one set of arms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resource {
    /// `AWS::ImageBuilder::Component`.
    Component,
    /// `AWS::ImageBuilder::ContainerRecipe`.
    ContainerRecipe,
    /// `AWS::ImageBuilder::InfrastructureConfiguration`.
    InfrastructureConfiguration,
    /// `AWS::ImageBuilder::DistributionConfiguration`.
    DistributionConfiguration,
    /// `AWS::ImageBuilder::ImagePipeline`.
    ImagePipeline,
}

/// The COMPONENT: the build-or-test document "used to build, validate, test, and assess your
/// image", whose build version that service mints an ARN for.
pub(in crate::state) const IMAGEBUILDER_COMPONENT: &str = "AWS::ImageBuilder::Component";

/// The CONTAINER RECIPE: "a document that defines the source image and the components to be
/// applied to the source image to produce the desired configuration for the output container
/// image".
pub(in crate::state) const IMAGEBUILDER_CONTAINER_RECIPE: &str =
    "AWS::ImageBuilder::ContainerRecipe";

/// The INFRASTRUCTURE CONFIGURATION: the Amazon EC2 infrastructure "Image Builder uses to build
/// and test your new image".
pub(in crate::state) const IMAGEBUILDER_INFRASTRUCTURE_CONFIGURATION: &str =
    "AWS::ImageBuilder::InfrastructureConfiguration";

/// The DISTRIBUTION CONFIGURATION: the settings "for your image, including the target Region
/// and the output type".
pub(in crate::state) const IMAGEBUILDER_DISTRIBUTION_CONFIGURATION: &str =
    "AWS::ImageBuilder::DistributionConfiguration";

/// The IMAGE PIPELINE: "the automation configuration for building secure OS images", which
/// names the recipe, the infrastructure and the distribution the build uses.
pub(in crate::state) const IMAGEBUILDER_IMAGE_PIPELINE: &str = "AWS::ImageBuilder::ImagePipeline";

/// Which of the five a resource type is, or `None` for a type that is not one of this family's
/// — the catalogue [`super::provisioner_for`] falls through to.
///
/// The ONE reading of those names, so the registry of recognised types, the naming rules and
/// the provisioning arms cannot disagree about which type is which resource.
pub(in crate::state) fn resource_of(resource_type: &str) -> Option<Resource> {
    match resource_type {
        IMAGEBUILDER_COMPONENT => Some(Resource::Component),
        IMAGEBUILDER_CONTAINER_RECIPE => Some(Resource::ContainerRecipe),
        IMAGEBUILDER_INFRASTRUCTURE_CONFIGURATION => Some(Resource::InfrastructureConfiguration),
        IMAGEBUILDER_DISTRIBUTION_CONFIGURATION => Some(Resource::DistributionConfiguration),
        IMAGEBUILDER_IMAGE_PIPELINE => Some(Resource::ImagePipeline),
        _ => None,
    }
}

/// Every `AWS::ImageBuilder::*` type these arms register, in one list: the catalogue of
/// recognised types ([`crate::state::resource_types`]) is checked against it, so a type this
/// file registers is recognised at submit AND provisioned.
#[cfg(test)]
pub(in crate::state) const EVERY_IMAGEBUILDER_TYPE: &[&str] = &[
    IMAGEBUILDER_COMPONENT,
    IMAGEBUILDER_CONTAINER_RECIPE,
    IMAGEBUILDER_DISTRIBUTION_CONFIGURATION,
    IMAGEBUILDER_IMAGE_PIPELINE,
    IMAGEBUILDER_INFRASTRUCTURE_CONFIGURATION,
];

/// EC2 Image Builder's signing name, from its model (`sigv4Name: imagebuilder`), which speaks
/// `restJson1`.
const IMAGEBUILDER_SIGNING_NAME: &str = "imagebuilder";

/// The error code that service answers for a resource it does not hold
/// (`ResourceNotFoundException`, HTTP 404: "At least one of the resources referenced by your
/// request does not exist"), the refusal its own resource reads and deletes answer.
const IMAGEBUILDER_NOT_FOUND: &str = "ResourceNotFoundException";

/// The error code that service answers for a parameter value it will not take
/// (`InvalidParameterValueException`, HTTP 400: "The value that you provided for the specified
/// parameter is invalid"), the class a provider of one of these types restates
/// ([`parameter_value_restated`]).
const IMAGEBUILDER_INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// The two fixed pieces of the rendering that service's own API words one class of refused
/// parameter value in — the parameter named BARE, then the requirement after a colon
/// (`::service_common::validation_message::invalid_parameter_value`) — read back off such a
/// message to recover the member and the requirement a provider restates.
const INVALID_PARAMETER_VALUE_OPENING: &str = "Invalid parameter value for ";
const INVALID_PARAMETER_VALUE_SEPARATOR: &str = ": ";

/// The property every one of these types publishes its tag set as, and the member every create
/// takes it as: the `tags` MAP of tag key to value ([`tags_as_map`]).
const TAGS_PROPERTY: &str = "Tags";
const TAGS_MEMBER: &str = "tags";

/// The property that names the resource, which is its physical NAME rather than a member these
/// arms copy: it travels as the `name` every create takes.
const NAME_PROPERTY: &str = "Name";
const NAME_MEMBER: &str = "name";

/// The `@idempotencyToken` every one of these creates REQUIRES, and how many characters of a
/// derived token it carries — inside `ClientToken`'s own `@length(min: 1, max: 64)`.
const CLIENT_TOKEN_MEMBER: &str = "clientToken";
const CLIENT_TOKEN_CHARS: usize = 32;

/// The members of these requests whose MAP keys are the CALLER's own rather than modelled
/// member names, so their entries keep the keys the declaration gave them
/// ([`lower_camel_members_except_data_keys`]): the tags an infrastructure configuration puts on
/// the build instances, the tags a distribution puts on the output AMI, and the tags a pipeline
/// puts on the images it produces.
const DATA_KEYED_MEMBERS: &[&str] = &["resourceTags", "amiTags", "imageTags"];

/// The property whose API member is NOT its own name with the initial letter lower-cased: the
/// versioned types publish the version as `Version` while every call of that service takes it
/// as the `semanticVersion` its model spells (`smithy_query(query="operation",
/// operation="CreateComponent")`). Applied to the property the DECLARATION states, the one
/// level the rename holds at: no member inside any of these properties is spelled anything but
/// its own name lower-cased.
const RENAMED_PROPERTIES: &[(&str, &str)] = &[(VERSION_PROPERTY, "semanticVersion")];

/// The property the versioned types publish their semantic version as.
const VERSION_PROPERTY: &str = "Version";

/// Everything one of the five types needs from these arms: the calls that make, read and remove
/// the resource, the member and parameter its ARN travels as, the properties a declaration may
/// state, the attributes it publishes and the properties a reported record carries.
#[derive(Debug, Clone, Copy)]
struct Calls {
    /// That service's own create, and the URI it is bound to (`PUT /CreateComponent`).
    create: &'static str,
    create_uri: &'static str,
    /// The member of that create's answer carrying the ARN it MINTED for the resource, which
    /// becomes the resource's physical id.
    answered_arn: &'static str,
    /// That service's own read of ONE resource, the URI it is bound to, the `@httpQuery`
    /// parameter the ARN travels in and the member of its answer carrying the record.
    read: &'static str,
    read_uri: &'static str,
    identifier_parameter: &'static str,
    read_member: &'static str,
    /// That service's own delete and the URI it is bound to; the identifier travels in the same
    /// parameter the read takes it in.
    delete: &'static str,
    delete_uri: &'static str,
    /// The properties these arms map at all, which is what a declaration may state: a property
    /// the type publishes that no arm here maps is REFUSED rather than dropped
    /// ([`refuse_unmapped_properties`]), so a stack never reports a resource configured with
    /// less than its declaration asked for.
    mapped_properties: &'static [&'static str],
    /// The attributes the type publishes, as `(attribute, member of the answered record)`: each
    /// is read off that service's own report of the resource rather than computed here.
    attributes: &'static [(&'static str, &'static str)],
    /// The scalar properties a reported record carries, as `(property, member)` pairs, for
    /// drift detection.
    reported: &'static [(&'static str, &'static str)],
}

/// The COMPONENT. Every property of the type is a member of `CreateComponent` under the same
/// name with its initial lower-cased, bar the version ([`RENAMED_PROPERTIES`])
/// (`smithy_query(query="operation", operation="CreateComponent")`): the document the component
/// is (`Data` or the `Uri` it is stored at), the platform and OS versions it supports, the two
/// descriptions and the key it is encrypted with.
///
/// `Fn::GetAtt` reads the ARN that service minted for the build version, the component's name,
/// the `Type` it DERIVED from the document ("if the document contains a single phase named
/// test, the component type is TEST. Otherwise, the component type is BUILD") and whether it is
/// `Encrypted` — the last two values only that service can report.
const COMPONENT_CALLS: Calls = Calls {
    create: "CreateComponent",
    create_uri: "/CreateComponent",
    answered_arn: "componentBuildVersionArn",
    read: "GetComponent",
    read_uri: "/GetComponent",
    identifier_parameter: "componentBuildVersionArn",
    read_member: "component",
    delete: "DeleteComponent",
    delete_uri: "/DeleteComponent",
    mapped_properties: &[
        "ChangeDescription",
        "Data",
        "Description",
        "KmsKeyId",
        NAME_PROPERTY,
        "Platform",
        "SupportedOsVersions",
        TAGS_PROPERTY,
        "Uri",
        VERSION_PROPERTY,
    ],
    attributes: &[
        ("Arn", "arn"),
        ("Encrypted", "encrypted"),
        ("Name", "name"),
        ("Type", "type"),
    ],
    reported: &[
        ("ChangeDescription", "changeDescription"),
        ("Description", "description"),
        ("KmsKeyId", "kmsKeyId"),
        ("Name", "name"),
        ("Platform", "platform"),
    ],
};

/// The CONTAINER RECIPE. Its properties are `CreateContainerRecipe`'s own members but for the
/// case and the version ([`RENAMED_PROPERTIES`]), the nested `Components`,
/// `InstanceConfiguration` and `TargetRepository` structures included.
const CONTAINER_RECIPE_CALLS: Calls = Calls {
    create: "CreateContainerRecipe",
    create_uri: "/CreateContainerRecipe",
    answered_arn: "containerRecipeArn",
    read: "GetContainerRecipe",
    read_uri: "/GetContainerRecipe",
    identifier_parameter: "containerRecipeArn",
    read_member: "containerRecipe",
    delete: "DeleteContainerRecipe",
    delete_uri: "/DeleteContainerRecipe",
    mapped_properties: &[
        "Components",
        "ContainerType",
        "Description",
        "DockerfileTemplateData",
        "DockerfileTemplateUri",
        "ImageOsVersionOverride",
        "InstanceConfiguration",
        "KmsKeyId",
        NAME_PROPERTY,
        "ParentImage",
        "PlatformOverride",
        TAGS_PROPERTY,
        "TargetRepository",
        VERSION_PROPERTY,
        "WorkingDirectory",
    ],
    attributes: &[("Arn", "arn"), ("Name", "name")],
    reported: &[
        ("ContainerType", "containerType"),
        ("Description", "description"),
        ("KmsKeyId", "kmsKeyId"),
        ("Name", "name"),
        ("ParentImage", "parentImage"),
        ("WorkingDirectory", "workingDirectory"),
    ],
};

/// The INFRASTRUCTURE CONFIGURATION. Its properties are
/// `CreateInfrastructureConfiguration`'s own members but for the case, the nested `Logging`,
/// `InstanceMetadataOptions` and `Placement` structures included; `ResourceTags` is the map
/// whose keys are the caller's ([`DATA_KEYED_MEMBERS`]).
const INFRASTRUCTURE_CONFIGURATION_CALLS: Calls = Calls {
    create: "CreateInfrastructureConfiguration",
    create_uri: "/CreateInfrastructureConfiguration",
    answered_arn: "infrastructureConfigurationArn",
    read: "GetInfrastructureConfiguration",
    read_uri: "/GetInfrastructureConfiguration",
    identifier_parameter: "infrastructureConfigurationArn",
    read_member: "infrastructureConfiguration",
    delete: "DeleteInfrastructureConfiguration",
    delete_uri: "/DeleteInfrastructureConfiguration",
    mapped_properties: &[
        "Description",
        "InstanceMetadataOptions",
        "InstanceProfileName",
        "InstanceTypes",
        "KeyPair",
        "Logging",
        NAME_PROPERTY,
        "Placement",
        "ResourceTags",
        "SecurityGroupIds",
        "SnsTopicArn",
        "SubnetId",
        TAGS_PROPERTY,
        "TerminateInstanceOnFailure",
    ],
    attributes: &[("Arn", "arn"), ("Name", "name")],
    reported: &[
        ("Description", "description"),
        ("InstanceProfileName", "instanceProfileName"),
        ("KeyPair", "keyPair"),
        ("Name", "name"),
        ("SnsTopicArn", "snsTopicArn"),
        ("SubnetId", "subnetId"),
        ("TerminateInstanceOnFailure", "terminateInstanceOnFailure"),
    ],
};

/// The DISTRIBUTION CONFIGURATION. Its four properties are
/// `CreateDistributionConfiguration`'s own members but for the case; the `AmiTags` inside a
/// distribution is the map whose keys are the caller's ([`DATA_KEYED_MEMBERS`]).
const DISTRIBUTION_CONFIGURATION_CALLS: Calls = Calls {
    create: "CreateDistributionConfiguration",
    create_uri: "/CreateDistributionConfiguration",
    answered_arn: "distributionConfigurationArn",
    read: "GetDistributionConfiguration",
    read_uri: "/GetDistributionConfiguration",
    identifier_parameter: "distributionConfigurationArn",
    read_member: "distributionConfiguration",
    delete: "DeleteDistributionConfiguration",
    delete_uri: "/DeleteDistributionConfiguration",
    mapped_properties: &["Description", "Distributions", NAME_PROPERTY, TAGS_PROPERTY],
    attributes: &[("Arn", "arn"), ("Name", "name")],
    reported: &[("Description", "description"), ("Name", "name")],
};

/// The IMAGE PIPELINE. Its properties are `CreateImagePipeline`'s own members but for the case,
/// the nested `ImageTestsConfiguration`, `ImageScanningConfiguration`, `Schedule` and
/// `Workflows` structures included; `ImageTags` is the map whose keys are the caller's
/// ([`DATA_KEYED_MEMBERS`]).
const IMAGE_PIPELINE_CALLS: Calls = Calls {
    create: "CreateImagePipeline",
    create_uri: "/CreateImagePipeline",
    answered_arn: "imagePipelineArn",
    read: "GetImagePipeline",
    read_uri: "/GetImagePipeline",
    identifier_parameter: "imagePipelineArn",
    read_member: "imagePipeline",
    delete: "DeleteImagePipeline",
    delete_uri: "/DeleteImagePipeline",
    mapped_properties: &[
        "ContainerRecipeArn",
        "Description",
        "DistributionConfigurationArn",
        "EnhancedImageMetadataEnabled",
        "ExecutionRole",
        "ImageRecipeArn",
        "ImageScanningConfiguration",
        "ImageTags",
        "ImageTestsConfiguration",
        "InfrastructureConfigurationArn",
        NAME_PROPERTY,
        "Schedule",
        "Status",
        TAGS_PROPERTY,
        "Workflows",
    ],
    attributes: &[("Arn", "arn"), ("Name", "name")],
    reported: &[
        ("ContainerRecipeArn", "containerRecipeArn"),
        ("Description", "description"),
        ("DistributionConfigurationArn", "distributionConfigurationArn"),
        ("EnhancedImageMetadataEnabled", "enhancedImageMetadataEnabled"),
        ("ExecutionRole", "executionRole"),
        ("ImageRecipeArn", "imageRecipeArn"),
        ("InfrastructureConfigurationArn", "infrastructureConfigurationArn"),
        ("Name", "name"),
        ("Status", "status"),
    ],
};

impl Resource {
    /// The calls, properties and attributes of one of the five types.
    fn calls(self) -> &'static Calls {
        match self {
            Self::Component => &COMPONENT_CALLS,
            Self::ContainerRecipe => &CONTAINER_RECIPE_CALLS,
            Self::InfrastructureConfiguration => &INFRASTRUCTURE_CONFIGURATION_CALLS,
            Self::DistributionConfiguration => &DISTRIBUTION_CONFIGURATION_CALLS,
            Self::ImagePipeline => &IMAGE_PIPELINE_CALLS,
        }
    }
}

/// Create the resource one of these declarations asks for, in EC2 Image Builder — so a client
/// that deployed the stack finds it under that service's own read of the ARN the stack
/// published, rather than holding an ARN nothing created.
///
/// The declaration IS the request, re-cased onto the members that model spells
/// ([`imagebuilder_request`]), with the name CloudFormation decided as the `name` the create
/// takes, the tag set CloudFormation gives the resource beside the declaration's own as the
/// `tags` map, and the `clientToken` the create requires derived from that name. The resource
/// is recorded in the service that OWNS it, so everything the declaration states is resolved
/// there exactly as it is for a client's own call: a semantic version that service refuses, a
/// component a recipe names that does not exist, an instance profile it cannot find and a
/// parent image it does not hold are all that service's refusals, which fail the resource and
/// roll the stack back rather than publishing an ARN for a resource nothing holds.
///
/// What the resource PUBLISHES is read back off that service afterwards ([`held_resource`]):
/// the ARN is the one the create answered with, and the attributes beside it — a component's
/// derived `Type` and its `Encrypted` flag among them — are values only that service can
/// report. A create that answered 2xx without an ARN identifies nothing a client could call
/// the resource by, so it is reported as a failure rather than recorded.
pub(super) async fn create_imagebuilder_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let calls = resource_kind.calls();
    refuse_unmapped_properties(resource, calls.mapped_properties)?;
    let request = imagebuilder_request(resource, propagated)?;
    let answered = call_imagebuilder(
        ctx,
        region,
        calls.create,
        "PUT",
        calls.create_uri,
        Some(&request),
    )
    .await
    .map_err(|refusal| not_found_reported(refusal, resource))?;
    let Some(arn) = answered.get(calls.answered_arn).and_then(scalar_text) else {
        return Err(Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!("{} answered no {}", calls.create, calls.answered_arn),
        });
    };
    let record = held_resource(ctx, region, calls, &arn)
        .await?
        .unwrap_or(Value::Null);
    let mut attributes = reported_attributes(&record, calls.attributes);
    // The ARN the create answered with is the resource's identity whatever the read reports,
    // so it is the one attribute this arm does not take from the record.
    attributes.insert("Arn".to_string(), arn.clone());
    Ok(Created {
        physical_resource_id: Some(arn),
        attributes,
    })
}

/// One declaration as the request that creates it: the name CloudFormation decided under the
/// `name` member, every other declared property under the member that model spells it with —
/// the property with its initial letter lower-cased, all the way down — the tag set the
/// resource carries, and the idempotency token the create requires.
///
/// The `Tags` property does not travel through the re-casing walk: it is a tag MAP whose keys
/// are the caller's, and it is CloudFormation's own tag set that reaches the request
/// ([`tags_of`]) rather than the declaration's alone.
fn imagebuilder_request(
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Value, Refusal> {
    let mut declared_members = Map::new();
    if let Some(properties) = resource.properties.as_object() {
        for (property, value) in properties {
            if property == NAME_PROPERTY || property == TAGS_PROPERTY {
                continue;
            }
            declared_members.insert(renamed_member(property, RENAMED_PROPERTIES), value.clone());
        }
    }
    // Walked as ONE document, so a member whose map keys are the caller's is recognised by the
    // name it travels under ([`DATA_KEYED_MEMBERS`]) wherever it sits. The keys this loop
    // already renamed are left as they are: lower-casing an initial that is already lower is
    // the same name.
    let walked =
        lower_camel_members_except_data_keys(&Value::Object(declared_members), 0, DATA_KEYED_MEMBERS)?;
    let mut request = match walked {
        Value::Object(members) => members,
        _ => Map::new(),
    };
    request.insert(
        NAME_MEMBER.to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    let tags = tags_of(&resource.properties, propagated);
    if !tags.is_empty() {
        // `tags` is modelled `len 1..50`, so an untagged resource carries no map at all rather
        // than an empty one.
        request.insert(TAGS_MEMBER.to_string(), Value::Object(tags_as_map(&tags)));
    }
    request.insert(
        CLIENT_TOKEN_MEMBER.to_string(),
        Value::String(client_token(resource)),
    );
    Ok(Value::Object(request))
}

/// How the resource provider of one of these types reports a call EC2 Image Builder refused as
/// NOT-FOUND: in the resource-provider plugin's own not-found sentence
/// ([`provider_resource_not_found`]), naming the CLOUDFORMATION TYPE the provider manages and
/// the identifier the handler holds for the resource it was asked to create — and carrying
/// nothing of that service's own wording, which names no CloudFormation type at all.
///
/// Judged on the CODE that service answered ([`IMAGEBUILDER_NOT_FOUND`]) and never on its
/// message, which carries the request's own values. Every other refusal is reported as that
/// service worded it, and the code travels untouched either way, so the `HandlerErrorCode`
/// class the event carries is the one the refusal falls in.
fn not_found_reported(refusal: Refusal, resource: &StoredResource) -> Refusal {
    if refusal.code != IMAGEBUILDER_NOT_FOUND {
        return refusal;
    }
    Refusal {
        message: provider_resource_not_found(
            &resource.resource_type,
            &resource.physical_resource_id,
        ),
        code: refusal.code,
    }
}

/// Delete the resource a stack created, by the ARN it was created under — this resource's
/// physical id, which is the identifier every call of that service on it takes.
///
/// A resource that service no longer holds (judged on the error CODE and never on a message,
/// which carries the request's own values) is already in the state the delete asks for.
pub(super) async fn delete_imagebuilder_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let calls = resource_kind.calls();
    let uri = addressed(calls.delete_uri, calls.identifier_parameter, physical_resource_id);
    match call_imagebuilder(ctx, region, calls.delete, "DELETE", &uri, None).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == IMAGEBUILDER_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The resource's configuration as EC2 Image Builder reports it, for drift detection: that
/// service's own read of the ARN the stack published, under the properties the type declares
/// those members as. A resource it no longer holds was deleted, which is what `None` reports.
///
/// The SCALAR members only, which is the position every arm whose property is not a scalar is
/// in ([`super::drift`] documents it): a property the actual document does not carry is no
/// evidence of anything, so the recipe's components, the distributions, the logging
/// configuration and the tags are left out rather than compared against a reading this arm
/// would have to reshape.
pub(super) async fn describe_imagebuilder_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let calls = resource_kind.calls();
    Ok(held_resource(ctx, region, calls, physical_resource_id)
        .await?
        .map(|record| reported_as_properties(&record, calls.reported)))
}

/// The record EC2 Image Builder reports for ONE of these resources, by the ARN it was created
/// under, or `None` where it holds none.
async fn held_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    calls: &Calls,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let uri = addressed(calls.read_uri, calls.identifier_parameter, physical_resource_id);
    match call_imagebuilder(ctx, region, calls.read, "GET", &uri, None).await {
        Ok(answered) => Ok(answered.get(calls.read_member).cloned()),
        Err(refusal) if refusal.code == IMAGEBUILDER_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The URI that addresses ONE resource: the operation's own URI with the identifier in the
/// `@httpQuery` parameter that call binds it to, percent-encoded as a query value is sent.
fn addressed(uri: &str, parameter: &str, identifier: &str) -> String {
    format!("{uri}?{parameter}={}", percent_encoded(identifier))
}

/// The `@idempotencyToken` a create of one of these resources carries: [`CLIENT_TOKEN_CHARS`]
/// characters derived from the resource's own computed name, so a second attempt at one
/// deployment's create carries the token the first one did while two resources never share one.
fn client_token(resource: &StoredResource) -> String {
    crate::state::stable_identifier_digits(&resource.physical_resource_id, CLIENT_TOKEN_CHARS)
}

/// Call one EC2 Image Builder operation in process, on the `restJson1` wire that service
/// publishes, naming the operation so a refusal carries the diagnostic that service's own SDK
/// would raise.
async fn call_imagebuilder(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    method: &'static str,
    uri: &str,
    request: Option<&Value>,
) -> Result<Value, Refusal> {
    call_rest_json_named(
        ctx,
        IMAGEBUILDER_SIGNING_NAME,
        region,
        operation,
        method,
        uri,
        request,
    )
    .await
    .map_err(parameter_value_restated)
}

/// How the resource provider of one of these types reports a PARAMETER VALUE that service
/// refused: in the SENTENCE rendering of a refused parameter value
/// ([`::service_common::validation_message::parameter_value_mismatch`]), naming the member that
/// service named and stating the requirement it stated.
///
/// WHICH rendering such a refusal is reported in is a property of the CALL SITE: that service's
/// own API answers the rendering its own recordings carry for the class — the parameter named
/// bare, then the requirement after a colon — while the reason a stack's failed resource carries
/// is recorded in the sentence rendering, so the provider restates it rather than relaying it.
/// Only the RENDERING changes: the member and the requirement are read back off the two fixed
/// pieces of the rendering the refusal arrived in, so nothing of the request's own values is
/// invented or dropped, and the code travels untouched, which is what decides the
/// `HandlerErrorCode` class the event carries.
///
/// A refusal of any other class, and one of this class that service worded in another rendering,
/// are reported exactly as that service worded them.
fn parameter_value_restated(refusal: Refusal) -> Refusal {
    if refusal.code != IMAGEBUILDER_INVALID_PARAMETER_VALUE {
        return refusal;
    }
    let Some((member, requirement)) = refusal
        .message
        .strip_prefix(INVALID_PARAMETER_VALUE_OPENING)
        .and_then(|rest| rest.split_once(INVALID_PARAMETER_VALUE_SEPARATOR))
    else {
        return refusal;
    };
    Refusal {
        message: ::service_common::validation_message::parameter_value_mismatch(
            member,
            requirement,
        ),
        code: refusal.code,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A type this family registers is a type a template may DECLARE: a registered type the
    /// catalogue of recognised types does not carry would be refused at submit with
    /// "Unrecognized resource types", so no stack could ever reach the arms that provision it.
    #[test]
    fn every_registered_type_is_recognized() {
        for resource_type in EVERY_IMAGEBUILDER_TYPE {
            assert!(
                crate::state::resource_types::is_recognized(resource_type),
                "case {resource_type:?}: expected the catalogue of recognised types to carry \
                 it, it does not"
            );
        }
    }

    /// And it is a type something PROVISIONS: a recognised type with no provisioner would
    /// deploy as declared-only, and a client that deployed it would read nothing back from the
    /// control plane that is supposed to own it.
    #[test]
    fn every_registered_type_has_a_provisioner() {
        for resource_type in EVERY_IMAGEBUILDER_TYPE {
            assert!(
                resource_of(resource_type).is_some()
                    && crate::state::provisioner::provisioner_for(resource_type).is_some(),
                "case {resource_type:?}: expected a provisioner, got none"
            );
        }
    }

    /// Every resource of this family is addressed by the ARN its create answered with, so the
    /// identity in force is the one that service assigned rather than a name any deployment
    /// could recompute.
    #[test]
    fn every_registered_type_has_a_service_assigned_identity() {
        for resource_type in EVERY_IMAGEBUILDER_TYPE {
            assert!(
                crate::state::template::identity_is_service_assigned(resource_type),
                "case {resource_type:?}: expected the identity to be the service's to assign, \
                 it is not"
            );
        }
    }

    /// Every property an arm reports back is one the type publishes, so the configuration drift
    /// compares cannot drift from the mapped list.
    #[test]
    fn reported_properties_are_mapped_properties() {
        for resource_type in EVERY_IMAGEBUILDER_TYPE {
            let calls = resource_of(resource_type)
                .expect("every registered type has a kind")
                .calls();
            for (property, _) in calls.reported {
                assert!(
                    calls.mapped_properties.contains(property),
                    "case {resource_type:?}: expected {property:?} to be a property the type \
                     publishes, the mapped list is {:?}",
                    calls.mapped_properties
                );
            }
        }
    }

    /// A declared property travels as the member that model spells it with — the property with
    /// its initial letter lower-cased, all the way down, and the version under the name that
    /// service's own calls take it by ([`RENAMED_PROPERTIES`]) — while the name CloudFormation
    /// decided travels as `name`, the tag set as the `tags` map and the required idempotency
    /// token beside them. The maps whose keys are the caller's keep those keys.
    ///
    /// The rows differ along what the walk has to do to a declaration: nested structures and a
    /// data-keyed map beside scalars and a list, against a renamed property beside a document
    /// carried as text.
    #[test]
    fn a_declaration_is_sent_as_the_members_that_service_spells() {
        let rows: Vec<(&str, StoredResource, Value)> = vec![
            (
                "nested structures, a list and a data-keyed map",
                declared(
                    IMAGEBUILDER_INFRASTRUCTURE_CONFIGURATION,
                    "build-infrastructure",
                    ::serde_json::json!({
                        "Name": "ignored-by-the-request",
                        "InstanceProfileName": "builder",
                        "InstanceTypes": ["t3.medium"],
                        "Logging": {
                            "S3Logs": {"S3BucketName": "logs", "S3KeyPrefix": "build/"}
                        },
                        "ResourceTags": {"Owner": "Platform", "CostCenter": "4711"},
                        "TerminateInstanceOnFailure": false,
                        "Tags": {"Team": "Images"},
                    }),
                ),
                ::serde_json::json!({
                    "name": "build-infrastructure",
                    "instanceProfileName": "builder",
                    "instanceTypes": ["t3.medium"],
                    "logging": {"s3Logs": {"s3BucketName": "logs", "s3KeyPrefix": "build/"}},
                    "resourceTags": {"Owner": "Platform", "CostCenter": "4711"},
                    "terminateInstanceOnFailure": false,
                    "tags": {"Team": "Images", "Stage": "test"},
                }),
            ),
            (
                "the version renamed and a document carried as text",
                declared(
                    IMAGEBUILDER_COMPONENT,
                    "install-packages",
                    ::serde_json::json!({
                        "Name": "install-packages",
                        "Platform": "Linux",
                        "Version": "1.0.0",
                        "Data": "name: install\nphases:\n  - name: build\n    steps: []\n",
                        "SupportedOsVersions": ["Amazon Linux 2"],
                    }),
                ),
                ::serde_json::json!({
                    "name": "install-packages",
                    "platform": "Linux",
                    "semanticVersion": "1.0.0",
                    "data": "name: install\nphases:\n  - name: build\n    steps: []\n",
                    "supportedOsVersions": ["Amazon Linux 2"],
                    "tags": {"Stage": "test"},
                }),
            ),
        ];

        for (case, resource, mut expected) in rows {
            let request =
                imagebuilder_request(&resource, &[("Stage".to_string(), "test".to_string())])
                    .expect("the document is readable");
            expected.as_object_mut().expect("an object").insert(
                "clientToken".to_string(),
                Value::String(client_token(&resource)),
            );
            assert_eq!(
                request, expected,
                "case {case:?}: expected {expected}, got {request}"
            );
        }
    }

    /// One declared resource, as the deployment records it before its create is made.
    fn declared(resource_type: &str, physical_resource_id: &str, properties: Value) -> StoredResource {
        StoredResource {
            logical_id: "Declared".to_string(),
            resource_type: resource_type.to_string(),
            physical_resource_id: physical_resource_id.to_string(),
            attributes: BTreeMap::new(),
            metadata: None,
            properties,
            materialised: false,
            deletion_policy: None,
            update_replace_policy: None,
        }
    }

    /// One resource is addressed by the `@httpQuery` parameter its own calls bind the ARN to,
    /// percent-encoded as a query value is sent.
    #[test]
    fn a_resource_is_addressed_by_its_arn_in_the_parameter_its_calls_take() {
        let cases: &[(&str, &str)] = &[
            (
                IMAGEBUILDER_COMPONENT,
                "/GetComponent?componentBuildVersionArn=arn%3Aaws%3Aimagebuilder%3A\
                 us-west-2%3A000000000000%3Acomponent%2Finstall%2F1.0.0%2F1",
            ),
            (
                IMAGEBUILDER_IMAGE_PIPELINE,
                "/GetImagePipeline?imagePipelineArn=arn%3Aaws%3Aimagebuilder%3A\
                 us-west-2%3A000000000000%3Acomponent%2Finstall%2F1.0.0%2F1",
            ),
        ];
        let arn = "arn:aws:imagebuilder:us-west-2:000000000000:component/install/1.0.0/1";
        for (resource_type, expected) in cases {
            let calls = resource_of(resource_type)
                .expect("every registered type has a kind")
                .calls();
            let uri = addressed(calls.read_uri, calls.identifier_parameter, arn);
            assert_eq!(
                &uri, expected,
                "case {resource_type:?}: expected {expected:?}, got {uri:?}"
            );
        }
    }

    /// A parameter value that service refused is REPORTED in the sentence rendering, whichever
    /// member it named and whatever requirement it stated, while the refusal of any other class
    /// \u2014 and one worded in the sentence rendering already \u2014 is reported exactly as that service
    /// worded it, with the code untouched either way.
    #[test]
    fn a_refused_parameter_value_is_reported_in_the_sentence_rendering() {
        // (case, the member the refusal names, the requirement it states)
        let refused: &[(&str, &str, &str)] = &[
            (
                "the instance profile a configuration names",
                "instanceProfileName",
                "The provided instance profile does not exist. Please specify a different \
                 instance profile and try again.",
            ),
            (
                "a member of a nested shape, with another requirement",
                "logging.s3Logs.s3BucketName",
                "The provided bucket does not exist.",
            ),
        ];
        for (case, member, requirement) in refused {
            // The rendering that service's own API answers, written by the formatter it words
            // it with, so the reading below cannot drift from it.
            let worded = Refusal {
                code: IMAGEBUILDER_INVALID_PARAMETER_VALUE.to_string(),
                message: ::service_common::validation_message::invalid_parameter_value(
                    member,
                    requirement,
                ),
            };
            let reported = parameter_value_restated(worded);
            let expected =
                ::service_common::validation_message::parameter_value_mismatch(member, requirement);
            assert_eq!(
                reported.message, expected,
                "case {case:?}: expected the reason {expected:?}, got {:?}",
                reported.message
            );
            assert_eq!(
                reported.code, IMAGEBUILDER_INVALID_PARAMETER_VALUE,
                "case {case:?}: expected the code to travel untouched, got {:?}",
                reported.code
            );
        }

        // What is left as that service worded it: another class entirely, and this class in the
        // rendering the provider already reports.
        let untouched: &[(&str, &str, String)] = &[
            (
                "a resource that service does not hold",
                IMAGEBUILDER_NOT_FOUND,
                "Component not found".to_string(),
            ),
            (
                "a parameter value already worded in the sentence rendering",
                IMAGEBUILDER_INVALID_PARAMETER_VALUE,
                ::service_common::validation_message::parameter_value_mismatch(
                    "snsTopicArn",
                    "Topic does not exist",
                ),
            ),
        ];
        for (case, code, message) in untouched {
            let worded = Refusal {
                code: (*code).to_string(),
                message: message.clone(),
            };
            let reported = parameter_value_restated(worded);
            assert_eq!(
                &reported.message, message,
                "case {case:?}: expected the message to travel untouched, got {:?}",
                reported.message
            );
        }
    }
}
