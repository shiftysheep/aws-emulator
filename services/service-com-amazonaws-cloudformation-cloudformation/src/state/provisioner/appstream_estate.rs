// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of the Amazon AppStream 2.0 APPLICATION-and-IDENTITY
//! estate: the seven `AWS::AppStream::*` types a template declares beside the fleet, the
//! stack, the stack/fleet association and the image builder that stream it
//! ([`super::appstream_resources`]). One file of [`super`]'s per-type arms and of its
//! catalogue, dispatched to by its `Provisioner::AppStreamEstate` variant, which carries which
//! of the seven the declaration is ([`Resource`]).
//!
//! Each is created by that service's own call — `CreateAppBlock`, `CreateApplication`,
//! `CreateDirectoryConfig`, `CreateEntitlement`, `CreateUser`,
//! `AssociateApplicationToEntitlement`, `BatchAssociateUserStack` — read back by its own
//! `Describe…`/`List…`, changed by its own `Update…` where that service publishes one, and
//! removed by its own `Delete…`/`Disassociate…`, on the awsJson1_1 wire
//! [`super::appstream_resources::call_appstream`] writes. So a resource a stack creates is the
//! same resource a client's own call would have created, and that service's own read reports
//! it.
//!
//! ## What addresses one resource
//!
//! An APP BLOCK and an APPLICATION are each addressed by the ARN that service builds around
//! the name their declaration states: that ARN is what the type's `Ref` returns, what its
//! `Arn` attribute carries, and the handle `DescribeAppBlocks`/`DescribeApplications` take, so
//! it is read off the create's own answer and becomes the resource's physical id.
//!
//! The other five declare no identifier of their own: a DIRECTORY CONFIG is the directory
//! whose name every call on one takes; an ENTITLEMENT is the `(StackName, Name)` pair that
//! service keys one by; a USER is the `(UserName, AuthenticationType)` identity of a pool
//! member; and the two BINDINGS — an application entitled to an entitlement, and a user
//! entitled to a stack — ARE the triples their associate and disassociate calls take. What
//! identifies each is therefore what its declaration states, joined into the composite
//! physical id its `Ref` returns ([`super::super::template::composite_identity_properties`]
//! reads the rows below), so every part of it is a create-only property of the type.
//!
//! ## What travels onto the call
//!
//! A declared property IS the member of the same name: that model spells every member of these
//! calls exactly as the resource type spells the property, nested structures included. A
//! declared property no arm maps onto the request is REFUSED rather than dropped
//! ([`refuse_unmapped_properties`]), so a stack never reports a resource configured with less
//! than its declaration asked for.
//!
//! The tags CloudFormation gives a resource travel beside the declaration's own on the create
//! itself, as the `Tags` MAP of key to value `CreateAppBlock` and `CreateApplication` take.
//! The other five types publish no `Tags` property at all, so there is no tag set for
//! CloudFormation to carry onto any of them.

use super::*;

/// The wire, the not-found code and the provider's own not-found wording are the ones the
/// fleet-and-stack arms beside these already name: one service, one wire and one not-found
/// code, each spelled once.
use super::appstream_resources::{call_appstream, APPSTREAM_NOT_FOUND};

/// Which of the seven Amazon AppStream 2.0 resources a declaration is, carried by the one
/// `Provisioner` variant these arms are reached through so the seven share one set of arms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resource {
    /// `AWS::AppStream::AppBlock`.
    AppBlock,
    /// `AWS::AppStream::Application`.
    Application,
    /// `AWS::AppStream::ApplicationEntitlementAssociation`.
    ApplicationEntitlementAssociation,
    /// `AWS::AppStream::DirectoryConfig`.
    DirectoryConfig,
    /// `AWS::AppStream::Entitlement`.
    Entitlement,
    /// `AWS::AppStream::User`.
    User,
    /// `AWS::AppStream::StackUserAssociation`.
    StackUserAssociation,
}

/// The APP BLOCK: "a WorkSpaces Applications resource that stores the details about the
/// virtual hard disk in an S3 bucket", which an Elastic fleet's applications are served from.
pub(in crate::state) const APPSTREAM_APP_BLOCK: &str = "AWS::AppStream::AppBlock";

/// The APPLICATION: the launch details, icon and display name an Elastic fleet streams, bound
/// to the app block that carries its binaries.
pub(in crate::state) const APPSTREAM_APPLICATION: &str = "AWS::AppStream::Application";

/// The binding of one application TO an entitlement, which
/// `AssociateApplicationToEntitlement` records and
/// `DisassociateApplicationFromEntitlement` removes.
pub(in crate::state) const APPSTREAM_APPLICATION_ENTITLEMENT_ASSOCIATION: &str =
    "AWS::AppStream::ApplicationEntitlementAssociation";

/// The DIRECTORY CONFIG: "the configuration information required to join fleets and image
/// builders to Microsoft Active Directory domains".
pub(in crate::state) const APPSTREAM_DIRECTORY_CONFIG: &str = "AWS::AppStream::DirectoryConfig";

/// The ENTITLEMENT: which of a stack's applications a SAML 2.0 federated user identity is
/// entitled to.
pub(in crate::state) const APPSTREAM_ENTITLEMENT: &str = "AWS::AppStream::Entitlement";

/// The USER: an identity of the account's own user pool.
pub(in crate::state) const APPSTREAM_USER: &str = "AWS::AppStream::User";

/// The binding of one user TO a stack, which `BatchAssociateUserStack` records and
/// `BatchDisassociateUserStack` removes.
pub(in crate::state) const APPSTREAM_STACK_USER_ASSOCIATION: &str =
    "AWS::AppStream::StackUserAssociation";

