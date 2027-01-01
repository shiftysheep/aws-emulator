// SPDX-License-Identifier: CC0-1.0

//! The role templates AWS services publish, and the parameter substitution a role created
//! from one goes through.
//!
//! One concern, held in one place: the catalog [`PUBLISHED_ROLE_TEMPLATES`], the row types
//! ([`PublishedRoleTemplate`], [`PublishedTemplateParameter`]), the lookups over them
//! ([`published_role_template`], [`published_role_template_version`]), the `@{parameter}`
//! substitution every templated member goes through ([`substitute_parameters`]), the FORM a
//! caller-supplied `TemplateArn` has to take ([`role_template_arn_refusal`]) and the wording
//! of a call addressing a template nothing resolves ([`role_template_arn_not_found`]) or a
//! version nothing resolves ([`role_template_not_found`]).

#[allow(unused_imports)]
use super::*;

/// The message an acquisition of a role the account already holds under the rendered name,
/// created from the SAME template version but with DIFFERENT replacement values, is refused
/// with — the `NameConflictException` message, whose whole sentence pair is the error class's
/// fixed text.
///
/// MEASURED wording, entirely fixed: it quotes neither the rendered name nor the values that
/// differ, and tells the caller what to do instead — name a different role, which renders a
/// name nothing holds. The modelled refusal is "the resulting role name conflicts with an
/// existing role in the account" (`NameConflictException`), and this is the class of it the
/// held role's own template version answers: the rendering the account holds stands, so the
/// values that would have changed it are refused rather than written over it.
pub const ROLE_ACQUIRED_WITH_DIFFERENT_VALUES: &str =
    "A role with this name exists but was created with different parameters. Pass a unique \
     roleName to create a new role.";

/// The message an acquisition whose rendered role name is already held by a role the
/// addressed template version did NOT create is refused with — the other
/// `NameConflictException` message, whose whole sentence pair is that error class's fixed
/// text.
///
/// MEASURED wording, entirely fixed: it quotes neither the rendered name nor the role holding
/// it, states what is the matter — the account holds that name, but not from this template —
/// and names the two ways out of it. The modelled refusal is "the resulting role name
/// conflicts with an existing role in the account" (`NameConflictException`), and this is the
/// class of it a role OUTSIDE the addressed template version answers: one created by hand,
/// one acquired from another template, or one acquired from another minor version of this
/// one. The role that template version itself created is the role the acquisition asks for
/// rather than a conflict, and renders it again with other values
/// ([`ROLE_ACQUIRED_WITH_DIFFERENT_VALUES`]), so the two sentences live here side by side.
pub const ROLE_NAME_HELD_OUTSIDE_TEMPLATE: &str =
    "A role with this name already exists in the account but was not created from this \
     template. Choose a different role name, or remove the existing role if it is no longer \
     needed.";

/// The message a call that resolves no VERSION of a role template is refused with — the
/// `NoSuchEntityException` message, whose fixed text is `Role template not found: ` followed
/// by the ARN the request supplied, with no trailing stop.
///
/// MEASURED wording, for two readings of a template: what `GetRoleTemplateVersion` reports
/// when the ARN resolves a template but that template carries no version the request
/// addresses, and what `AcquireRole` reports for a template it can create no role from. The
/// ARN comes from the REQUEST, so the fixed text is the sentence and the ARN is the slot.
///
/// It names the TEMPLATE and nothing else, the resource whose ARN the request supplied: the
/// minor version is a separate parameter rather than part of what identifies the resource,
/// so the sentence quotes no version.
///
/// A READ addressed by an ARN that resolves NO template at all answers the other measured
/// sentence ([`role_template_arn_not_found`]): the two live here, so the wording of each
/// absence is stated in ONE module and a reader sees at a glance which absence answers
/// which.
pub fn role_template_not_found(template_arn: &str) -> String {
    format!("Role template not found: {template_arn}")
}

/// The message a READ addressed by an ARN that resolves NO role template is refused with —
/// the `NoSuchEntityException` message, whose fixed text is `Role Template `, the ARN the
/// request supplied, and ` cannot be found.`
///
/// MEASURED wording, for `GetRoleTemplateVersion`: the `<Entity> … cannot be found.` form IAM
/// words an absent entity with, with the entity named by the ARN that identifies it and
/// nothing else quoted.
///
/// This is the absence of the TEMPLATE the request addressed — nothing is published or
/// recorded under that ARN — which is a different missing resource from a template that
/// resolves but carries no such version ([`role_template_not_found`]), so the two are
/// reported with the sentence measured for each.
pub fn role_template_arn_not_found(template_arn: &str) -> String {
    format!("Role Template {template_arn} cannot be found.")
}

/// How IAM refuses a value supplied for a role template's ARN whose FORM is not one, once the
/// value HAS been read as an ARN living under the publisher ([`role_template_arn_refusal`]).
///
/// MEASURED wording, entirely fixed: it quotes neither the member nor the value it refused,
/// and states the form the ARN has to take instead — the braced tokens are the message's own
/// placeholder text rather than fields of the value, so every value whose form is wrong this
/// way is told the same rule.
pub const ROLE_TEMPLATE_ARN_NOT_VALID: &str =
    "The specified role template ARN is not valid. Expected format is: \
     arn:{partition}:iam::aws:role-template/{servicePrincipal}/{templateName}:{majorVersion} \
     (majorVersion must be a positive integer with no leading zeros).";

/// How IAM refuses an ARN whose account field is not the publisher every role template lives
/// under ([`role_template_arn_refusal`]).
///
/// MEASURED wording, entirely fixed — the example ARN is the sentence's own text: an account's
/// own number is not quoted back, because what is wrong is the field carrying one at all. A
/// role template is published content rather than a resource an account owns, so its ARN is
/// written with the publisher in the account field ([`AWS_MANAGED_POLICY_ACCOUNT`]), the same
/// spelling an AWS-published managed policy's ARN uses.
pub const ROLE_TEMPLATE_ARN_NOT_PUBLISHED_BY_AWS: &str =
    "The specified role template ARN is not valid. The ARN must use 'aws' as the account \
     field (e.g., arn:aws:iam::aws:role-template/...).";

