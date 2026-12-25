// SPDX-License-Identifier: CC0-1.0

//! The workload identity templates a collection holds: "a workload identity template under a
//! workload identity provider" (`CreateWorkloadIdentityTemplate`), which is what renders the
//! identifiers a provider issues.
//!
//! A template is SUBORDINATE to the provider it was created under: it "still references it"
//! (`DeleteWorkloadIdentityProvider`), so the reference is stored on the template record and
//! the provider's delete reads it ([`ComAmazonawsIamAwsidentitymanagementv20100508State::workload_identity_templates_under`]).
//! Keeping the reference here, beside the record that holds it, is what stops a create and a
//! delete disagreeing about which provider a template belongs to.
//!
//! The template's ID is minted from the account's own counter and never from its name, since
//! "a template that is deleted and recreated under the same name keeps the ARN but gets a new
//! identifier" (`CreateWorkloadIdentityTemplateResponse$TemplateId`).

#[allow(unused_imports)]
use super::*;

/// The resource type a workload identity template's ARN carries:
/// "arn:aws:iam::o-abc123def4:workload-identity-template/PaymentsFleet"
/// (`CreateWorkloadIdentityTemplateResponse$Arn`).
pub const WORKLOAD_IDENTITY_TEMPLATE_RESOURCE_TYPE: &str = "workload-identity-template";

/// The prefix IAM gives an ACCOUNT-scoped template's id: "IAM prefixes it with AWTA for an
/// account-scoped template" (`CreateWorkloadIdentityTemplateResponse$TemplateId`). `TemplateId`
/// is modelled as `idType` (len 16..128, pattern `^[\w]+$`), which this prefix plus the shared
/// id suffix satisfies.
const ACCOUNT_TEMPLATE_ID_PREFIX: &str = "AWTA";

/// The prefix IAM gives an ORGANIZATION-scoped template's id: "and AWTO for an
/// organization-scoped template". See [`ACCOUNT_TEMPLATE_ID_PREFIX`].
const ORGANIZATION_TEMPLATE_ID_PREFIX: &str = "AWTO";

/// How many workload identity templates one collection may hold.
///
/// AWS's "IAM and STS quotas" page publishes no figure for a workload identity template, so
/// this bound is the emulator's own, for the same reason the provider bound
/// ([`MAX_WORKLOAD_IDENTITY_PROVIDERS`]) is: it is what stops the template map growing without
/// end on repeated creates, and it sits far above any onboarding a caller does by hand. A
/// create past it is refused with the modelled `LimitExceededException`, whose documentation
/// says "the error message describes the limit exceeded".
pub const MAX_WORKLOAD_IDENTITY_TEMPLATES: usize = 500;

/// How IAM refuses the delete of a resource other resources still REFERENCE — the class of
/// blocking dependent that is held by a separate resource of its own, naming the provider's
/// subordinate templates: "a workload identity template that still references it causes
/// DeleteConflictException" (`DeleteWorkloadIdentityProvider`).
///
/// Fixed text, as every sentence of this crate's delete-conflict family is
/// ([`DELETE_CONFLICT_REMOVE_REFERENCED_OBJECTS`]): it names neither the entity, nor the
/// referencing resources, nor how many there are — "the error message describes these
/// entities" is the CLASS, so a client branching on the sentence to delete the children and
/// retry sees one text however many there were.
pub const DELETE_CONFLICT_DELETE_REFERENCING_RESOURCES: &str =
    "Cannot delete entity, must delete the resources that reference it first.";

/// The status a template's delete reports: "the deletion is synchronous, so SUCCEEDED is the
/// only value a response can carry" (`WorkloadIdentityTemplateDeletionStatusType`) — the one
/// entry the enum declares, which
/// [`crate::ops::types::WORKLOAD_IDENTITY_TEMPLATE_DELETION_STATUS_TYPE_VALUES`] records.
pub const WORKLOAD_IDENTITY_TEMPLATE_DELETION_SUCCEEDED: &str = "SUCCEEDED";