/// Which of the seven a resource type is, or `None` for a type that is not one of this
/// family's — the catalogue [`super::provisioner_for`] falls through to.
///
/// The ONE reading of those names, so the registry of recognised types, the return values and
/// the provisioning arms cannot disagree about which type is which resource.
pub(in crate::state) fn resource_of(resource_type: &str) -> Option<Resource> {
    match resource_type {
        APPSTREAM_APP_BLOCK => Some(Resource::AppBlock),
        APPSTREAM_APPLICATION => Some(Resource::Application),
        APPSTREAM_APPLICATION_ENTITLEMENT_ASSOCIATION => {
            Some(Resource::ApplicationEntitlementAssociation)
        }
        APPSTREAM_DIRECTORY_CONFIG => Some(Resource::DirectoryConfig),
        APPSTREAM_ENTITLEMENT => Some(Resource::Entitlement),
        APPSTREAM_USER => Some(Resource::User),
        APPSTREAM_STACK_USER_ASSOCIATION => Some(Resource::StackUserAssociation),
        _ => None,
    }
}

/// Every `AWS::AppStream::*` type of this family, in one list: the catalogue of recognised
/// types and the catalogue of the types this emulator publishes return values for are each
/// checked against it, so a type this file registers is recognised at submit AND provisioned.
#[cfg(test)]
pub(in crate::state) const EVERY_APPSTREAM_ESTATE_TYPE: &[&str] = &[
    APPSTREAM_APP_BLOCK,
    APPSTREAM_APPLICATION,
    APPSTREAM_APPLICATION_ENTITLEMENT_ASSOCIATION,
    APPSTREAM_DIRECTORY_CONFIG,
    APPSTREAM_ENTITLEMENT,
    APPSTREAM_USER,
    APPSTREAM_STACK_USER_ASSOCIATION,
];

/// The properties whose values ARE the physical resource id of each type that declares no
/// identifier of its own, in the order they are joined in
/// ([`super::super::template::composite_identity_properties`] reads these rows, and `Ref`
/// returns the joined value).
///
/// A directory config is the ONE directory its name addresses; an entitlement is the stack it
/// is associated with and its own name; a user is the pool identity it is; and each binding IS
/// the triple its associate call takes.
pub(in crate::state) const APPSTREAM_DIRECTORY_CONFIG_IDENTITY: &[&str] = &[DIRECTORY_NAME];
pub(in crate::state) const APPSTREAM_ENTITLEMENT_IDENTITY: &[&str] = &[STACK_NAME, NAME];
pub(in crate::state) const APPSTREAM_USER_IDENTITY: &[&str] = &[USER_NAME, AUTHENTICATION_TYPE];
pub(in crate::state) const APPSTREAM_APPLICATION_ENTITLEMENT_ASSOCIATION_IDENTITY: &[&str] =
    &[STACK_NAME, ENTITLEMENT_NAME, APPLICATION_IDENTIFIER];
pub(in crate::state) const APPSTREAM_STACK_USER_ASSOCIATION_IDENTITY: &[&str] =
    &[STACK_NAME, USER_NAME, AUTHENTICATION_TYPE];

/// The properties these types address one resource by, each spelled exactly as the member of
/// that service's own calls.
const NAME: &str = "Name";
const STACK_NAME: &str = "StackName";
const ENTITLEMENT_NAME: &str = "EntitlementName";
const APPLICATION_IDENTIFIER: &str = "ApplicationIdentifier";
const DIRECTORY_NAME: &str = "DirectoryName";
const USER_NAME: &str = "UserName";
const AUTHENTICATION_TYPE: &str = "AuthenticationType";

/// The property a Directory Config object takes its NAME from, which is neither the type's last
/// segment plus `Name` nor plain `Name`: the naming rules read this row
/// ([`super::super::template`]), so the name the template states and the name these arms send
/// are the same value.
pub(in crate::state) const DIRECTORY_NAME_PROPERTY: &str = DIRECTORY_NAME;

/// The property the two taggable types publish their tag set as, and the member their creates
/// take it as: the `Tags` MAP of tag key to value.
const TAGS_PROPERTY: &str = "Tags";
const TAGS_MEMBER: &str = "Tags";

/// The `Fn::GetAtt` attributes these types publish, spelled as their own schemas do.
pub(in crate::state) const ARN_ATTRIBUTE: &str = "Arn";
pub(in crate::state) const CREATED_TIME_ATTRIBUTE: &str = "CreatedTime";
pub(in crate::state) const LAST_MODIFIED_TIME_ATTRIBUTE: &str = "LastModifiedTime";

/// The ARN namespace Amazon AppStream 2.0 mints its resources under (that model's
/// `awsService.arnNamespace`, which is also its `sigv4Name`), and the `resource-type` segment
/// an app block's and an application's ARN carries before its name.
///
/// Read by the return-value row of either type as well as by these arms, so the ARN a stack
/// publishes before the create has answered and the one that service really built cannot be
/// built differently.
pub(in crate::state) const APPSTREAM_ARN_NAMESPACE: &str = "appstream";
pub(in crate::state) const APP_BLOCK_ARN_PATH: &str = "app-block";
pub(in crate::state) const APPLICATION_ARN_PATH: &str = "application";

/// The member the one batch call of this family carries its items under, and the member of its
/// answer that reports the items it could not apply.
const USER_STACK_ASSOCIATIONS_MEMBER: &str = "UserStackAssociations";
const BATCH_ERRORS_MEMBER: &str = "errors";
const BATCH_ERROR_CODE_MEMBER: &str = "ErrorCode";
const BATCH_ERROR_MESSAGE_MEMBER: &str = "ErrorMessage";

/// The code a refusal this emulator could not place in that service's own error model carries.
const UNPLACED_FAILURE: &str = "InternalFailure";