/// Why `value` is not a role template's ARN — the sentence measured for the CLASS of defect it
/// carries — or `None` when it IS one.
///
/// `arnType` bounds only the length (20..2048), so the FORM of a caller-supplied `TemplateArn`
/// is read here, in ONE place, before any template is resolved: a member documented as "the
/// Amazon Resource Name (ARN) of the role template" has to carry that ARN, and a value that
/// does not is one IAM cannot accept rather than a template that happens to be missing.
///
/// Four classes, each told what is wrong with the value it carries rather than one sentence
/// for all of them, so a caller can tell them apart:
///
/// 1. a value nothing can be read as an ARN from is refused as IAM refuses any such value,
///    with the crate's ONE unparseable-ARN sentence ([`ARN_UNPARSEABLE`]);
/// 2. an ARN that names a role template of IAM's under an account rather than the publisher
///    is in the wrong namespace rather than the wrong shape
///    ([`ROLE_TEMPLATE_ARN_NOT_PUBLISHED_BY_AWS`]);
/// 3. an ARN whose IDENTITY is past the length IAM publishes for the parts it spells
///    ([`role_template_arn_identity_past_published_length`]) names no role template that could
///    ever exist, so it is one the ARN parser cannot read rather than a shape defect, and it
///    answers the unparseable sentence too;
/// 4. anything else about the form — another service's namespace, a Region, another resource
///    type, or an identity that does not end in `<template name>:<major version>` — answers
///    the sentence stating the whole form ([`ROLE_TEMPLATE_ARN_NOT_VALID`]), as
///    [`PublishedRoleTemplate::arn`] builds it.
///
/// How many segments the identity carries BEFORE the template's own name is not part of the
/// form ([`role_template_arn_identity`]): the identity is the publisher's handle on the
/// template, so an ARN spelling one segment fewer or one more than the catalog does addresses a
/// template nothing published rather than a value the member cannot take.
///
/// The six fields come from the crate's ONE caller-supplied-ARN parse (`service_common::arn`).
pub fn role_template_arn_refusal(value: &str) -> Option<&'static str> {
    let Some(arn) = ::service_common::arn::parse(value) else {
        return Some(ARN_UNPARSEABLE);
    };
    // A value that DOES name a role template of IAM's, but under an account rather than the
    // publisher, is in the wrong namespace rather than of the wrong shape — a caller that
    // built the ARN from its own account id is told which field is the problem. A value that
    // names something else entirely is of the wrong shape, however its account field reads.
    // Decided before the identity is read at all, because the FIELD is what is wrong.
    if arn.vendor == IAM_ARN_VENDOR
        && arn.resource_type() == ROLE_TEMPLATE_ARN_RESOURCE
        && arn.account != AWS_MANAGED_POLICY_ACCOUNT
    {
        return Some(ROLE_TEMPLATE_ARN_NOT_PUBLISHED_BY_AWS);
    }
    if role_template_arn_identity_past_published_length(value) {
        return Some(ARN_UNPARSEABLE);
    }
    (!is_role_template_arn(value)).then_some(ROLE_TEMPLATE_ARN_NOT_VALID)
}

/// The longest a role template's own NAME may be: "`TemplateName` (roleTemplateNameType, len
/// 1..128)" (`smithy_query(query="shape", shape="RoleTemplateVersion")`), the member the last
/// part of a role template's ARN spells.
const MAX_ROLE_TEMPLATE_NAME_CHARACTERS: usize = 128;

/// The longest the PUBLISHING SERVICE's identifier may be: "`ManagedByValue`
/// (managedByValueType, len 1..128)" (`smithy_query(query="shape",
/// shape="RoleTemplateVersion")`), the member the first part of a role template's ARN spells.
const MAX_MANAGED_BY_VALUE_CHARACTERS: usize = 128;

/// Whether `value` spells a role template IDENTITY past the length IAM publishes for the parts
/// it is made of — the publishing service ([`MAX_MANAGED_BY_VALUE_CHARACTERS`]) and the
/// template's own name ([`MAX_ROLE_TEMPLATE_NAME_CHARACTERS`]).
///
/// The whole value can still sit inside `arnType`'s own 20..2048 bound, which is why the
/// model-level walk admits it: that bound is about the ARN as a STRING, while this is about the
/// resource the ARN addresses. A role template is identified by the service that publishes it
/// and its own name, each with a published length, and an ARN spelling an identity longer than
/// those names no template that could ever exist — so it is not a template that happens to be
/// missing, exactly as an over-long managed-policy identifier is not a policy that happens to
/// be missing ([`policy_arn_identifier_past_published_length`]).
///
/// A value that is not a role template's ARN at all answers `false`: that it is no such ARN is
/// the reading beside this one ([`role_template_arn_refusal`]), not this one's.
pub fn role_template_arn_identity_past_published_length(value: &str) -> bool {
    let Some(identity) = role_template_arn_identity(value) else {
        return false;
    };
    identity.template_name.chars().count() > MAX_ROLE_TEMPLATE_NAME_CHARACTERS
        || identity
            .publisher_segments()
            .any(|segment| segment.chars().count() > MAX_MANAGED_BY_VALUE_CHARACTERS)
}

/// The parts the identity of a role template's ARN spells: the template's own NAME, the major
/// version written after it, and the path of the publishing service written before it.
///
/// How many segments that path carries is NOT read here, and is no part of the form
/// ([`is_role_template_arn`]): the catalog spells one ([`PublishedRoleTemplate::arn`]), but the
/// identity is the publisher's handle on the template rather than a field of this API, so an
/// identity of one segment or of three names a template that is simply not published rather
/// than a value the member cannot take.
struct RoleTemplateArnIdentity<'a> {
    /// Everything before the template's own name, without its trailing separator, and `None`
    /// where the identity spells the name alone.
    publisher_path: Option<&'a str>,
    /// The template's own name — `RoleTemplateVersion$TemplateName`.
    template_name: &'a str,
    /// What is written after the name's colon, as written, and `None` where no colon follows
    /// the name. Whether it spells a major version is the form's reading
    /// ([`is_major_version`]), not this one's.
    major_version: Option<&'a str>,
}

impl<'a> RoleTemplateArnIdentity<'a> {
    /// The segments of the publishing service's path, in order; none where the identity spells
    /// the template's name alone.
    fn publisher_segments(&self) -> impl Iterator<Item = &'a str> {
        self.publisher_path.into_iter().flat_map(|path| path.split('/'))
    }
}