/// One persisted workload identity template: what its create supplied, plus what IAM minted
/// for it.
///
/// Held under the template's ARN in
/// [`ComAmazonawsIamAwsidentitymanagementv20100508State::workload_identity_templates`], so the
/// name (which the ARN is derived from) is the template's handle within its collection.
#[derive(Debug, Clone)]
pub struct WorkloadIdentityTemplateRecord {
    /// "The name of the template … the leaf of the template's own resource ARN" (`$Name`),
    /// in the case the creator chose.
    pub name: String,
    /// "The template's immutable identifier, which is distinct from its ARN" (`$TemplateId`),
    /// minted by
    /// [`ComAmazonawsIamAwsidentitymanagementv20100508State::next_workload_identity_template_id`].
    pub template_id: String,
    /// "The resolved scope, so you learn which scope applied even when you omitted the
    /// parameter" (`$ResourceScope`), one of the values `WorkloadIdentityResourceScopeType`
    /// declares.
    pub resource_scope: String,
    /// "The Amazon Resource Name (ARN) of the provider the template was created under"
    /// (`$WorkloadIdentityProviderArn`) — the reference a provider's delete is refused for
    /// while it stands.
    pub workload_identity_provider_arn: String,
    /// "The description of the template. Omitted when none was supplied" (`$Description`).
    pub description: Option<String>,
    /// "The namespace the pattern sits under. Omitted when none was supplied"
    /// (`$PathPrefix`).
    pub path_prefix: Option<String>,
    /// "The pattern that workload identifiers are rendered from" (`$PathPattern`).
    pub path_pattern: String,
    /// "The attestation policy that decides which workloads can be attested through the
    /// template" (`CreateWorkloadIdentityTemplateRequest$AttestationPolicy`), `None` for a
    /// template "created without one", which "admits nothing until a policy is set".
    pub attestation_policy: Option<String>,
    /// "The date and time, in ISO 8601 date-time format, when the template was created"
    /// (`$CreateDate`).
    pub create_date: ::aws_smithy_types::DateTime,
    /// The tags the template carries, sorted by key, or `None` for a template carrying none —
    /// "the tags attached to the template. Omitted when no tags were supplied" (`$Tags`).
    pub tags: Option<Vec<Tag>>,
}

impl WorkloadIdentityTemplateRecord {
    /// The `Description` a response reports for this template: the stored one, or the EMPTY
    /// value for a template created without one.
    ///
    /// `WorkloadIdentityDescriptionType` is modelled len 0..1000, so the empty value is one
    /// the member admits, and a template with no description is reported carrying that rather
    /// than with the element withheld — which is what a reader distinguishing "this template
    /// has no description" from "the description was not reported" reads. The stored record
    /// keeps the absence, so nothing a later writer reads is changed by how it is projected.
    #[must_use]
    pub fn reported_description(&self) -> Option<String> {
        Some(self.description.clone().unwrap_or_default())
    }

    /// The `Tags` a response reports for this template: the stored list, or the EMPTY list for
    /// a template carrying no tags.
    ///
    /// `tagListType` is modelled len 0..50, so the empty list is one the member admits, and it
    /// is reported for the same reason the description above is: tag tooling distinguishes a
    /// template with no tags from a tag set that was not reported at all.
    #[must_use]
    pub fn reported_tags(&self) -> Option<Vec<Tag>> {
        Some(self.tags.clone().unwrap_or_default())
    }
}

/// The ARN of a workload identity template named `name` in the collection `collection`:
/// `arn:aws:iam::<collection>:workload-identity-template/<name>`.
///
/// The name is "the leaf of the template's own resource ARN" (`$Name`), and the collection
/// fills the ARN's account segment — the account id for an account-scoped template, and the
/// organization id for an organization-scoped one, the form the model publishes ("for an
/// ORGANIZATION-scoped template, the account segment of the ARN is the organization ID, for
/// example arn:aws:iam::o-abc123def4:workload-identity-template/PaymentsFleet", `$Arn`). IAM is
/// a global service, so the region segment is empty, exactly as it is for
/// [`workload_identity_provider_arn`].
#[must_use]
pub fn workload_identity_template_arn(collection: &str, name: &str) -> String {
    format!("arn:aws:iam::{collection}:{WORKLOAD_IDENTITY_TEMPLATE_RESOURCE_TYPE}/{name}")
}

/// The message a read addressing an ARN the collection holds no workload identity template
/// under is refused with — the `NoSuchEntityException` message, whose fixed text closes on the
/// ARN the request carried, exactly as the sibling provider's reader words its own
/// ([`workload_identity_provider_not_found`]).
#[must_use]
pub fn workload_identity_template_not_found(arn: &str) -> String {
    format!("WorkloadIdentityTemplate not found for arn {arn}")
}