/// How ONE record is read back out of that service: the call, the members that narrow it, and
/// the member of a reported record whose value tells this resource's apart.
#[derive(Debug, Clone, Copy)]
struct Read {
    /// That service's own read, and the member of its answer carrying the records.
    operation: &'static str,
    record_member: &'static str,
    /// The member the read takes a LIST of identifiers under, for a read addressed by the
    /// resource's own physical id (`DescribeAppBlocks { Arns: [arn] }`).
    identifier_list_member: Option<&'static str>,
    /// The declared properties that narrow the read instead, for a type whose physical id is
    /// composite and so is no value any one member takes.
    narrowing_properties: &'static [&'static str],
    /// The member of a reported record this resource is recognised by, and the declared
    /// property whose value it must carry — `None` where that value is the physical id.
    match_member: &'static str,
    match_property: Option<&'static str>,
}

/// Everything one of the seven types needs from these arms: the calls that make, change, read
/// and remove the resource, the properties that travel onto them, and the attributes the stack
/// publishes for it.
#[derive(Debug, Clone, Copy)]
struct Calls {
    /// That service's own create, and the member of its answer that carries the new record —
    /// `None` for a call that answers no record at all (`CreateUser`, the associates).
    create: &'static str,
    created_member: Option<&'static str>,
    /// The declared properties that ADDRESS one resource: they travel onto the create, the
    /// update and the delete alike, so one reading of the identity serves every call.
    identity_properties: &'static [&'static str],
    /// The further declared properties the create carries.
    create_properties: &'static [&'static str],
    /// The properties these arms map at all, which is what a declaration may state: a property
    /// the type publishes that no arm here maps is REFUSED rather than dropped
    /// ([`refuse_unmapped_properties`]), so a stack never reports a resource configured with
    /// less than its declaration asked for.
    mapped_properties: &'static [&'static str],
    /// Whether the create carries the tag set CloudFormation gives the resource — a type with
    /// no `Tags` property of its own takes none.
    takes_tags: bool,
    /// That service's own update, where it publishes one that reaches a changed declaration,
    /// with the properties it carries beside the identity.
    update: Option<&'static str>,
    update_properties: &'static [&'static str],
    /// That service's own delete.
    delete: &'static str,
    /// How one record is read back.
    read: Read,
    /// The scalar properties a reported record carries, as `(property, member)` pairs, for
    /// drift detection.
    reported: &'static [(&'static str, &'static str)],
    /// The ARN the type publishes, as the member a reported record carries it in: it is both
    /// the `Arn` attribute and the resource's physical id, because that is what this type's
    /// `Ref` returns.
    arn_member: Option<&'static str>,
    /// The ARN the type publishes as an ATTRIBUTE ALONE, as the member a reported record
    /// carries it in — for a type whose identity is the composite its declaration states, so
    /// the ARN is a value the resource HAS rather than the handle it is addressed by, and whose
    /// create answers no record for it to be read off ([`create_appstream_estate_resource`]
    /// reads it back out of that service's own read instead).
    read_arn_member: Option<&'static str>,
    /// The instants the type publishes, as `(member, attribute)` pairs.
    instant_attributes: &'static [(&'static str, &'static str)],
}

/// The APP BLOCK: every property of the type is a member of `CreateAppBlock` under the same
/// name (`smithy_query(query="operation", operation="CreateAppBlock")`), the nested
/// `S3Location` and `ScriptDetails` structures included.
///
/// Amazon AppStream 2.0 publishes no call that changes an app block that exists, so the type
/// has no update: a declaration restating any property asks for a different app block
/// ([`super::super::template::replacement_properties`]).
const APP_BLOCK_CALLS: Calls = Calls {
    create: "CreateAppBlock",
    created_member: Some("AppBlock"),
    identity_properties: &[NAME],
    create_properties: &[
        "Description",
        "DisplayName",
        "PackagingType",
        "PostSetupScriptDetails",
        "SetupScriptDetails",
        "SourceS3Location",
    ],
    mapped_properties: &[
        "Description",
        "DisplayName",
        NAME,
        "PackagingType",
        "PostSetupScriptDetails",
        "SetupScriptDetails",
        "SourceS3Location",
        TAGS_PROPERTY,
    ],
    takes_tags: true,
    update: None,
    update_properties: &[],
    delete: "DeleteAppBlock",
    read: Read {
        operation: "DescribeAppBlocks",
        record_member: "AppBlocks",
        identifier_list_member: Some("Arns"),
        narrowing_properties: &[],
        match_member: "Arn",
        match_property: None,
    },
    reported: &[
        ("Description", "Description"),
        ("DisplayName", "DisplayName"),
        (NAME, NAME),
        ("PackagingType", "PackagingType"),
    ],
    arn_member: Some("Arn"),
    read_arn_member: None,
    instant_attributes: &[("CreatedTime", CREATED_TIME_ATTRIBUTE)],
};

/// The APPLICATION: every property of the type is a member of `CreateApplication` under the
/// same name (`smithy_query(query="operation", operation="CreateApplication")`).
///
/// `AttributesToDelete` is a member of `UpdateApplication` alone — it asks for something to be
/// taken OFF an application that already exists — so the create cannot carry it, and it travels
/// only on the update.
const APPLICATION_CALLS: Calls = Calls {
    create: "CreateApplication",
    created_member: Some("Application"),
    identity_properties: &[NAME],
    create_properties: &[
        "AppBlockArn",
        "Description",
        "DisplayName",
        "IconS3Location",
        "InstanceFamilies",
        "LaunchParameters",
        "LaunchPath",
        "Platforms",
        "WorkingDirectory",
    ],
    mapped_properties: &[
        "AppBlockArn",
        "AttributesToDelete",
        "Description",
        "DisplayName",
        "IconS3Location",
        "InstanceFamilies",
        "LaunchParameters",
        "LaunchPath",
        NAME,
        "Platforms",
        TAGS_PROPERTY,
        "WorkingDirectory",
    ],
    takes_tags: true,
    update: Some("UpdateApplication"),
    update_properties: &[
        "AppBlockArn",
        "AttributesToDelete",
        "Description",
        "DisplayName",
        "IconS3Location",
        "LaunchParameters",
        "LaunchPath",
        "WorkingDirectory",
    ],
    delete: "DeleteApplication",
    read: Read {
        operation: "DescribeApplications",
        record_member: "Applications",
        identifier_list_member: Some("Arns"),
        narrowing_properties: &[],
        match_member: "Arn",
        match_property: None,
    },
    reported: &[
        ("AppBlockArn", "AppBlockArn"),
        ("Description", "Description"),
        ("DisplayName", "DisplayName"),
        ("LaunchParameters", "LaunchParameters"),
        ("LaunchPath", "LaunchPath"),
        (NAME, NAME),
        ("WorkingDirectory", "WorkingDirectory"),
    ],
    arn_member: Some("Arn"),
    read_arn_member: None,
    instant_attributes: &[("CreatedTime", CREATED_TIME_ATTRIBUTE)],
};