/// The identity `value` spells after `role-template/`, or `None` where `value` is no ARN of a
/// role template's resource type at all — which is the reading beside this one
/// ([`role_template_arn_refusal`]) rather than this one's.
fn role_template_arn_identity(value: &str) -> Option<RoleTemplateArnIdentity<'_>> {
    let arn = ::service_common::arn::parse(value)?;
    if arn.vendor != IAM_ARN_VENDOR || arn.resource_type() != ROLE_TEMPLATE_ARN_RESOURCE {
        return None;
    }
    let identity = arn
        .resource
        .strip_prefix(ROLE_TEMPLATE_ARN_RESOURCE)
        .and_then(|rest| rest.strip_prefix('/'))?;
    // The template's own name is the LAST segment: everything before it names the service that
    // publishes the template, however many segments that takes.
    let (publisher_path, named) = match identity.rsplit_once('/') {
        Some((publisher_path, named)) => (Some(publisher_path), named),
        None => (None, identity),
    };
    let (template_name, major_version) = match named.split_once(':') {
        Some((template_name, major_version)) => (template_name, Some(major_version)),
        None => (named, None),
    };
    Some(RoleTemplateArnIdentity {
        publisher_path,
        template_name,
        major_version,
    })
}

/// How an ACQUISITION refuses a value supplied for a role template's ARN whose FORM is not
/// one, or `None` when the value takes that form.
///
/// MEASURED per operation, and this is `AcquireRole`'s half: a value it cannot read as a role
/// template's ARN goes to IAM's generic ARN parser, whose refusal states the crate's one
/// unparseable-ARN sentence ([`ARN_UNPARSEABLE`]) and quotes nothing of the value. It carries
/// the code every wrong ARN FORM carries in this crate — the query protocol's validation fault
/// ([`crate::scaffolded::Scaffolded::validation_error`]), exactly as a wrong `PolicyArn` form
/// does ([`policy_arn_form_refusal`]) — rather than the operation's modelled "invalid … value …
/// supplied for an input parameter", which classifies a value that DOES name a template and
/// then fails a rule of the account's own.
///
/// Two readings, one sentence: an identity past the length IAM publishes for its parts
/// ([`role_template_arn_identity_past_published_length`]) and a shape that is not
/// `arn:<partition>:iam::aws:role-template/<identity>:<major version>` are both values the
/// parser cannot read, so neither is carried into the lookup and reported as a template the
/// account does not hold. An ARN that DOES take that form and resolves nothing is the template
/// the account does not hold, however many segments its identity spells
/// ([`is_role_template_arn`]).
///
/// A READ of a template version words the same family of defects by CLASS
/// ([`role_template_arn_refusal`]), which is what its own recorded refusals state. The two
/// readings live side by side here, so which operation states which sentence is settled in ONE
/// module.
pub fn unreadable_role_template_arn<E>(value: &str) -> Option<crate::scaffolded::Scaffolded<E>> {
    (role_template_arn_identity_past_published_length(value) || !is_role_template_arn(value))
        .then(|| crate::scaffolded::Scaffolded::validation_error(ARN_UNPARSEABLE))
}

/// Whether `value` is of the form a role template's ARN takes
/// ([`ROLE_TEMPLATE_ARN_NOT_VALID`] states it).
///
/// The form is the ARN's FIELDS — IAM's namespace, no Region, the publisher in the account
/// field — and an identity ending in `<template name>:<major version>` whose segments each
/// carry something. How many segments precede the name is the publisher's business rather than
/// the form's ([`role_template_arn_identity`]), so an identity of one segment reads as a
/// template's identity and is resolved like any other.
fn is_role_template_arn(value: &str) -> bool {
    let Some(arn) = ::service_common::arn::parse(value) else {
        return false;
    };
    if arn.vendor != IAM_ARN_VENDOR
        || !arn.region.is_empty()
        || arn.account != AWS_MANAGED_POLICY_ACCOUNT
    {
        return false;
    }
    let Some(identity) = role_template_arn_identity(value) else {
        return false;
    };
    // The template's name carries something, every segment naming its publisher carries
    // something, and the major version is a positive integer — "the major version number of
    // the role template" (`RoleTemplateVersion$MajorVersion`) — written as a number is.
    !identity.template_name.is_empty()
        && identity.publisher_segments().all(|segment| !segment.is_empty())
        && identity.major_version.is_some_and(is_major_version)
}

/// Whether `value` spells a role template's major version: a positive integer in decimal,
/// with no sign, no leading zero and nothing else beside it.
fn is_major_version(value: &str) -> bool {
    let mut characters = value.chars();
    characters.next().is_some_and(|first| first.is_ascii_digit() && first != '0')
        && characters.all(|character| character.is_ascii_digit())
}

/// The ARN vendor field an IAM resource carries — the service namespace that says a value
/// names something of IAM's at all, which a role template's ARN has to spell
/// ([`role_template_arn_refusal`]).
const IAM_ARN_VENDOR: &str = "iam";

/// The prefix an IAM unique id naming a ROLE TEMPLATE VERSION carries, in the family the
/// "IAM identifiers" page of the IAM User Guide lists under "unique ID prefixes" beside the
/// `AIDA`, `AROA`, `AGPA`, `AIPA`, `ANPA` and `ASCA` entries this crate already mints with.
///
/// `RoleTemplateVersion$TemplateVersionId` is modelled as `idType` (len 16..128, pattern
/// `^[\w]+$`), which this prefix plus the 17 base32 characters each catalog entry carries
/// after it satisfies — 21 characters, the length every other IAM unique id of this family
/// has.
pub const ROLE_TEMPLATE_VERSION_ID_PREFIX: &str = "AVTA";

/// The `@{` ... `}` placeholder a role template's patterns carry, as
/// `RoleTemplateVersion$RoleNamePattern` states it: "the pattern can include
/// `@{parameter}` placeholders that are replaced with the values you supply in the
/// `ReplacementValues` parameter of AcquireRole".
const PARAMETER_PLACEHOLDER_OPEN: &str = "@{";

/// The character that closes a placeholder opened by [`PARAMETER_PLACEHOLDER_OPEN`].
const PARAMETER_PLACEHOLDER_CLOSE: char = '}';

