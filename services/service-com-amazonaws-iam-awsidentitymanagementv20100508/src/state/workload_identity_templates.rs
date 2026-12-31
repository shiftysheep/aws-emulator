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
/// under is refused with — the `NoSuchEntityException` message.
///
/// IAM states an absent entity as `The <Entity> with name <name> cannot be found.`: the
/// entity's own resource name, spaced and in title case
/// ([`WORKLOAD_IDENTITY_TEMPLATE_ENTITY_NAME`]), then the NAME of the resource the request
/// addressed and a closing period — the form this service's other absent-entity refusals are
/// worded in (`The role with name … cannot be found.`, `The Server Certificate with name …
/// cannot be found.`). The name is read off the ARN the request carried
/// ([`workload_identity_template_name_addressed`]), so the sentence carries nothing of the
/// collection the ARN names — which is environment-specific — and nothing of the ARN's form.
#[must_use]
pub fn workload_identity_template_not_found(arn: &str) -> String {
    let name = workload_identity_template_name_addressed(arn);
    format!("The {WORKLOAD_IDENTITY_TEMPLATE_ENTITY_NAME} with name {name} cannot be found.")
}

/// The message a call addressing the ATTESTATION POLICY of a template the collection DOES hold,
/// which carries no policy, is refused with — the `NoSuchEntityException` message.
///
/// "NoSuchEntityException covers both a template that does not exist and a template that holds
/// no policy" (`GetWorkloadIdentityTemplateAttestationPolicy`): the two are one code but not one
/// sentence, since a refusal names the entity that is missing and here the template was
/// resolved — the policy is what is not there. So the sentence is FIXED text naming the policy,
/// carrying nothing of the template it was asked for: a caller told the policy is absent
/// attaches one, where a caller told the template is absent
/// ([`workload_identity_template_not_found`]) creates a template that already exists.
pub const WORKLOAD_IDENTITY_TEMPLATE_HAS_NO_ATTESTATION_POLICY: &str =
    "This Workload Identity Template has no attestation policy attached.";