/// The DIRECTORY CONFIG: every property of the type is a member of `CreateDirectoryConfig`
/// under the same name, and `UpdateDirectoryConfig` takes every one of them but the
/// `DirectoryName` it addresses the object by — so a changed declaration of the organizational
/// units, the service account or the certificate-based authentication is applied to the object
/// the stack created rather than replacing it.
const DIRECTORY_CONFIG_CALLS: Calls = Calls {
    create: "CreateDirectoryConfig",
    created_member: Some("DirectoryConfig"),
    identity_properties: APPSTREAM_DIRECTORY_CONFIG_IDENTITY,
    create_properties: &[
        "CertificateBasedAuthProperties",
        "OrganizationalUnitDistinguishedNames",
        "ServiceAccountCredentials",
    ],
    mapped_properties: &[
        "CertificateBasedAuthProperties",
        DIRECTORY_NAME,
        "OrganizationalUnitDistinguishedNames",
        "ServiceAccountCredentials",
    ],
    takes_tags: false,
    update: Some("UpdateDirectoryConfig"),
    update_properties: &[
        "CertificateBasedAuthProperties",
        "OrganizationalUnitDistinguishedNames",
        "ServiceAccountCredentials",
    ],
    delete: "DeleteDirectoryConfig",
    read: Read {
        operation: "DescribeDirectoryConfigs",
        record_member: "DirectoryConfigs",
        identifier_list_member: Some("DirectoryNames"),
        narrowing_properties: &[],
        match_member: DIRECTORY_NAME,
        match_property: None,
    },
    reported: &[(DIRECTORY_NAME, DIRECTORY_NAME)],
    arn_member: None,
    read_arn_member: None,
    instant_attributes: &[],
};

/// The ENTITLEMENT: every property of the type is a member of `CreateEntitlement` under the
/// same name, and `UpdateEntitlement` takes the description, the visibility and the attributes
/// beside the `(StackName, Name)` pair it addresses the entitlement by — so a changed
/// declaration of any of those is applied in place.
const ENTITLEMENT_CALLS: Calls = Calls {
    create: "CreateEntitlement",
    created_member: Some("Entitlement"),
    identity_properties: APPSTREAM_ENTITLEMENT_IDENTITY,
    create_properties: &["AppVisibility", "Attributes", "Description"],
    mapped_properties: &[
        "AppVisibility",
        "Attributes",
        "Description",
        NAME,
        STACK_NAME,
    ],
    takes_tags: false,
    update: Some("UpdateEntitlement"),
    update_properties: &["AppVisibility", "Attributes", "Description"],
    delete: "DeleteEntitlement",
    read: Read {
        operation: "DescribeEntitlements",
        record_member: "Entitlements",
        identifier_list_member: None,
        narrowing_properties: APPSTREAM_ENTITLEMENT_IDENTITY,
        match_member: NAME,
        match_property: Some(NAME),
    },
    reported: &[
        ("AppVisibility", "AppVisibility"),
        ("Description", "Description"),
        (NAME, NAME),
        (STACK_NAME, STACK_NAME),
    ],
    arn_member: None,
    read_arn_member: None,
    instant_attributes: &[
        ("CreatedTime", CREATED_TIME_ATTRIBUTE),
        ("LastModifiedTime", LAST_MODIFIED_TIME_ATTRIBUTE),
    ],
};

/// The USER: every property of the type is a member of `CreateUser` under the same name.
/// Amazon AppStream 2.0 publishes no call that changes a pool identity, so the type has no
/// update, and a user is read out of the pool its authentication type names.
///
/// A user IS the `(UserName, AuthenticationType)` identity its declaration states, so that
/// pair is its physical id; the ARN the type publishes as its `Arn` attribute is a value the
/// user HAS, and one only that service can produce. `CreateUser` answers no record at all, so
/// the ARN is read back out of that service's own report of the user
/// ([`Calls::read_arn_member`]) rather than off the create — which is what makes the attribute
/// the SAME string `DescribeUsers` answers for that user.
const USER_CALLS: Calls = Calls {
    create: "CreateUser",
    created_member: None,
    identity_properties: APPSTREAM_USER_IDENTITY,
    create_properties: &["FirstName", "LastName", "MessageAction"],
    mapped_properties: &[
        AUTHENTICATION_TYPE,
        "FirstName",
        "LastName",
        "MessageAction",
        USER_NAME,
    ],
    takes_tags: false,
    update: None,
    update_properties: &[],
    delete: "DeleteUser",
    read: Read {
        operation: "DescribeUsers",
        record_member: "Users",
        identifier_list_member: None,
        narrowing_properties: &[AUTHENTICATION_TYPE],
        match_member: USER_NAME,
        match_property: Some(USER_NAME),
    },
    reported: &[
        (AUTHENTICATION_TYPE, AUTHENTICATION_TYPE),
        ("FirstName", "FirstName"),
        ("LastName", "LastName"),
        (USER_NAME, USER_NAME),
    ],
    arn_member: None,
    read_arn_member: Some("Arn"),
    instant_attributes: &[],
};