/// `pattern` with every `@{parameter}` placeholder replaced by the value `resolved` holds
/// for that parameter.
///
/// The ONE substitution every templated member of a role template goes through — the name,
/// the path, the description, the trust policy, each inline policy's name and document and
/// each tag's key and value — so a role created from a template cannot have one member
/// substituted by one rule and another by another.
///
/// A placeholder naming a parameter `resolved` holds nothing for is replaced by NOTHING: a
/// parameter the template defines without a default and the request supplied no value for
/// has no value, so the pattern's slot for it is empty rather than carrying the
/// placeholder's own text. A `@{` that no `}` closes is not a placeholder and is left as
/// the pattern has it.
pub fn substitute_parameters(pattern: &str, resolved: &BTreeMap<String, String>) -> String {
    let mut out = String::with_capacity(pattern.len());
    let mut rest = pattern;
    while let Some(open) = rest.find(PARAMETER_PLACEHOLDER_OPEN) {
        let after = &rest[open + PARAMETER_PLACEHOLDER_OPEN.len()..];
        let Some(close) = after.find(PARAMETER_PLACEHOLDER_CLOSE) else {
            break;
        };
        out.push_str(&rest[..open]);
        let name = &after[..close];
        if let Some(value) = resolved.get(name) {
            out.push_str(value);
        }
        rest = &after[close + PARAMETER_PLACEHOLDER_CLOSE.len_utf8()..];
    }
    out.push_str(rest);
    out
}

/// The `ManagedByType` a published role template reports: `managedByTypeType` declares
/// the single value `Service` (`smithy_query(query="shape", shape="managedByTypeType")`),
/// "indicates that the role template is managed by an Amazon Web Services service"
/// (`RoleTemplateVersion$ManagedByType`).
pub const ROLE_TEMPLATE_MANAGED_BY_SERVICE: &str = "Service";

/// The resource type a role template's ARN names, between the account segment and the
/// template's own identity: `arn:aws:iam::aws:role-template/<service>/<name>:<major>`.
const ROLE_TEMPLATE_ARN_RESOURCE: &str = "role-template";

/// The instant every entry of the published role-template catalog
/// ([`PUBLISHED_ROLE_TEMPLATES`]) reports as its `CreateTimestamp` and
/// `UpdateTimestamp`, in seconds since the epoch.
///
/// AWS publishes no per-template timestamp, so the catalog carries ONE for itself: the
/// values are of the modelled type (`dateType`) and stable across reads — the same for
/// every reader and every run — rather than derived from a request or moved by a read.
const PUBLISHED_ROLE_TEMPLATE_TIMESTAMP_SECS: i64 = 1_762_128_000;

/// One inline policy a published role template embeds in the roles it creates
/// ([`PublishedRoleTemplate::inline_policies`]), as `InlinePolicy` carries it.
///
/// Both members are PATTERNS: "the pattern can include `@{parameter}` placeholders that are
/// replaced with the values you supply in the `ReplacementValues` parameter of AcquireRole",
/// so an embedded policy whose permissions name the resource a parameter identifies is
/// rendered per acquisition, through the one substitution every templated member goes through
/// ([`substitute_parameters`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublishedInlinePolicyTemplate {
    /// "The name of the policy" (`InlinePolicy$PolicyName`), which is the name the created
    /// role holds the embedded policy under and the name `ListRolePolicies` reports.
    pub policy_name: &'static str,
    /// "The policy document" (`InlinePolicy$PolicyDocument`): the identity-based policy the
    /// publishing service embeds in the role.
    pub policy_document: &'static str,
}

/// One parameter a published role template version defines
/// ([`PublishedRoleTemplate::parameters`]), as `ParameterDefinition` carries it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublishedTemplateParameter {
    /// "The name of the parameter" — the name a request's `ReplacementValues` key has to
    /// spell and the name a `@{parameter}` placeholder of this template names.
    pub name: &'static str,
    /// One value of `parameterTypeType`
    /// (`smithy_query(query="shape", shape="parameterTypeType")`).
    pub parameter_type: &'static str,
    /// "The description of the parameter".
    pub description: &'static str,
    /// "Whether you must supply a value for the parameter when you create a role from the
    /// template" (`ParameterDefinition$IsRequired`).
    ///
    /// Carried per parameter, because it is a fact the publishing service states about the
    /// parameter rather than something to read off its name. A parameter the template
    /// publishes a value for ([`Self::default_value`]) is one "the service uses … when you do
    /// not supply one", so it is never one you must supply — the invariant the suite asserts
    /// over the whole catalog.
    pub is_required: bool,
    /// "The value that the service uses for the parameter when you do not supply one"
    /// (`ParameterDefinition$DefaultValue`), or `None` where the template publishes none.
    pub default_value: Option<&'static str>,
    /// "Specifies whether you can change the parameter value after you create the role"
    /// (`ParameterDefinition$Immutable`).
    ///
    /// Carried per parameter, like every other fact a published template states about one:
    /// the member's modelled default is `false`, so a parameter a publishing service does
    /// not freeze is reported as one a caller may later change, and only a template that
    /// publishes a parameter as immutable has it reported so.
    pub immutable: bool,
}