/// The message a create naming a template name its collection already holds is refused with —
/// the `EntityAlreadyExistsException` message.
///
/// The sentence names the entity by its own resource name — spaced and in title case, never
/// the unspaced API type token — then the attribute that collided and the value the request
/// supplied, the shape [`workload_identity_provider_name_taken`] states the sibling provider's
/// conflict in.
#[must_use]
pub fn workload_identity_template_name_taken(name: &str) -> String {
    format!("{WORKLOAD_IDENTITY_TEMPLATE_ENTITY_NAME} with name {name} already exists.")
}

/// How IAM names a workload identity template inside the sentence of a refusal: its own
/// resource name, spaced and in title case, as [`WORKLOAD_IDENTITY_PROVIDER_ENTITY_NAME`]
/// names the sibling provider.
pub const WORKLOAD_IDENTITY_TEMPLATE_ENTITY_NAME: &str = "Workload Identity Template";

/// The message a create in template definition mode is refused with — the
/// `NoSuchEntityException` message, whose fixed text closes on the ARN the request carried,
/// exactly as this family's other readers word theirs
/// ([`workload_identity_template_not_found`]).
///
/// A template definition is a SERVICE-owned resource — "the service-owned template definition
/// to render from" (`WorkloadIdentityTemplateDefinitionType$TemplateDefinitionArn`) — and this
/// emulator publishes none, so no ARN that member carries resolves to one.
#[must_use]
pub fn workload_identity_template_definition_not_found(arn: &str) -> String {
    format!("WorkloadIdentityTemplateDefinition not found for arn {arn}")
}

/// The message an ORGANIZATION-scoped create referencing an ACCOUNT-scoped provider is refused
/// with — the `InvalidInputException` message.
///
/// "An ORGANIZATION-scoped template must reference an organization-scoped provider"
/// (`CreateWorkloadIdentityTemplateRequest$ResourceScope`), so that pair names a provider the
/// scope cannot be served over, which is "an invalid or out-of-range value … supplied for an
/// input parameter". Fixed text, stated beside the records the pair is read over so every
/// write of a template's scope refuses the same combination with the same sentence.
pub const WORKLOAD_IDENTITY_TEMPLATE_NEEDS_ORGANIZATION_PROVIDER: &str =
    "An ORGANIZATION-scoped workload identity template must reference an organization-scoped \
     workload identity provider.";

impl ComAmazonawsIamAwsidentitymanagementv20100508State {
    /// The id the NEXT workload identity template created at `resource_scope` carries: the
    /// account's counter, spelled with the prefix that scope's templates carry
    /// ([`ACCOUNT_TEMPLATE_ID_PREFIX`], [`ORGANIZATION_TEMPLATE_ID_PREFIX`]).
    ///
    /// ONE counter for both scopes, so no two templates the account ever creates share an id,
    /// and the counter is never wound back: "a template that is deleted and recreated under
    /// the same name keeps the ARN but gets a new identifier" (`$TemplateId`).
    pub fn next_workload_identity_template_id(&mut self, resource_scope: &str) -> String {
        self.workload_identity_template_id_seq += 1;
        let prefix = if resource_scope == WORKLOAD_IDENTITY_SCOPE_ORGANIZATION {
            ORGANIZATION_TEMPLATE_ID_PREFIX
        } else {
            ACCOUNT_TEMPLATE_ID_PREFIX
        };
        unique_id(prefix, self.workload_identity_template_id_seq)
    }

    /// The templates created under the provider at `provider_arn`, in ARN order.
    ///
    /// The subordinate entities of a provider: a template "still references it"
    /// (`DeleteWorkloadIdentityProvider`) through the ARN its own record carries, so the
    /// reference is resolved from the templates rather than from a second list on the
    /// provider — one record of the relationship, which a create fills and a delete clears.
    ///
    /// A READ: nothing is written whichever way it answers.
    pub fn workload_identity_templates_under<'store>(
        &'store self,
        provider_arn: &'store str,
    ) -> impl Iterator<Item = (&'store String, &'store WorkloadIdentityTemplateRecord)> + 'store
    {
        self.workload_identity_templates
            .iter()
            .filter(move |(_, template)| template.workload_identity_provider_arn == provider_arn)
    }

    /// Whether the provider at `provider_arn` still has a subordinate workload identity
    /// template, which is what refuses its delete
    /// ([`DELETE_CONFLICT_DELETE_REFERENCING_RESOURCES`]).
    ///
    /// A READ: nothing is written whichever way it answers.
    #[must_use]
    pub fn has_workload_identity_templates_under(&self, provider_arn: &str) -> bool {
        self.workload_identity_templates_under(provider_arn)
            .next()
            .is_some()
    }
}