/// The binding of an application TO an entitlement: `AssociateApplicationToEntitlement` IS the
/// resource, and the triple it takes is the whole of the type's content, so there is nothing
/// for an update to carry. The binding is read out of the applications that service reports
/// for the entitlement.
const APPLICATION_ENTITLEMENT_ASSOCIATION_CALLS: Calls = Calls {
    create: "AssociateApplicationToEntitlement",
    created_member: None,
    identity_properties: APPSTREAM_APPLICATION_ENTITLEMENT_ASSOCIATION_IDENTITY,
    create_properties: &[],
    mapped_properties: APPSTREAM_APPLICATION_ENTITLEMENT_ASSOCIATION_IDENTITY,
    takes_tags: false,
    update: None,
    update_properties: &[],
    delete: "DisassociateApplicationFromEntitlement",
    read: Read {
        operation: "ListEntitledApplications",
        record_member: "EntitledApplications",
        identifier_list_member: None,
        narrowing_properties: &[STACK_NAME, ENTITLEMENT_NAME],
        match_member: APPLICATION_IDENTIFIER,
        match_property: Some(APPLICATION_IDENTIFIER),
    },
    reported: &[(APPLICATION_IDENTIFIER, APPLICATION_IDENTIFIER)],
    arn_member: None,
    read_arn_member: None,
    instant_attributes: &[],
};

/// The binding of a user TO a stack: `BatchAssociateUserStack` records it and
/// `BatchDisassociateUserStack` removes it, each taking the binding as ONE item of its
/// `UserStackAssociations` list ([`batch_request`]) rather than as members of the request, so
/// those two calls are made by their own arms.
const STACK_USER_ASSOCIATION_CALLS: Calls = Calls {
    create: "BatchAssociateUserStack",
    created_member: None,
    identity_properties: APPSTREAM_STACK_USER_ASSOCIATION_IDENTITY,
    create_properties: &["SendEmailNotification"],
    mapped_properties: &[
        AUTHENTICATION_TYPE,
        "SendEmailNotification",
        STACK_NAME,
        USER_NAME,
    ],
    takes_tags: false,
    update: None,
    update_properties: &[],
    delete: "BatchDisassociateUserStack",
    read: Read {
        operation: "DescribeUserStackAssociations",
        record_member: "UserStackAssociations",
        identifier_list_member: None,
        narrowing_properties: APPSTREAM_STACK_USER_ASSOCIATION_IDENTITY,
        match_member: USER_NAME,
        match_property: Some(USER_NAME),
    },
    reported: &[
        (AUTHENTICATION_TYPE, AUTHENTICATION_TYPE),
        ("SendEmailNotification", "SendEmailNotification"),
        (STACK_NAME, STACK_NAME),
        (USER_NAME, USER_NAME),
    ],
    arn_member: None,
    read_arn_member: None,
    instant_attributes: &[],
};

impl Resource {
    /// The calls, properties and published values of this one type.
    fn calls(self) -> &'static Calls {
        match self {
            Self::AppBlock => &APP_BLOCK_CALLS,
            Self::Application => &APPLICATION_CALLS,
            Self::ApplicationEntitlementAssociation => {
                &APPLICATION_ENTITLEMENT_ASSOCIATION_CALLS
            }
            Self::DirectoryConfig => &DIRECTORY_CONFIG_CALLS,
            Self::Entitlement => &ENTITLEMENT_CALLS,
            Self::User => &USER_CALLS,
            Self::StackUserAssociation => &STACK_USER_ASSOCIATION_CALLS,
        }
    }

    /// Whether this type's calls carry the resource as ONE ITEM of a batch rather than as
    /// members of the request.
    fn is_batched(self) -> bool {
        self == Self::StackUserAssociation
    }
}

/// Create the resource one of these declarations asks for, in Amazon AppStream 2.0 — so a
/// client that deployed the stack finds it in that service's own read under the identity the
/// stack published, rather than holding a handle nothing created.
///
/// The declaration IS the request, with the tag set CloudFormation gives the resource beside
/// the declaration's own sent as the `Tags` map the two taggable creates take. The resource is
/// recorded in the service that OWNS it, so everything the declaration states is resolved there
/// exactly as it is for a client's own call: an app block whose setup script asks for longer
/// than that service allows, a source object it was not granted, an `AppBlockArn` naming no app
/// block, an entitlement naming no stack, a second attribute on one entitlement, a directory
/// name another Directory Config object already holds and a user the pool already has are all
/// that service's refusals, which fail the resource and roll the stack back rather than
/// publishing a handle for a resource nothing holds.
pub(super) async fn create_appstream_estate_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let calls = resource_kind.calls();
    refuse_unmapped_properties(resource, calls.mapped_properties)?;
    let declared = declared_properties(resource);
    let request = if resource_kind.is_batched() {
        batch_request(&declared, calls)
    } else {
        let mut request = Map::new();
        copy_properties(&declared, calls.identity_properties, &mut request);
        copy_properties(&declared, calls.create_properties, &mut request);
        if calls.takes_tags {
            let tags = tags_of(&resource.properties, propagated);
            if !tags.is_empty() {
                // `Tags` is modelled `len 1..50`, so an untagged resource carries no map at
                // all rather than an empty one.
                request.insert(TAGS_MEMBER.to_string(), Value::Object(tags_as_map(&tags)));
            }
        }
        Value::Object(request)
    };
    let answered = call_appstream(ctx, region, calls.create, &request)
        .await
        .map_err(|refusal| entitlement_not_found_reported(refusal, resource_kind, &declared))?;
    refuse_batch_errors(resource_kind, &answered, calls.create)?;
    let mut created = created_resource(calls, &answered)?;
    // The ARN of a type whose create answers no record is read back out of that service's own
    // report of the resource, so the attribute the stack publishes IS the string that
    // service's read answers rather than one computed here ([`Calls::read_arn_member`]). A
    // resource that service does not report yet publishes no ARN rather than a made-up one.
    if let Some(member) = calls.read_arn_member {
        if let Some(arn) = reported_record(ctx, region, calls, resource)
            .await?
            .as_ref()
            .and_then(|record| reported_text(record, member))
        {
            created.attributes.insert(ARN_ATTRIBUTE.to_string(), arn);
        }
    }
    Ok(created)
}