/// One role template a SERVICE publishes, as every account can create roles from it.
///
/// A role template is "managed by an Amazon Web Services service" — `managedByTypeType`
/// declares the single value `Service` — and no operation of this API creates one, so the
/// templates a service publishes are NOT account state: they are the same in every
/// account, exactly as an AWS-managed policy is ([`AwsManagedPolicy`]), which is why they
/// live in this catalog rather than in
/// [`ComAmazonawsIamAwsidentitymanagementv20100508State::role_templates`]. A template an
/// account records itself takes precedence over a catalog entry under the same ARN
/// ([`ComAmazonawsIamAwsidentitymanagementv20100508State::role_template_version`]).
///
/// Each entry carries ONE minor version, the template's default: AWS publishes a template
/// at a major version and revises it with minor versions, and the versions of a template
/// this catalog has not seen are versions nothing here can describe — a minor version the
/// catalog does not carry names no version, exactly as an unknown ARN names no template.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublishedRoleTemplate {
    /// "The identifier of the Amazon Web Services service that manages the role template"
    /// (`RoleTemplateVersion$ManagedByValue`): the publishing service's principal, and the
    /// first segment of the template's ARN ([`Self::arn`]).
    pub managed_by_value: &'static str,
    /// "The friendly name that identifies the role template"
    /// (`RoleTemplateVersion$TemplateName`).
    pub template_name: &'static str,
    /// "The major version number of the role template"
    /// (`RoleTemplateVersion$MajorVersion`), which the ARN ends with.
    pub major_version: i32,
    /// "The minor version number of this role template version"
    /// (`RoleTemplateVersion$MinorVersion`), which is also this template's
    /// `DefaultMinorVersion`.
    pub minor_version: i32,
    /// This entry's `TemplateVersionId`, carried as catalog data beside the template's
    /// name and version.
    ///
    /// Of the modelled `idType` (len 16..128, `^[\w]+$`), in the form AWS mints an IAM
    /// unique id in: a fixed uppercase type prefix for the kind of thing identified
    /// ([`ROLE_TEMPLATE_VERSION_ID_PREFIX`]) followed by [`UNIQUE_ID_SUFFIX_LEN`] base32
    /// characters, exactly as a role's `AROA…`, a policy's `ANPA…` and a user's `AIDA…` id
    /// are built. It is OPAQUE: it carries none of the template's name, version or
    /// publisher, so a client that persists or validates it is handling the same kind of
    /// value IAM hands it everywhere else, and renaming nothing about an entry but its id
    /// changes which version a client pinning one is pinning. It is fixed per entry, so
    /// every read in every run reports the same identifier for the same template version,
    /// and the suite asserts the catalog's ids are distinct.
    pub template_version_id: &'static str,
    /// "The description of the role template" (`RoleTemplateVersion$Description`).
    pub description: &'static str,
    /// "The pattern that is used to generate the name of a role that is created from this
    /// template" (`RoleTemplateVersion$RoleNamePattern`).
    pub role_name_pattern: &'static str,
    /// "The pattern that is used to generate the path of a role that is created from this
    /// template" (`RoleTemplateVersion$RolePathPattern`).
    pub role_path_pattern: &'static str,
    /// "The pattern that is used to generate the description of a role that is created
    /// from this template" (`RoleTemplateVersion$RoleDescriptionPattern`), or `None` where
    /// the template publishes none and the roles it creates carry no description.
    pub role_description_pattern: Option<&'static str>,
    /// "The trust policy template that grants an entity permission to assume roles that
    /// you create from this template"
    /// (`RoleTemplateVersion$AssumeRolePolicyDocumentTemplate`).
    pub assume_role_policy_document_template: &'static str,
    /// "A list of the ARNs of the managed policies that the service attaches to roles that
    /// you create from this template" (`RoleTemplateVersion$ManagedPolicyArns`).
    ///
    /// The ORDER is the publisher's: the service attaches them to a role in the order the
    /// template lists them, so it is also the order a role created from this template
    /// carries its attachments in and the order `ListAttachedRolePolicies` reports them in
    /// ([`super::AttachedPolicyArns`]).
    pub managed_policy_arns: &'static [&'static str],
    /// "The maximum session duration (in seconds) for roles that are created from this
    /// template" (`RoleTemplateVersion$MaxSessionDuration`), inside the published range of
    /// `roleMaxSessionDurationType` (3600..43200).
    pub max_session_duration: i32,
    /// "A list of the parameters that are defined for this role template version"
    /// (`RoleTemplateVersion$ParametersDefinition`).
    pub parameters: &'static [PublishedTemplateParameter],
    /// "A list of inline policy templates that the service embeds in roles that you create
    /// from this template" (`RoleTemplateVersion$InlinePolicyTemplates`), empty where the
    /// publishing service embeds none.
    ///
    /// Carried per entry, because whether a service grants the role it publishes its
    /// permissions through policies it MAINTAINS (managed policies, shared by every account)
    /// or through a policy whose permissions name the very resource the acquisition
    /// parameterises (an inline policy, rendered per role) is a fact of the template rather
    /// than of the catalog.
    pub inline_policies: &'static [PublishedInlinePolicyTemplate],
}

impl PublishedRoleTemplate {
    /// This entry's `TemplateArn`:
    /// `arn:aws:iam::aws:role-template/<managing service>/<name>:<major version>`.
    ///
    /// Built here rather than through `engine::emulator_arn` because that helper always
    /// writes the emulator's own account id into the account segment, and a published role
    /// template is owned by AWS: its account segment is the literal
    /// [`AWS_MANAGED_POLICY_ACCOUNT`], the same segment every AWS-owned IAM resource
    /// carries.
    pub fn arn(&self) -> String {
        format!(
            "arn:aws:iam::{AWS_MANAGED_POLICY_ACCOUNT}:{ROLE_TEMPLATE_ARN_RESOURCE}/{}/{}:{}",
            self.managed_by_value, self.template_name, self.major_version
        )
    }

    /// This entry as the role template version every reader of a template reports and
    /// `AcquireRole` creates a role from.
    ///
    /// Enabled, both as a template and at this minor version: a published template a
    /// service offers is one roles can be created from, and a disabled one is what
    /// `RoleTemplateDisabledException` refuses — a state a catalog entry is never in,
    /// since AWS publishes no disabled template.
    pub fn version(&self) -> RoleTemplateVersion {
        let stamped =
            ::aws_smithy_types::DateTime::from_secs(PUBLISHED_ROLE_TEMPLATE_TIMESTAMP_SECS);
        RoleTemplateVersion {
            template_arn: Some(self.arn()),
            template_name: Some(self.template_name.to_string()),
            template_version_id: Some(self.template_version_id.to_string()),
            description: Some(self.description.to_string()),
            major_version: Some(self.major_version),
            default_minor_version: Some(self.minor_version),
            managed_by_type: Some(ROLE_TEMPLATE_MANAGED_BY_SERVICE.to_string()),
            managed_by_value: Some(self.managed_by_value.to_string()),
            enabled: true,
            minor_version: Some(self.minor_version),
            role_name_pattern: Some(self.role_name_pattern.to_string()),
            role_path_pattern: Some(self.role_path_pattern.to_string()),
            role_description_pattern: self.role_description_pattern.map(str::to_string),
            assume_role_policy_document_template: Some(
                self.assume_role_policy_document_template.to_string(),
            ),
            // The inline policies the publishing service embeds in the roles this template
            // creates, and `None` for a template that embeds none — a template takes its
            // permissions from the managed policies the service maintains for it unless it
            // embeds a policy whose permissions name the resource the acquisition
            // parameterises.
            inline_policy_templates: (!self.inline_policies.is_empty()).then(|| {
                self.inline_policies
                    .iter()
                    .map(|template| crate::ops::types::InlinePolicy {
                        policy_name: template.policy_name.to_string(),
                        policy_document: template.policy_document.to_string(),
                    })
                    .collect()
            }),
            managed_policy_arns: Some(
                self.managed_policy_arns
                    .iter()
                    .map(|arn| (*arn).to_string())
                    .collect(),
            ),
            // No catalog entry sets a permissions boundary: a template that carries none
            // reports none.
            permission_boundary_arn: None,
            parameters_definition: Some(
                self.parameters
                    .iter()
                    .map(|parameter| ParameterDefinition {
                        name: parameter.name.to_string(),
                        r#type: parameter.parameter_type.to_string(),
                        // `ParameterDefinition$SubType` is the element type of a LIST
                        // parameter, which no catalog entry defines.
                        sub_type: None,
                        description: Some(parameter.description.to_string()),
                        is_required: parameter.is_required,
                        default_value: parameter.default_value.map(str::to_string),
                        // "Specifies whether you can change the parameter value after you
                        // create the role" (`ParameterDefinition$Immutable`): what the
                        // publishing service states about this parameter, carried per
                        // parameter rather than stamped on the whole catalog.
                        immutable: parameter.immutable,
                    })
                    .collect(),
            ),
            // No catalog entry tags the roles it creates: a tag is a record the account
            // keeps on its own resource.
            role_tags_template: None,
            max_session_duration: Some(self.max_session_duration),
            version_enabled: true,
            create_timestamp: Some(stamped),
            update_timestamp: Some(stamped),
        }
    }
}