/// The template NAME the ARN `arn` addresses: the leaf of its resource part, since the name is
/// "the leaf of the template's own resource ARN" (`$Name`) and
/// [`workload_identity_template_arn`] is what put it there.
///
/// A value carrying no resource part at all is its own leaf: there is no name to read out of
/// it, and the refusal still states the value the request addressed rather than nothing.
#[must_use]
pub fn workload_identity_template_name_addressed(arn: &str) -> &str {
    arn.rsplit_once('/').map_or(arn, |(_, name)| name)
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
/// `NoSuchEntityException` message, whose fixed text closes on the ARN the request carried.
///
/// A template definition is a SERVICE-owned resource — "the service-owned template definition
/// to render from" (`WorkloadIdentityTemplateDefinitionType$TemplateDefinitionArn`) — and this
/// emulator publishes none, so no ARN that member carries resolves to one. It is addressed by
/// an ARN whose resource part is the service's own path rather than a name in the caller's
/// collection, so it is worded around that ARN, the way this service words its other
/// ARN-addressed absences (`OpenId connect Provider … cannot be found.`, `Role Template …
/// cannot be found.`) and unlike the per-NAME sentence a template's own absence carries
/// ([`workload_identity_template_not_found`]).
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

/// The characters a PLACEHOLDER segment's attestation context key is written in:
/// `[A-Za-z0-9:/._-]`, the class `WorkloadIdentityTemplatePathPatternType`'s pattern puts
/// inside the braces. It carries the slash, because "a placeholder can contain slashes of its
/// own" (that shape's documentation).
fn is_path_pattern_placeholder_character(character: char) -> bool {
    character.is_ascii_alphanumeric() || matches!(character, ':' | '/' | '.' | '_' | '-')
}

/// The characters a LITERAL segment is written in: `[A-Za-z0-9._-]`, the class that same
/// pattern puts outside the braces. Narrower than the placeholder's: a literal carries no
/// colon, and no slash, since the slash is what delimits one segment from the next.
fn is_path_pattern_literal_character(character: char) -> bool {
    character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-')
}

/// A literal segment that names the current directory, which the published form forbids —
/// the first of the two the pattern's `(?!\.{1,2}(?:/|$))` lookahead rules out.
const PATH_PATTERN_SELF_SEGMENT: &str = ".";

/// A literal segment that names the parent directory, the second of them.
const PATH_PATTERN_PARENT_SEGMENT: &str = "..";

/// Whether `path_pattern` is in the published form of
/// `WorkloadIdentityTemplatePathPatternType`: "slash-delimited segments with no leading slash,
/// no trailing slash and no empty segment. Each segment is either a plain literal or exactly
/// one whole placeholder, never a mix of the two, and at least one placeholder is required. A
/// placeholder is an attestation context key wrapped in braces" (that shape's documentation,
/// which is the prose of its pattern), with a literal segment that is `.` or `..` ruled out.
///
/// Read HERE rather than by the model-level constraint walk for the reason the account
/// alias's form is ([`is_account_alias_shape`]): that pattern's "at least one brace" and "not
/// a dot segment" clauses are lookaheads, which the walk's regex engine does not compile — and
/// a pattern it cannot compile is treated as satisfied — so the FORM half of this member
/// reaches no model-level check at all and a pattern outside it would otherwise be stored.
/// The member's declared LENGTH is taken by that walk, which runs before any handler, so the
/// bound is not restated here; the shortest value this predicate admits (one single-character
/// placeholder) is the shortest the bound admits too.
///
/// Segments are read left to right rather than by splitting on the slash, because a
/// placeholder may carry slashes of its own: "you cannot find the number of segments in a
/// pattern by splitting the value on the slash character".
#[must_use]
pub fn is_workload_identity_template_path_pattern(path_pattern: &str) -> bool {
    // "At least one placeholder is required", which the pattern states as a lookahead for an
    // opening brace anywhere in the value.
    if !path_pattern.contains('{') {
        return false;
    }
    let mut rest = path_pattern;
    loop {
        let after_segment = if let Some(opened) = rest.strip_prefix('{') {
            // A whole placeholder: the closing brace is outside the key's own character
            // class, so the placeholder ends at the FIRST one, and the key it wraps carries
            // at least one character.
            let Some((key, after)) = opened.split_once('}') else {
                return false;
            };
            if key.is_empty()
                || !key
                    .chars()
                    .all(is_path_pattern_placeholder_character)
            {
                return false;
            }
            after
        } else {
            // A plain literal: every character up to the next delimiter, and a segment that
            // mixes a literal with a brace is neither of the two forms a segment may take.
            let length = rest
                .find(|character| !is_path_pattern_literal_character(character))
                .unwrap_or(rest.len());
            let (literal, after) = rest.split_at(length);
            if literal.is_empty()
                || literal == PATH_PATTERN_SELF_SEGMENT
                || literal == PATH_PATTERN_PARENT_SEGMENT
            {
                return false;
            }
            after
        };
        match after_segment.strip_prefix('/') {
            // A delimiter opens ANOTHER segment, so a value ending on one has an empty
            // segment and is outside the form.
            Some(next) => rest = next,
            // The end of the value closes the last segment; every other character after one
            // belongs to neither form a segment may take.
            None => return after_segment.is_empty(),
        }
    }
}

/// How this service refuses a `PathPattern` whose form is wrong: AWS's one sentence for that
/// member, under the code IAM answers a value it cannot accept with — the same code and
/// sentence the refusal seam answers when a member breaks a pattern the walk DOES take
/// ([`super::member_forms`]), so one logical failure has one answer however it was reached.
pub fn invalid_workload_identity_template_path_pattern<E>() -> crate::scaffolded::Scaffolded<E> {
    crate::scaffolded::Scaffolded::validation_error(
        super::member_forms::WORKLOAD_IDENTITY_TEMPLATE_PATH_PATTERN_REFUSAL
            .replace("{member}", WORKLOAD_IDENTITY_TEMPLATE_PATH_PATTERN_MEMBER),
    )
}

/// How a refusal names the member the pattern was supplied for: its wire spelling, which is
/// the lowerCamel form every refusal of this service names a member by.
const WORKLOAD_IDENTITY_TEMPLATE_PATH_PATTERN_MEMBER: &str = "pathPattern";

/// How a refusal of the ATTESTATION POLICY names that member: the spelling the model gives
/// it, which is the spelling the recorded refusal of one carries — this sentence names the
/// member as a request spells it rather than as a validation clause spells one.
const ATTESTATION_POLICY_MEMBER: &str = "AttestationPolicy";

/// How IAM refuses an attestation policy document it cannot use as a policy at all: `Invalid
/// AttestationPolicy: ` and then WHY, as one sentence ending in a full stop.
///
/// The member carries "the attestation policy the template admits workloads under", so what
/// is asked of it is the policy GRAMMAR rather than the elements one class of policy requires
/// ([`super::policy_document_defect`]). The reason is the sentence this crate already states
/// for that defect, and the two a document unreadable as a policy can carry are told APART —
/// a text that is no JSON object ([`super::TRUST_POLICY_INVALID_JSON`]) from an object
/// carrying no `Statement` ([`super::POLICY_HAS_NO_STATEMENTS`]) — which is the diagnosis the
/// recorded refusal of this member carries.
pub fn invalid_attestation_policy(defect: super::PolicyDocumentDefect) -> String {
    let reason = match defect {
        super::PolicyDocumentDefect::Syntax => super::TRUST_POLICY_INVALID_JSON,
        super::PolicyDocumentDefect::NoStatements => super::POLICY_HAS_NO_STATEMENTS,
        other => other.message(),
    };
    // The reason is stated INSIDE this sentence, so it ends where this sentence ends: a
    // reason that already carries its own full stop keeps the one it has.
    let full_stop = if reason.ends_with('.') { "" } else { "." };
    format!("Invalid {ATTESTATION_POLICY_MEMBER}: {reason}{full_stop}")
}

/// The namespace an ATTESTATION context key is spelled under, folded to lower case.
///
/// A template's pattern renders its identifiers from "an attestation context key wrapped in
/// braces, spelled exactly as the condition key is spelled"
/// (`WorkloadIdentityTemplatePathPatternType`), and the example that shape publishes spells one
/// `aws:WorkloadAttestation/aws/eks/ClusterName` — so this prefix is what tells a condition on
/// what the workload PROVED, which the pattern is written in, from a condition on anything
/// else, which a pattern says nothing about. Folded, because a condition key is named without
/// regard to case.
const ATTESTATION_CONTEXT_KEY_PREFIX: &str = "aws:workloadattestation/";

/// The attestation context keys `path_pattern` renders identifiers from: the key inside each of
/// its placeholders, folded to lower case so a condition naming one is recognised however it
/// spells it.
///
/// A placeholder is read as the text between an opening brace and the FIRST closing brace, the
/// way the pattern's own form reads one
/// ([`is_workload_identity_template_path_pattern`]) — a key carries no brace of its own.
fn path_pattern_context_keys(path_pattern: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let mut rest = path_pattern;
    while let Some((_, opened)) = rest.split_once('{') {
        let Some((key, after)) = opened.split_once('}') else {
            break;
        };
        keys.push(key.to_ascii_lowercase());
        rest = after;
    }
    keys
}

/// The attestation context key a statement of `attestation_policy` conditions on that the
/// template's stored `path_pattern` does not render, or `None` when the policy's conditions fit
/// that pattern.
///
/// "The policy's conditions must fit the template's stored PathPattern"
/// (`PutWorkloadIdentityTemplateAttestationPolicyRequest$AttestationPolicy`): the pattern names
/// the attestation context keys this template's identifiers are rendered from, so a condition
/// keyed on an attestation context key the pattern does not name asks about something the
/// template never renders. A condition on anything OTHER than an attestation context key is
/// untouched — the pattern makes no claim about it.
///
/// The document is read through the one parse of the policy grammar this crate holds
/// ([`super::policy_statements`]), so a text that is no policy document at all is reported by
/// [`invalid_attestation_policy`] rather than here, and the `Statement` element is admitted in
/// both the forms that grammar admits: a list of statements, and a single statement.
#[must_use]
pub fn attestation_policy_condition_outside_path_pattern(
    attestation_policy: &str,
    path_pattern: &str,
) -> Option<String> {
    let statements = super::policy_statements(attestation_policy).ok()?;
    let rendered = path_pattern_context_keys(path_pattern);
    let listed = statements.as_array().map(Vec::as_slice);
    let single = [statements.clone()];
    for statement in listed.unwrap_or(&single) {
        let Some(conditions) = statement
            .get("Condition")
            .and_then(::serde_json::Value::as_object)
        else {
            continue;
        };
        for keyed in conditions.values().filter_map(::serde_json::Value::as_object) {
            for key in keyed.keys() {
                let folded = key.to_ascii_lowercase();
                if folded.starts_with(ATTESTATION_CONTEXT_KEY_PREFIX)
                    && !rendered.contains(&folded)
                {
                    return Some(key.clone());
                }
            }
        }
    }
    None
}

/// How IAM refuses an attestation policy whose conditions do not fit the template's stored
/// pattern: the member's own refusal family ([`invalid_attestation_policy`]), with the reason
/// naming the condition key the pattern does not render.
#[must_use]
pub fn attestation_policy_outside_path_pattern(condition_key: &str) -> String {
    format!(
        "Invalid {ATTESTATION_POLICY_MEMBER}: The condition key {condition_key} is not rendered \
         by the template's PathPattern."
    )
}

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

    /// How the absence of an attestation policy at `template_arn` is worded: the POLICY's own
    /// absence ([`WORKLOAD_IDENTITY_TEMPLATE_HAS_NO_ATTESTATION_POLICY`]) when the collection
    /// holds that template, and the TEMPLATE's ([`workload_identity_template_not_found`]) when
    /// it holds none under that ARN.
    ///
    /// One reading for every operation that addresses the policy — its read, its set and its
    /// removal — so the three never disagree about which entity a `NoSuchEntity` names.
    ///
    /// A READ: nothing is written whichever way it answers.
    #[must_use]
    pub fn workload_identity_template_attestation_policy_absence(
        &self,
        template_arn: &str,
    ) -> String {
        if self.workload_identity_templates.contains_key(template_arn) {
            WORKLOAD_IDENTITY_TEMPLATE_HAS_NO_ATTESTATION_POLICY.to_string()
        } else {
            workload_identity_template_not_found(template_arn)
        }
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