/// Apply a changed declaration to the resource the stack created, through the `Update…` that
/// service publishes for the type — which takes the identity it addresses the resource by with
/// the properties the declaration now states.
///
/// `Ok(None)` is a type that service publishes NO update for whose declaration states a
/// create-only property differently: nothing is asked of it, and the deployment reports the
/// change as not applied rather than as a success that dropped it. Such a type whose TAG SET
/// alone changed reports success, the tags travelling separately
/// ([`retag_appstream_estate_resource`]).
pub(super) async fn update_appstream_estate_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    let calls = resource_kind.calls();
    refuse_unmapped_properties_of(&resource.resource_type, declared, calls.mapped_properties)?;
    let Some(operation) = calls.update else {
        // That service publishes no update of this type, so the only property of it a change
        // to can REACH it is the tag set, which travels separately
        // ([`retag_appstream_estate_resource`]): every other property is create-only, and a
        // declaration restating one replaces the resource before this arm is reached
        // ([`super::super::template::replacement_properties`]). A change this arm IS handed
        // that states one of them differently is one nothing here can carry out, and is
        // reported as not applied rather than as a success that dropped it.
        let create_only_changed =
            crate::state::template::replacement_properties(&resource.resource_type)
                .iter()
                .any(|property| declared.get(*property) != resource.properties.get(*property));
        if create_only_changed {
            return Ok(None);
        }
        return Ok(Some(Created::default()));
    };
    // The identity is read off the record IN FORCE rather than off the new declaration: every
    // part of it is create-only, so a declaration that restated one would have replaced the
    // resource rather than reached this arm.
    let held = declared_properties(resource);
    let mut request = Map::new();
    copy_properties(&held, calls.identity_properties, &mut request);
    if let Some(properties) = declared.as_object() {
        copy_properties(properties, calls.update_properties, &mut request);
    }
    let answered = call_appstream(ctx, region, operation, &Value::Object(request))
        .await
        .map_err(|refusal| entitlement_not_found_reported(refusal, resource_kind, &held))?;
    Ok(Some(created_resource(calls, &answered)?))
}

/// How the resource provider of the APPLICATION/ENTITLEMENT binding reports a call Amazon
/// AppStream 2.0 refused because it holds no such ENTITLEMENT: in the resource-provider
/// plugin's own not-found sentence ([`provider_resource_not_found`]), naming the
/// CloudFormation type of the entitlement the provider reads before it binds anything and the
/// identity that type is addressed by — and carrying nothing of that service's own wording,
/// which states the condition in AppStream's terms and names no CloudFormation type at all.
///
/// Only this binding's provider reads another type's resource that way. Every other refusal,
/// a service-wide not-found among them, is passed on as that service worded it — an
/// application whose `AppBlockArn` names no app block is refused in AppStream's own sentence,
/// which names the app block it searched for — and the code travels untouched either way, so
/// the `HandlerErrorCode` class the event carries is the one the refusal falls in.
///
/// Judged on the CODE that service answered ([`ENTITLEMENT_NOT_FOUND`]) and never on its
/// message, which carries the request's own values.
fn entitlement_not_found_reported(
    refusal: Refusal,
    resource_kind: Resource,
    declared: &Map<String, Value>,
) -> Refusal {
    if refusal.code != ENTITLEMENT_NOT_FOUND
        || resource_kind != Resource::ApplicationEntitlementAssociation
    {
        return refusal;
    }
    // The entitlement the binding names, under the identifier the binding's own handler
    // composes for it: the entitlement's NAME, then the stack it belongs to, joined as
    // CloudFormation joins the parts of a composite identifier. (That is not the order the
    // entitlement TYPE's own `Ref` publishes its identity in, which is the stack first
    // — [`APPSTREAM_ENTITLEMENT_IDENTITY`]: this is the binding's handler reporting what it
    // looked for, not the entitlement reporting itself.)
    let identifier = [
        declared
            .get(ENTITLEMENT_NAME)
            .and_then(scalar_text)
            .unwrap_or_default(),
        declared
            .get(STACK_NAME)
            .and_then(scalar_text)
            .unwrap_or_default(),
    ]
    .join(crate::state::template::COMPOSITE_IDENTITY_SEPARATOR);
    Refusal {
        message: provider_resource_not_found(APPSTREAM_ENTITLEMENT, &identifier),
        code: refusal.code,
    }
}