/// The role templates AWS services publish, ordered by ARN.
///
/// SOURCE: the role each publishing service documents for the purpose the template serves —
/// its path, the principal its trust policy admits, the managed policies the service
/// attaches to it and the description it carries. For `backup.amazonaws.com` that is the
/// default service role AWS Backup's own user guide describes, filed under the path AWS
/// reserves for service roles and carrying the service's backup and restore policies, with
/// the trust policy's source-account condition rendered for the account the service acts
/// for. For `iam.amazonaws.com` it is the power-user role: `PowerUserAccess` at the account
/// root, trusted by the service principal the request names. For `cognito-sync.amazonaws.com`
/// it is the identity-pool push-synchronization role: the Amazon Cognito Sync principal in the
/// trust policy and, embedded in the role, the Amazon SNS endpoint and publish permissions the
/// service's "Push synchronization" page writes for the role it assumes. For
/// [`RDS_SERVICE_PRINCIPAL`] it
/// is the snapshot-export role: the export principal in the trust policy and, embedded in the
/// role, the bucket permissions the "Exporting DB snapshot data to Amazon S3" page writes for
/// the bucket the acquisition names. For `secretsmanager.amazonaws.com` it is the rotation
/// role: the rotation principal in the trust policy and, embedded in the role, the rotation
/// permissions over the one secret the acquisition names.
///
/// A service publishes a template so that every account can create that role without
/// writing its trust policy by hand, so the entries here are the templates a client can
/// name in `AcquireRole` without anything in the account having recorded one. Every value a
/// created role carries that is NOT catalog data — the rendered name, the rendered trust
/// policy, the role id, the creation instant and the ARN — is computed per call from the
/// request and the account's state.
///
/// Every entry carries its OWN metadata beside its identity and its patterns: the opaque
/// unique id of the version it publishes ([`PublishedRoleTemplate::template_version_id`]),
/// the description the publishing service gives it, and per parameter its description, the
/// value the service fills it with where it publishes one, whether a caller must supply one
/// and whether the value can be changed afterwards. None of those is derived from the
/// template's name or stamped on the catalog as a whole, so two entries differ in them
/// exactly as two published templates do, and a client that reads the catalog to decide
/// which parameters to supply reads the publisher's own answer.
///
/// An `arn:aws:iam::aws:role-template/` ARN this catalog does not carry resolves to no
/// template, and a call addressing one is refused as the missing entity
/// `NoSuchEntityException` names ([`role_template_not_found`]).
pub const PUBLISHED_ROLE_TEMPLATES: &[PublishedRoleTemplate] = &[
    PublishedRoleTemplate {
        managed_by_value: "backup.amazonaws.com",
        template_name: "AWSBackupDefaultServiceRoleTemplate",
        major_version: 1,
        minor_version: 0,
        template_version_id: "AVTA4KXZQ7JMW2PVNHLRD",
        description: "Standard service role the provides AWS Backup service permission to create and restore backups on your behalf across AWS services",
        role_name_pattern: "@{RoleName}",
        // AWS Backup's default service role is one AWS files under the path it reserves for
        // service roles, which is the path the role a client creates from this template
        // carries.
        role_path_pattern: "/service-role/",
        role_description_pattern: Some("Standard service role the provides AWS Backup service permission to create and restore backups on your behalf across AWS services"),
        assume_role_policy_document_template: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"backup.amazonaws.com"},"Action":"sts:AssumeRole","Condition":{"StringEquals":{"aws:SourceAccount":"@{accountId}"}}}]}"#,
        managed_policy_arns: &[
            "arn:aws:iam::aws:policy/service-role/AWSBackupServiceRolePolicyForRestores",
            "arn:aws:iam::aws:policy/service-role/AWSBackupServiceRolePolicyForBackup",
        ],
        max_session_duration: DEFAULT_MAX_SESSION_DURATION_SECONDS,
        parameters: &[
            PublishedTemplateParameter {
                name: "RoleName",
                parameter_type: "String",
                description: "Name of the role to create",
                is_required: true,
                default_value: None,
                immutable: false,
            },
            PublishedTemplateParameter {
                name: "accountId",
                parameter_type: "String",
                description: "Account that the service acts on behalf of",
                is_required: true,
                default_value: None,
                immutable: false,
            },
        ],
        // AWS Backup grants its default service role its permissions through the two managed
        // policies the service maintains for it, so the template embeds no inline policy.
        inline_policies: &[],
    },
    PublishedRoleTemplate {
        managed_by_value: "cognito-sync.amazonaws.com",
        template_name: "AmazonCognitoIdentityPoolPushSynchronizationRoleTemplate",
        major_version: 1,
        minor_version: 0,
        template_version_id: "AVTA6ZQN3TKJYRWUL5CVP",
        description: "Service role that lets Amazon Cognito Sync deliver push synchronization notifications through Amazon SNS to the devices registered in an identity pool on your behalf",
        role_name_pattern: "@{RoleName}",
        // The push-synchronization role is one Amazon Cognito assumes itself, so it is filed
        // under the path AWS reserves for service roles — the same path the other
        // service-role templates here publish.
        role_path_pattern: "/service-role/",
        // The publishing service states no description pattern for this template, so the
        // roles it creates carry none.
        role_description_pattern: None,
        // Push synchronization is run by Amazon Cognito Sync itself, which is the one
        // principal the roles created from this template trust.
        assume_role_policy_document_template: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"cognito-sync.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#,
        // The push-synchronization permissions name the very platform applications the
        // acquisition parameterises, so they are published as an inline policy rather than as
        // a managed one.
        managed_policy_arns: &[],
        max_session_duration: DEFAULT_MAX_SESSION_DURATION_SECONDS,
        parameters: &[
            PublishedTemplateParameter {
                name: "RoleName",
                parameter_type: "String",
                description: "Name of the push synchronization role to create",
                is_required: true,
                default_value: None,
                immutable: false,
            },
            PublishedTemplateParameter {
                name: "accountId",
                parameter_type: "String",
                description: "Account whose identity pool the service synchronizes",
                is_required: false,
                default_value: None,
                immutable: false,
            },
            PublishedTemplateParameter {
                name: "platformApplications",
                // "The data type of the parameter. Valid values are String, StringList,
                // Number, NumberList, Arn, and ArnList" (`ParameterDefinition$Type`): an
                // identity pool registers the several platform applications it pushes through,
                // each named by its Amazon SNS resource path (`app/<platform>/<name>`) rather
                // than by a whole ARN, which is the type the publisher declares.
                parameter_type: "StringList",
                description: "Amazon SNS platform applications the service publishes the synchronization notification through",
                is_required: false,
                // A caller that names no platform application leaves the publish grant over
                // every one the service reaches on its behalf.
                default_value: Some("*"),
                immutable: false,
            },
            PublishedTemplateParameter {
                name: "region",
                parameter_type: "String",
                description: "Region whose Amazon SNS endpoint the service publishes the notification through",
                // Push synchronization runs wherever the identity pool's devices registered,
                // so a caller that names no Region leaves the grant over every Region the
                // notification can be published from.
                is_required: false,
                default_value: None,
                immutable: false,
            },
        ],
        // The permissions Amazon Cognito Sync needs of the role it assumes: reading and
        // writing a registered device endpoint's attributes and publishing the
        // synchronization notification to it, over the Amazon SNS platform applications the
        // acquisition names, in the account and Region it names — which is why the template
        // defines those three parameters beside the role's own name.
        inline_policies: &[PublishedInlinePolicyTemplate {
            policy_name: "CognitoIdentityPool_PushSynchronization",
            policy_document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":["sns:GetEndpointAttributes","sns:SetEndpointAttributes","sns:Publish"],"Resource":"arn:aws:sns:@{region}:@{accountId}:@{platformApplications}"}]}"#,
        }],
    },
    PublishedRoleTemplate {
        managed_by_value: "iam.amazonaws.com",
        template_name: "PowerUserRoleTemplate",
        major_version: 1,
        minor_version: 0,
        template_version_id: "AVTAZKAPJZG4N6BGA67NU",
        description: "Creates a role that grants PowerUser permissions to the calling AWS service, allowing it to create and manage most AWS resources on your behalf. Intended for services that require wide-ranging permissions. The trusted service is configurable via the AWSServiceName parameter.",
        role_name_pattern: "@{RoleName}",
        // A power-user role is a role of the account's own rather than a service role, so it
        // is created where every entity whose create names no path goes: the account root.
        role_path_pattern: "/",
        role_description_pattern: Some("Power user role for @{AWSServiceName}"),
        assume_role_policy_document_template: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"@{AWSServiceName}"},"Action":"sts:AssumeRole"}]}"#,
        managed_policy_arns: &["arn:aws:iam::aws:policy/PowerUserAccess"],
        max_session_duration: DEFAULT_MAX_SESSION_DURATION_SECONDS,
        parameters: &[
            PublishedTemplateParameter {
                name: "AWSServiceName",
                parameter_type: "String",
                description: "Service principal of the service",
                is_required: true,
                default_value: None,
                immutable: false,
            },
            PublishedTemplateParameter {
                name: "RoleName",
                parameter_type: "String",
                description: "Customized name for the role",
                // The template publishes the name the service gives the role when the
                // request supplies none, so this parameter is one "the service uses … when
                // you do not supply one" rather than one a caller must supply.
                is_required: false,
                default_value: Some("PowerUserRole"),
                immutable: false,
            },
        ],
        // The power-user role's permissions are the AWS-managed `PowerUserAccess` policy, so
        // the template embeds no inline policy.
        inline_policies: &[],
    },
    PublishedRoleTemplate {
        managed_by_value: RDS_SERVICE_PRINCIPAL,
        template_name: "AmazonRDSExportToS3RoleTemplate",
        major_version: 1,
        minor_version: 0,
        template_version_id: "AVTAQ3M7XKD2YR6BWJ5TN",
        description: "Service role that lets Amazon RDS export DB snapshot data to an Amazon S3 bucket in your account on your behalf",
        role_name_pattern: "@{RoleName}",
        // The export role is one AWS files under the path it reserves for service roles, the
        // path the "Exporting DB snapshot data to Amazon S3" page creates it under.
        role_path_pattern: "/service-role/",
        role_description_pattern: Some(
            "Export role that lets Amazon RDS write snapshot data to @{bucketName}",
        ),
        // The export task is run by the snapshot-export principal RDS's own export page
        // writes into the role's trust policy, narrowed to the account whose snapshots are
        // exported.
        assume_role_policy_document_template: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"export.rds.amazonaws.com"},"Action":"sts:AssumeRole","Condition":{"StringEquals":{"aws:SourceAccount":"@{accountId}"}}}]}"#,
        // The export role's permissions name the very bucket the acquisition parameterises,
        // so they are published as an inline policy rather than as a managed one.
        managed_policy_arns: &[],
        max_session_duration: DEFAULT_MAX_SESSION_DURATION_SECONDS,
        parameters: &[
            PublishedTemplateParameter {
                name: "RoleName",
                parameter_type: "String",
                description: "Name of the export role to create",
                is_required: true,
                default_value: None,
                immutable: false,
            },
            PublishedTemplateParameter {
                name: "accountId",
                parameter_type: "String",
                description: "Account whose DB snapshots the service exports",
                is_required: true,
                default_value: None,
                immutable: false,
            },
            PublishedTemplateParameter {
                name: "bucketName",
                parameter_type: "String",
                description: "Name of the Amazon S3 bucket the service exports snapshot data to",
                is_required: true,
                default_value: None,
                immutable: false,
            },
        ],
        // The bucket policy AWS's "Providing access to an Amazon S3 bucket" step writes for a
        // snapshot export: the object actions on the bucket's contents and the bucket's own
        // listing and location, over the bucket and everything in it.
        inline_policies: &[PublishedInlinePolicyTemplate {
            policy_name: "RDSExportPolicy",
            policy_document: r#"{"Version":"2012-10-17","Statement":[{"Sid":"ExportPolicy","Effect":"Allow","Action":["s3:PutObject*","s3:ListBucket","s3:GetObject*","s3:DeleteObject*","s3:GetBucketLocation"],"Resource":["arn:aws:s3:::@{bucketName}","arn:aws:s3:::@{bucketName}/*"]}]}"#,
        }],
    },
    PublishedRoleTemplate {
        managed_by_value: "secretsmanager.amazonaws.com",
        template_name: "AWSSecretsManagerRotationRoleTemplate",
        major_version: 1,
        minor_version: 0,
        template_version_id: "AVTAH5R2VBQ7CMJYLX4ZE",
        description: "Service role that lets AWS Secrets Manager rotate a secret in your account on your behalf",
        role_name_pattern: "@{RoleName}",
        // A rotation role is a service role, so it is filed under the path AWS reserves for
        // one, the same path the other service-role templates here publish.
        role_path_pattern: "/service-role/",
        role_description_pattern: Some(
            "Rotation role that lets AWS Secrets Manager rotate the @{resourceType} \
             credentials in @{region} under the @{adminType} rotation strategy",
        ),
        // The rotation is run by Secrets Manager itself, narrowed to the account whose secret
        // is rotated.
        assume_role_policy_document_template: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"secretsmanager.amazonaws.com"},"Action":"sts:AssumeRole","Condition":{"StringEquals":{"aws:SourceAccount":"@{accountId}"}}}]}"#,
        // The rotation role's permissions name the very secret the acquisition parameterises,
        // so they are published as an inline policy rather than as a managed one.
        managed_policy_arns: &[],
        max_session_duration: DEFAULT_MAX_SESSION_DURATION_SECONDS,
        parameters: &[
            PublishedTemplateParameter {
                name: "RoleName",
                parameter_type: "String",
                description: "Name of the rotation role to create",
                is_required: true,
                default_value: None,
                immutable: false,
            },
            PublishedTemplateParameter {
                name: "accountId",
                parameter_type: "String",
                description: "Account whose secret the service rotates",
                is_required: true,
                default_value: None,
                immutable: false,
            },
            PublishedTemplateParameter {
                name: "region",
                parameter_type: "String",
                description: "Region whose Secrets Manager endpoint rotates the secret",
                // The rotation runs wherever the secret lives, so a caller that names no
                // Region leaves the grant to every Region the secret can be rotated from.
                is_required: false,
                default_value: None,
                immutable: false,
            },
            PublishedTemplateParameter {
                name: "resourceType",
                parameter_type: "String",
                description: "Type of resource whose credentials the rotated secret holds",
                is_required: false,
                default_value: None,
                immutable: false,
            },
            PublishedTemplateParameter {
                name: "adminType",
                parameter_type: "String",
                description: "Whether rotation signs in with the rotated credentials themselves or with a superuser secret",
                is_required: false,
                default_value: None,
                immutable: false,
            },
            PublishedTemplateParameter {
                name: "CMK_ENABLED",
                parameter_type: "String",
                description: "Whether the secret is encrypted with a customer managed key rather than with the service's own",
                is_required: false,
                // The service encrypts a secret with its own key unless the account names a
                // customer managed one, which is what this parameter turns on.
                default_value: Some("false"),
                immutable: false,
            },
            PublishedTemplateParameter {
                name: "kmsKeyArn",
                // "The data type of the parameter. Valid values are String, StringList,
                // Number, NumberList, Arn, and ArnList" (`ParameterDefinition$Type`): a key is
                // addressed by its ARN, which is the type the publisher declares.
                parameter_type: "Arn",
                description: "ARN of the customer managed key the secret is encrypted with",
                is_required: false,
                // A caller that names no customer managed key leaves the key grant over every
                // key the rotation reaches through Secrets Manager, which the embedded
                // policy's own condition narrows to this service.
                default_value: Some("*"),
                immutable: false,
            },
        ],
        // The rotation permissions AWS's "Permissions for rotation" page writes for the
        // rotation role: reading a secret's metadata and versions, writing a new version and
        // moving the staging labels, over the secrets of the account and Region the
        // acquisition parameterises — and, for a secret encrypted with a customer managed key,
        // decrypting and re-encrypting it through Secrets Manager itself.
        inline_policies: &[PublishedInlinePolicyTemplate {
            policy_name: "SecretRotationPermissionPolicy",
            policy_document: r#"{"Version":"2012-10-17","Statement":[{"Sid":"SecretRotationPolicy","Effect":"Allow","Action":["secretsmanager:DescribeSecret","secretsmanager:GetSecretValue","secretsmanager:PutSecretValue","secretsmanager:UpdateSecretVersionStage"],"Resource":"arn:aws:secretsmanager:@{region}:@{accountId}:secret:*"},{"Sid":"SecretEncryptionKeyPolicy","Effect":"Allow","Action":["kms:Decrypt","kms:DescribeKey","kms:GenerateDataKey"],"Resource":"@{kmsKeyArn}","Condition":{"StringEquals":{"kms:ViaService":"secretsmanager.@{region}.amazonaws.com"}}}]}"#,
        }],
    },
];

/// The published role template `template_arn` names, or `None` where
/// [`PUBLISHED_ROLE_TEMPLATES`] carries none under that ARN.
///
/// The ARN is matched VERBATIM: it is the handle the publishing service minted rather than
/// an IAM entity name, so there is no case to fold.
pub fn published_role_template(template_arn: &str) -> Option<&'static PublishedRoleTemplate> {
    PUBLISHED_ROLE_TEMPLATES
        .iter()
        .find(|template| template.arn() == template_arn)
}

/// The minor version of the published role template `template_arn` that a request naming
/// `minor_version` addresses, or `None` where the catalog carries no such template or no
/// such version of it.
///
/// A request that names no minor version addresses the template's default — "if you do not
/// specify a minor version, the service uses the template's default minor version"
/// (`AcquireRole$TemplateMinorVersion`) — which for a catalog entry is the one version it
/// carries ([`PublishedRoleTemplate`]).
pub fn published_role_template_version(
    template_arn: &str,
    minor_version: Option<i32>,
) -> Option<RoleTemplateVersion> {
    let template = published_role_template(template_arn)?;
    match minor_version {
        Some(named) if named != template.minor_version => None,
        _ => Some(template.version()),
    }
}