/// Delete the resource a stack created, by the identity it was created under. A resource that
/// service no longer holds (judged on the error CODE and never on a message, which carries the
/// request's own values) is already in the state the delete asks for.
pub(super) async fn delete_appstream_estate_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let calls = resource_kind.calls();
    let declared = declared_properties(resource);
    let request = if resource_kind.is_batched() {
        batch_request(&declared, calls)
    } else {
        let mut request = Map::new();
        copy_properties(&declared, calls.identity_properties, &mut request);
        Value::Object(request)
    };
    match call_appstream(ctx, region, calls.delete, &request).await {
        Ok(answered) => refuse_batch_errors(resource_kind, &answered, calls.delete),
        Err(refusal) if refusal.code == APPSTREAM_NOT_FOUND => Ok(()),
        Err(refusal) if refusal.code == ENTITLEMENT_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The error code Amazon AppStream 2.0 answers for an entitlement it does not hold
/// (`EntitlementNotFoundException`), which every call that names one is refused with beside
/// the service-wide [`APPSTREAM_NOT_FOUND`] — an entitlement and the applications entitled
/// through it are gone once the entitlement is, which for a delete is the state it asks for.
const ENTITLEMENT_NOT_FOUND: &str = "EntitlementNotFoundException";

/// Bring the tags of the resource a record names to the ones this deployment gives it, through
/// that service's own `TagResource` and `UntagResource`.
///
/// Only an APP BLOCK and an APPLICATION have a tag set at all — each is addressed by the ARN
/// those calls take, which is this resource's physical id — and the other five types publish no
/// `Tags` property, so nothing is asked of that service about any of them.
///
/// The set is the declaration's own `Tags` beside the ones CloudFormation propagates
/// ([`tags_of`]) — the same set the CREATE applied — so a key outside it is one this deployment
/// no longer gives the resource and is removed, and one in it with another value is re-valued.
/// Where the two already agree nothing is called at all, which is what makes this safe to ask on
/// every deployment; a resource that service no longer holds has no tags to reconcile.
pub(super) async fn retag_appstream_estate_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    if resource_kind.calls().arn_member.is_none() {
        return Ok(());
    }
    let mut addressed = Map::new();
    addressed.insert(
        RESOURCE_ARN_MEMBER.to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    let answered = match call_appstream(
        ctx,
        region,
        "ListTagsForResource",
        &Value::Object(addressed.clone()),
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == APPSTREAM_NOT_FOUND => return Ok(()),
        Err(refusal) => return Err(refusal),
    };
    // That read answers the tags as a MAP of key to value, which is the shape its own
    // `TagResource` takes them in too.
    let held = reported_tag_map(&answered, TAGS_MEMBER);
    let desired = tags_of(declared, propagated);
    let (added, removed) = tag_delta(&held, &desired);
    if !added.is_empty() {
        let mut request = addressed.clone();
        request.insert(TAGS_MEMBER.to_string(), Value::Object(tags_as_map(&added)));
        call_appstream(ctx, region, "TagResource", &Value::Object(request)).await?;
    }
    if !removed.is_empty() {
        let mut request = addressed;
        request.insert(
            TAG_KEYS_MEMBER.to_string(),
            Value::Array(removed.into_iter().map(Value::String).collect()),
        );
        call_appstream(ctx, region, "UntagResource", &Value::Object(request)).await?;
    }
    Ok(())
}

/// The members the three tagging calls of that service take: the ARN they address the resource
/// by, and the keys `UntagResource` drops.
const RESOURCE_ARN_MEMBER: &str = "ResourceArn";
const TAG_KEYS_MEMBER: &str = "TagKeys";

/// The resource's configuration as Amazon AppStream 2.0 reports it, for drift detection: that
/// service's own read of the identity the stack published, under the properties the type
/// declares those members as. A resource it no longer holds was deleted, which is what `None`
/// reports.
pub(super) async fn describe_appstream_estate_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let calls = resource_kind.calls();
    Ok(reported_record(ctx, region, calls, resource)
        .await?
        .map(|record| reported_as_properties(&record, calls.reported)))
}

/// The declared property document of the resource as it stands, as the map the copies below
/// read out of.
fn declared_properties(resource: &StoredResource) -> Map<String, Value> {
    resource
        .properties
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new)
}

/// Copy the declared properties `properties` names onto `request`, each under the member of the
/// same name — which is how that model spells every one of them.
fn copy_properties(
    declared: &Map<String, Value>,
    properties: &[&'static str],
    request: &mut Map<String, Value>,
) {
    for property in properties {
        if let Some(value) = declared.get(*property) {
            request.insert((*property).to_string(), value.clone());
        }
    }
}

/// The request a BATCHED call takes: the binding as ONE item of the list that call carries,
/// built from the declaration's own members.
fn batch_request(declared: &Map<String, Value>, calls: &Calls) -> Value {
    let mut item = Map::new();
    copy_properties(declared, calls.identity_properties, &mut item);
    copy_properties(declared, calls.create_properties, &mut item);
    let mut request = Map::new();
    request.insert(
        USER_STACK_ASSOCIATIONS_MEMBER.to_string(),
        Value::Array(vec![Value::Object(item)]),
    );
    Value::Object(request)
}

/// Fail the resource on an item a BATCHED call could not apply.
///
/// A batch answers 2xx and reports what it refused per item, so a success that carried an error
/// for the one item this resource is would publish a binding nothing recorded. The item's own
/// `ErrorCode` and `ErrorMessage` are what that service said about it, so they are reported as
/// the refusal — which fails the resource and rolls the stack back.
fn refuse_batch_errors(
    resource_kind: Resource,
    answered: &Value,
    operation: &str,
) -> Result<(), Refusal> {
    if !resource_kind.is_batched() {
        return Ok(());
    }
    let Some(errors) = answered.get(BATCH_ERRORS_MEMBER).and_then(Value::as_array) else {
        return Ok(());
    };
    let Some(error) = errors.first() else {
        return Ok(());
    };
    Err(Refusal {
        code: reported_text(error, BATCH_ERROR_CODE_MEMBER)
            .unwrap_or_else(|| UNPLACED_FAILURE.to_string()),
        message: reported_text(error, BATCH_ERROR_MESSAGE_MEMBER)
            .unwrap_or_else(|| format!("{operation} did not apply the association")),
    })
}

/// What a create or an update answered, as the resource's identity and published values.
///
/// For a type whose `Ref` returns the ARN that service built, that ARN is the physical id — the
/// handle every later call on the resource takes — and a record carrying none is a FAILED create
/// rather than a created resource, since nothing could address it. For every other type the
/// identity is already what the declaration states, so only the attributes are reported.
fn created_resource(calls: &Calls, answered: &Value) -> Result<Created, Refusal> {
    let record = match calls.created_member {
        Some(member) => answered.get(member).cloned().unwrap_or(Value::Null),
        None => Value::Null,
    };
    let mut attributes = BTreeMap::new();
    for (member, attribute) in calls.instant_attributes {
        if let Some(instant) = record.get(*member).and_then(instant_text) {
            attributes.insert((*attribute).to_string(), instant);
        }
    }
    let Some(arn_member) = calls.arn_member else {
        return Ok(Created::attributes(attributes));
    };
    let Some(arn) = reported_text(&record, arn_member) else {
        return Err(Refusal {
            code: UNPLACED_FAILURE.to_string(),
            message: format!(
                "{} answered no {arn_member} for the resource it created",
                calls.create
            ),
        });
    };
    attributes.insert(ARN_ATTRIBUTE.to_string(), arn.clone());
    Ok(Created {
        physical_resource_id: Some(arn),
        attributes,
    })
}

/// The record Amazon AppStream 2.0 reports for ONE of these resources, or `None` where it holds
/// none.
///
/// A read addressed by the resource's own physical id takes it as the one-entry list that read
/// publishes; a read of a type with a composite identity is narrowed by the declaration's own
/// members instead, and the record whose `match_member` carries the declared value is this
/// resource's. The request names no `MaxResults`, which is what makes one answer the whole set
/// for a single identity.
async fn reported_record(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    calls: &Calls,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let declared = declared_properties(resource);
    let mut request = Map::new();
    match calls.read.identifier_list_member {
        Some(member) => {
            request.insert(
                member.to_string(),
                Value::Array(vec![Value::String(resource.physical_resource_id.clone())]),
            );
        }
        None => copy_properties(&declared, calls.read.narrowing_properties, &mut request),
    }
    let answered = match call_appstream(
        ctx,
        region,
        calls.read.operation,
        &Value::Object(request),
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal)
            if refusal.code == APPSTREAM_NOT_FOUND || refusal.code == ENTITLEMENT_NOT_FOUND =>
        {
            return Ok(None)
        }
        Err(refusal) => return Err(refusal),
    };
    // What the record has to carry to be this resource's: the physical id for a read addressed
    // by it, and the declared value of the matching property otherwise.
    let wanted = match calls.read.match_property {
        Some(property) => match declared.get(property).and_then(scalar_text) {
            Some(value) => value,
            None => return Ok(None),
        },
        None => resource.physical_resource_id.clone(),
    };
    Ok(answered
        .get(calls.read.record_member)
        .and_then(Value::as_array)
        .and_then(|records| {
            records
                .iter()
                .find(|record| {
                    reported_text(record, calls.read.match_member).as_deref()
                        == Some(wanted.as_str())
                })
                .cloned()
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A type this family registers is a type a template may DECLARE: a registered type the
    /// catalogue of recognised types does not carry would be refused at submit with
    /// "Unrecognized resource types", so no stack could ever reach the arms that provision it.
    #[test]
    fn every_registered_type_is_recognized() {
        for resource_type in EVERY_APPSTREAM_ESTATE_TYPE {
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
        for resource_type in EVERY_APPSTREAM_ESTATE_TYPE {
            assert!(
                resource_of(resource_type).is_some()
                    && crate::state::provisioner::provisioner_for(resource_type).is_some(),
                "case {resource_type:?}: expected a provisioner, got none"
            );
        }
    }

    /// Every property an arm maps onto a call, and every attribute it publishes, is one the
    /// type declares — so the request a declaration builds and the values the stack publishes
    /// cannot drift from the catalogue.
    #[test]
    fn mapped_properties_and_attributes_match_the_catalogue() {
        for resource_type in EVERY_APPSTREAM_ESTATE_TYPE {
            let resource_kind =
                resource_of(resource_type).expect("every registered type has a kind");
            let calls = resource_kind.calls();
            let mapped = calls
                .identity_properties
                .iter()
                .chain(calls.create_properties)
                .chain(calls.update_properties)
                .chain(calls.read.narrowing_properties)
                .chain(calls.reported.iter().map(|(property, _)| property));
            for property in mapped {
                assert!(
                    calls.mapped_properties.contains(property),
                    "case {resource_type:?}: expected {property:?} to be a property the type \
                     publishes, the mapped list is {:?}",
                    calls.mapped_properties
                );
            }
            let published = crate::state::template::published_attribute_names(resource_type);
            let mut expected: Vec<&str> = calls
                .instant_attributes
                .iter()
                .map(|(_, attribute)| *attribute)
                .collect();
            if calls.arn_member.is_some() || calls.read_arn_member.is_some() {
                expected.push(ARN_ATTRIBUTE);
            }
            expected.sort_unstable();
            let mut published: Vec<&str> = published.to_vec();
            published.sort_unstable();
            assert_eq!(
                published, expected,
                "case {resource_type:?}: expected the published return values {expected:?}, \
                 the catalogue holds {published:?}"
            );
        }
    }

    /// And the composite identity each row names is the one the template layer reads, so the
    /// physical id a `Ref` returns and the request these arms build cannot disagree about what
    /// identifies the resource.
    #[test]
    fn composite_identities_are_the_declared_identity_properties() {
        for resource_type in EVERY_APPSTREAM_ESTATE_TYPE {
            let resource_kind =
                resource_of(resource_type).expect("every registered type has a kind");
            let calls = resource_kind.calls();
            let catalogued = crate::state::template::composite_identity_properties(resource_type);
            if calls.arn_member.is_some() {
                assert!(
                    catalogued.is_empty(),
                    "case {resource_type:?}: expected a type addressed by its ARN to have no \
                     composite identity, the catalogue holds {catalogued:?}"
                );
                continue;
            }
            assert_eq!(
                catalogued, calls.identity_properties,
                "case {resource_type:?}: expected the composite identity \
                 {:?}, the catalogue holds {catalogued:?}",
                calls.identity_properties
            );
        }
    }
}
