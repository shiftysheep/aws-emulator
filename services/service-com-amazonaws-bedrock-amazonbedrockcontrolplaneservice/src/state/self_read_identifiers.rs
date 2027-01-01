// SPDX-License-Identifier: CC0-1.0

//! The identifier members this service reads ITSELF, and the fixed sentence each answers
//! for a value it could not read as the identifier of the resource that member names.
//!
//! Amazon Bedrock reads the identifier a caller submits to such a member ahead of the
//! constraints the model declares for it, and answers one of its own short sentences for a
//! value it cannot read — never the `N validation error(s) detected: Value '…' at '…'
//! failed to satisfy constraint: …` envelope a constraint violation is worded in. The two
//! say different things to a client: the first reports an identifier the service could not
//! use, the second reports which member broke which modelled rule, and a client that
//! branches on the shape of the message takes the wrong branch when one arrives where the
//! other belongs.
//!
//! WHICH member forms are read this way, and what each answers, is RECORDED
//! (`simparity-wire-aws-v1`) rather than modelled — nothing in the model marks the
//! difference, and the corpus records both answers for members the model declares
//! identically — so this is a catalog ([`SELF_READ_IDENTIFIER_SHAPES`]) keyed by the
//! `@pattern` the model declares for the SHAPE reached at the member. The shape is what the
//! entry is keyed by, so it reaches every operation, member path and binding that reaches
//! that shape — the ones a recorded cause names and the ones it does not — rather than the
//! one operation a report happened to cite, and a shape whose expression changes in the
//! model stops matching a stale entry.
//!
//! WHICH values one covers follows from the member's own form, which
//! `crate::service`'s seam reads off the same expression:
//!
//! * a member whose form admits NOTHING BUT that resource's ARN has no second spelling to
//!   fall back on, so every value it refuses is one this service could not read as the ARN,
//!   and the sentence covers all of them;
//! * a member whose form admits a bare identifier BESIDE the ARN is handed one of two
//!   spellings: a value spelled as that resource's own ARN is one this service DOES read,
//!   so what the member's form refused is the shape of the resource id inside it — which
//!   only the modelled constraint states — while a value that is no such ARN leaves this
//!   service nothing to read, and draws the sentence
//!   ([`SelfReadIdentifier::reads_as_the_arn`]).
//!
//! Both halves are recorded: the corpus records the modelled constraint envelope for a
//! `model-invocation-job` ARN whose resource id is outside the member's form, and this
//! service's own sentence for a value submitted to that same member that is no ARN at all.
//!
//! WHICH of a family's sentences a covered value draws follows from the ARN's own FIELDS and
//! not from the clause the member's expression broke ([`SelfReadIdentifier::sentence_for`]): a
//! value whose REGION FIELD names a region this endpoint does not serve is placed at another
//! endpoint and will not be served here, which a family whose region this service reads words
//! its own way ([`SelfReadIdentifier::not_served`]), while every other covered value — one
//! carrying no region field to disagree with among them, a field no region could be included —
//! is an identifier this service could not read. WHICH values carry a region field to read is
//! the FAMILY's own reading, and each of them reads one only off a value this service reads as
//! an ARN at all — one no longer than [`super::ARN_READ_MAX_LENGTH`].
//!
//! Recorded too: the export of a policy version answers the region sentence for a
//! policy ARN of another region this service READS whatever its expression then makes of the
//! service namespace, the policy id or the version behind that field; the sentence for
//! an unreadable ARN for a value naming this endpoint's own region that it could not read; and
//! that same sentence for one too long to read as an ARN.
//!
//! WHICH OPERATIONS answer an entry's sentence is recorded too
//! ([`SelfReadIdentifier::operations`]): Amazon Bedrock's control plane answers one endpoint
//! out of several layers that read a submitted identifier, so an entry whose sentence only
//! some operations are recorded answering names them, and every other operation reaching that
//! shape keeps the refusal the model's own constraints word.

use super::*;

/// The ARN resource type an Automated Reasoning policy is named by, as
/// `AutomatedReasoningPolicyArn` spells it before the policy's own id (see
/// [`super::automated_reasoning_policy_arn`]).
pub const AUTOMATED_REASONING_POLICY_RESOURCE_TYPE: &str = "automated-reasoning-policy";

/// The ARN resource type a TRUSTED ACCESS PROGRAM is named by, as
/// `TrustedAccessProgramIdentifier` spells it before the program's own id
/// (`smithy_query(query="shape",shape="TrustedAccessProgramIdentifier")`). The programs are
/// AWS's own — their ARNs carry no region and the account field `aws` — so no member
/// carrying one names a region to compare.
pub const TRUSTED_ACCESS_PROGRAM_RESOURCE_TYPE: &str = "trusted-access-program";

/// `AutomatedReasoningPolicyArn`'s `@pattern`, as the model declares it
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyArn")`): the `policyArn` of
/// every operation that addresses a policy or one of its children, on a URI label and as the
/// listing's filter alike. Admits NOTHING but the ARN, optionally carrying the version
/// suffix a cut version is addressed by.
pub const AUTOMATED_REASONING_POLICY_ARN_PATTERN: &str = "^arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?$";

/// `ModelInvocationJobIdentifier`'s `@pattern`, as the model declares it
/// (`smithy_query(query="shape",shape="ModelInvocationJobIdentifier")`): the `jobIdentifier`
/// of a batch inference job's read and stop. Admits the job's ARN and the bare twelve
/// character id beside it.
pub const MODEL_INVOCATION_JOB_IDENTIFIER_PATTERN: &str =
    "^((arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:model-invocation-job/)?[a-z0-9]{12})$";

/// `CustomModelDeploymentIdentifier`'s `@pattern`, as the model declares it
/// (`smithy_query(query="shape",shape="CustomModelDeploymentIdentifier")`): the
/// `customModelDeploymentIdentifier` of a custom model deployment's read, delete and update.
/// Admits the deployment's ARN and the bare `ModelDeploymentName` beside it.
pub const CUSTOM_MODEL_DEPLOYMENT_IDENTIFIER_PATTERN: &str = "^(arn:aws(|-us-gov|-cn|-iso|-iso-b):bedrock:[a-z0-9-]{1,20}:[0-9]{12}:custom-model-deployment/[a-z0-9]{12})|^([0-9a-zA-Z][_-]?){1,63}$";

/// `TrustedAccessProgramIdentifier`'s `@pattern`, as the model declares it
/// (`smithy_query(query="shape",shape="TrustedAccessProgramIdentifier")`): the
/// `programIdentifier` of every trusted access program operation. Admits the program's own
/// id and the ARN that names it beside it.
pub const TRUSTED_ACCESS_PROGRAM_IDENTIFIER_PATTERN: &str =
    "^([a-z0-9]+-[a-z0-9-]+|arn:aws(-[^:]+)?:bedrock::aws:trusted-access-program/[a-z0-9]+-[a-z0-9-]+)$";

/// What this service answers for a value submitted to a trusted access program's
/// `programIdentifier` that it could not read as the identifier of a program.
///
/// RECORDED behaviour, not a modelled rule: the corpus records Amazon Bedrock answering 400
/// `ValidationException` with exactly this sentence — the full stop included — for such a
/// value on the account application and the account enrollment alike. A CONSTANT,
/// interpolating no part of the request: it names neither the value, nor the member that
/// carried it, nor the expression that member declares.
pub const TRUSTED_ACCESS_PROGRAM_IDENTIFIER_INVALID: &str =
    "Invalid trusted access program identifier.";

/// `ProjectIdentifier`'s `@pattern`, as the model declares it
/// (`smithy_query(query="shape",shape="ProjectIdentifier")`): the `projectIdentifier` of every
/// operation that addresses a project. Admits the project's ARN and the bare project id
/// beside it.
pub const PROJECT_IDENTIFIER_PATTERN: &str =
    "^([a-zA-Z0-9_-]+|arn:aws(-[^:]+)?:bedrock:[0-9a-z-]{1,20}:[0-9]{12}:project/[a-zA-Z0-9_-]+)$";

/// `ModelIdentifier`'s `@pattern`, as the model declares it
/// (`smithy_query(query="shape",shape="ModelIdentifier")`): the `modelIdentifier` of the
/// custom model operations. Admits a `custom-model` ARN, a `foundation-model` ARN and a bare
/// model name beside them.
pub const MODEL_IDENTIFIER_PATTERN: &str = "^arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:(([0-9]{12}:custom-model/((imported)|([a-z0-9-]{1,63}[.]{1}[a-z0-9-]{1,63}))(([:][a-z0-9-]{1,63}){0,2})?/[a-z0-9]{12})|(:foundation-model/([a-z0-9-]{1,63}[.]{1}[a-z0-9-]{1,63}([.]?[a-z0-9-]{1,63})([:][a-z0-9-]{1,63}){0,2})))|(([a-z0-9-]{1,63}[.]{1}[a-z0-9-]{1,63}([.]?[a-z0-9-]{1,63})([:][a-z0-9-]{1,63}){0,2}))|(([0-9a-zA-Z][_-]?)+)$";

/// `BaseModelIdentifier`'s `@pattern`, as the model declares it
/// (`smithy_query(query="shape",shape="BaseModelIdentifier")`): the `baseModelIdentifier` a
/// customization job names the model it trains from by. The same two ARN forms
/// [`MODEL_IDENTIFIER_PATTERN`] admits, with a bare model name beside them.
pub const BASE_MODEL_IDENTIFIER_PATTERN: &str = "^(arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:(([0-9]{12}:custom-model/([a-z0-9-]{1,63}[.]{1}[a-z0-9-]{1,63}([.]?[a-z0-9-]{1,63})([:][a-z0-9-]{1,63}){0,2})/[a-z0-9]{12})|(:foundation-model/[a-z0-9-]{1,63}[.]{1}[a-z0-9-]{1,63}([:][a-z0-9-]{1,63}){0,2})))|([a-z0-9-]{1,63}[.]{1}[a-z0-9-]{1,63}([.]?[a-z0-9-]{1,63})([:][a-z0-9-]{1,63}){0,2})|(([0-9a-zA-Z][_-]?)+)$";

/// Whether `value` is an ARN this service reads as naming ONE MODEL: a `custom-model` or a
/// `foundation-model` ARN ([`BASE_MODEL_RESOURCES`], the two ARN forms the model-identifying
/// members admit) carrying a model id behind its resource type.
///
/// The FAMILY's own reading, for the reason
/// [`SelfReadIdentifier::reads_another_endpoint`] is one: a model is named by an ARN of either
/// of two resource types, which one `resource_type` cannot say. What the id behind the type
/// SPELLS — its characters, its length and the version suffix behind it — is the member's own
/// expression, which the modelled walk states its own clause for, so it is not read here.
#[must_use]
pub fn model_arn_reads_as_a_model(value: &str) -> bool {
    ::service_common::arn::parse_of(value, ARN_NAMESPACE).is_some_and(|arn| {
        BASE_MODEL_RESOURCES.contains(&arn.resource_type())
            && !arn
                .resource
                .split(['/', ':'])
                .nth(1)
                .unwrap_or_default()
                .is_empty()
    })
}

/// WHICH values an entry's sentence covers, beside the operations that answer it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusedValues {
    /// EVERY value the member's form refuses: a member admitting nothing but the resource's
    /// ARN has no second spelling to fall back on, so each of them is one this service could
    /// not read as that identifier.
    OutsideTheMembersForm,
    /// Only a value this service does not read as the ARN OF A RESOURCE of that type: one
    /// that is no ARN, one naming another resource type or another service, and one that
    /// names the type with NO resource id behind it, which names no resource at all.
    ///
    /// What the id SPELLS — its characters, its length, and the version suffix behind it — is
    /// the member's own expression, which the modelled walk ahead of every handler refuses
    /// already, so it is not read again here. So an ARN that names a resource of this type
    /// keeps the clause the model's own constraint words for whatever its id then fails.
    ///
    /// A value outside the member's own `@LENGTH` is covered whatever it spells: this service
    /// reads such a member ahead of EVERY constraint the model declares for it, so a value no
    /// identifier of that length could be is one it could not read, exactly as a value outside
    /// its expression is.
    NoArnOfItsResourceType,
}

/// One member FORM this service reads the identifier of itself: the shape reached there,
/// the resource its ARN names, the sentence a value this service could not read as that
/// identifier is refused with, the operations that answer it and the values it covers.
#[derive(Debug)]
pub struct SelfReadIdentifier {
    /// The `@pattern` the model declares for the shape — this entry's key, and the shape's
    /// identity in the model.
    pub pattern: &'static str,
    /// The ARN resource type that shape names: what a value has to be the ARN of for this
    /// service to have read it ([`SelfReadIdentifier::reads_as_the_arn`]).
    pub resource_type: &'static str,
    /// The fixed sentence the refusal states for a value this service could not read as the
    /// resource's ARN at all, or one naming a resource of THIS endpoint whose form the member
    /// refused.
    pub sentence: &'static str,
    /// The fixed sentence a refused value this service READ as an ARN of this family placing a
    /// resource at an endpoint it does not serve states instead
    /// ([`SelfReadIdentifier::sentence_for`]), for a family whose endpoint this service reads;
    /// `None` for one whose refusals are recorded stating [`Self::sentence`] whichever endpoint
    /// the value names.
    ///
    /// The two say different things to a caller: one reports an identifier this endpoint could
    /// not read, the other an ARN it read and will not serve because the resource it names
    /// lives at another endpoint. RECORDED per family, like the sentence beside it.
    pub not_served: Option<&'static str>,
    /// The fixed sentence a refused value SPELLED as an ARN ([`super::spelled_as_an_arn`])
    /// states instead, for a family whose refusals word the two apart; `None` for one whose
    /// refusals are recorded stating [`Self::sentence`] however the value is spelled.
    ///
    /// The two say different things to a caller: one reports an ARN this service could not use,
    /// the other an identifier of that resource it could not read — and a family that admits a
    /// bare identifier beside the ARN is handed both kinds of value. RECORDED per family, like
    /// the sentence beside it: the corpus records the DELETE of a custom model answering the
    /// model-identifier sentence for a value that is no ARN and
    /// [`super::PROVIDED_ARN_INVALID`] for one spelled as an ARN that names no model, over one
    /// member and one operation.
    pub arn_sentence: Option<&'static str>,
    /// How this family reads a value as its own ARN naming an endpoint this service does not
    /// serve — taking the value and the region the request addresses — beside the sentence
    /// such a value states ([`Self::not_served`]).
    ///
    /// The FAMILY's own reading, because which fields place one of its resources, and what its
    /// own resource ids look like, is the family's rule and not this catalog's. `None` where
    /// [`Self::not_served`] is.
    pub reads_another_endpoint: Option<fn(&str, &str) -> bool>,
    /// How this family reads a value as the ARN of ONE of its resources, where what its
    /// resource field holds is more than a type and a non-empty id
    /// ([`Self::reads_the_arn_of_a_resource`], which is the reading for a family that states
    /// none of its own).
    ///
    /// The FAMILY's own reading, for the reason [`Self::reads_another_endpoint`] is: an
    /// Automated Reasoning policy is addressed by the ARN of one REVISION of it, so a resource
    /// field carrying something other than a policy id with the version of a cut version behind
    /// it names no policy revision anywhere — while what that id and that version SPELL is the
    /// member's own expression, which the modelled walk states its own clause for. Read beside
    /// [`RefusedValues::NoArnOfItsResourceType`], which is the coverage that asks it.
    pub reads_the_resource: Option<fn(&str) -> bool>,
    /// The operations whose refusals this service is recorded wording with [`Self::sentence`]
    /// rather than with the modelled constraint envelope, or EMPTY for a form every operation
    /// reaching the shape words that way.
    ///
    /// Amazon Bedrock's control plane answers one endpoint out of several layers that read a
    /// submitted identifier, and which one is in front of an operation is a property of THAT
    /// OPERATION: the corpus records the export of a policy version answering one of this
    /// family's own sentences for a `policyArn` the member's form refuses, and the read of a
    /// policy,
    /// the listing of its build workflows, the listing of its test cases and the delete of one
    /// answering the modelled constraint envelope for the same class of value — over one
    /// shape, one member name and one binding. So an entry whose sentence only some
    /// operations answer names them, and every other operation reaching that shape falls
    /// through to the next entry for the shape.
    pub operations: &'static [&'static str],
    /// Which of the values the member's form refuses this entry's sentence covers.
    pub refused: RefusedValues,
}

impl SelfReadIdentifier {
    /// Whether `operation` is one whose refusals this entry words
    /// ([`SelfReadIdentifier::operations`]).
    ///
    /// An entry naming no operation words every operation reaching its shape. For one that
    /// names them, a refusal reached with NO operation in hand — the framework seam handed
    /// the violations alone — is not one of them, which leaves the answer every operation
    /// outside the entry gives.
    #[must_use]
    pub fn words(&self, operation: Option<&str>) -> bool {
        self.operations.is_empty()
            || operation.is_some_and(|name| self.operations.contains(&name))
    }

    /// Whether this entry's sentence is the answer for `value`, as the values it covers say.
    ///
    /// [`RefusedValues::OutsideTheMembersForm`] covers a value this service could not read as
    /// the resource's ARN, which for a member admitting a bare identifier BESIDE the ARN is
    /// every value that is no such ARN ([`Self::reads_as_the_arn`]) and for a member admitting
    /// nothing but the ARN (`requires_an_arn`) is every value the form refused.
    /// [`RefusedValues::NoArnOfItsResourceType`] covers a value outside the member's own
    /// `@length` (`outside_the_length`), and otherwise only a value this service does not read
    /// as the ARN of a resource of the entry's own type ([`Self::reads_one_of_its_resources`]).
    #[must_use]
    pub fn answers(&self, value: &str, requires_an_arn: bool, outside_the_length: bool) -> bool {
        match self.refused {
            RefusedValues::OutsideTheMembersForm => {
                requires_an_arn || !self.reads_as_the_arn(value)
            }
            RefusedValues::NoArnOfItsResourceType => {
                outside_the_length || !self.reads_one_of_its_resources(value)
            }
        }
    }

    /// The sentence this entry states for `value`, refused on a request addressing `region`
    /// (`None` where the layer wording the refusal is not handed the request).
    ///
    /// [`Self::not_served`] where this family READ the value as its own ARN naming an endpoint
    /// this service does not serve ([`Self::reads_another_endpoint`]) — whatever the member's
    /// expression then made of what the ARN spells — then [`Self::arn_sentence`] where the value
    /// is SPELLED as an ARN ([`super::spelled_as_an_arn`]), for a family that words an ARN it
    /// could not use apart from an identifier it could not read, and [`Self::sentence`] for
    /// every other value the member's form refused: a value this service did not read as one of
    /// the family's ARNs at all has no endpoint in it to place.
    #[must_use]
    pub fn sentence_for(&self, value: &str, region: Option<&str>) -> &'static str {
        let elsewhere = region
            .zip(self.reads_another_endpoint)
            .is_some_and(|(region, reads)| reads(value, region));
        match (self.not_served, self.arn_sentence) {
            (Some(not_served), _) if elsewhere => not_served,
            (_, Some(arn_sentence)) if spelled_as_an_arn(value) => arn_sentence,
            _ => self.sentence,
        }
    }

    /// Whether `value` is an ARN of this entry's resource type that NAMES a resource: one
    /// carrying a resource id behind the type.
    ///
    /// The id is the resource field behind its type, up to the first `:` — the ARN of a
    /// VERSION of the resource carries the version there, which is part of what the member's
    /// own form rules on rather than part of the id.
    #[must_use]
    pub fn reads_the_arn_of_a_resource(&self, value: &str) -> bool {
        ::service_common::arn::parse_of(value, ARN_NAMESPACE).is_some_and(|arn| {
            arn.resource_type() == self.resource_type
                && !arn
                    .resource
                    .split(['/', ':'])
                    .nth(1)
                    .unwrap_or_default()
                    .is_empty()
        })
    }

    /// Whether `value` is an ARN this service reads as naming ONE resource of this entry's
    /// family: its own reading where it states one ([`Self::reads_the_resource`]), and
    /// otherwise an ARN of the entry's resource type carrying a resource id
    /// ([`Self::reads_the_arn_of_a_resource`]).
    ///
    /// What the family's reading adds is the rest of what its resource field holds: a family
    /// addressed by the ARN of one REVISION of a resource reads the version behind the id too,
    /// so a value carrying something else there is one it could not read — a value no resource
    /// of that family could be named by, at this endpoint or any other.
    #[must_use]
    pub fn reads_one_of_its_resources(&self, value: &str) -> bool {
        match self.reads_the_resource {
            Some(reads) => reads(value),
            None => self.reads_the_arn_of_a_resource(value),
        }
    }

    /// Whether `value` is an ARN of this service's own namespace naming a resource of this
    /// entry's type — one this service READ, whatever the member's modelled form then made
    /// of the resource id inside it.
    ///
    /// The parse is `service_common::arn`'s one parse, so no two services disagree about
    /// what an ARN is or which one is theirs.
    #[must_use]
    pub fn reads_as_the_arn(&self, value: &str) -> bool {
        ::service_common::arn::parse_of(value, ARN_NAMESPACE)
            .is_some_and(|arn| arn.resource_type() == self.resource_type)
    }
}

/// The member forms this service reads an identifier of itself, each with the sentence the
/// corpus records it answering.
///
/// A CATALOG, for the reason this module's header states: the model declares these shapes
/// exactly as it declares the identifier shapes whose refusals keep the modelled constraint
/// envelope, so only what the service's refusals are recorded stating tells them apart.
pub const SELF_READ_IDENTIFIER_SHAPES: &[SelfReadIdentifier] = &[
    // `AutomatedReasoningPolicyArn`, on the EXPORT of a policy version: the corpus records that
    // operation answering one of TWO sentences for a `policyArn` its member's form refuses, and
    // which one follows from the ARN's own fields rather than from the clause the form broke.
    //
    // A value this service could not read as the ARN of a policy revision — one that is no ARN,
    // one past the member's own length, one whose addressing fields are not a policy's, and one
    // whose resource field carries something other than a version where the version of a cut
    // version belongs — is an identifier it could not use ([`super::PROVIDED_ARN_INVALID`]). A
    // value whose REGION FIELD names another region, read off a value this service reads as an
    // ARN at all, is one it
    // will not serve, which is
    // the region sentence ([`ARN_INVALID_FOR_SERVICE_REGION`]) — the same answer the export
    // gives a well-formed ARN of another region ahead of its lookup
    // (`crate::ops::export_automated_reasoning_policy_version`) and an ARN of a partition this
    // endpoint does not serve draws one layer earlier (`crate::service`), because being placed
    // at another endpoint is one answer however the member's expression rules on the service
    // namespace, the policy id or the version that ARN carries.
    //
    // ONLY that operation: the corpus records the read of a policy, the listing of its build
    // workflows, the listing of its test cases and the delete of one answering the modelled
    // constraint envelope for an ARN that NAMES a policy.
    SelfReadIdentifier {
        pattern: AUTOMATED_REASONING_POLICY_ARN_PATTERN,
        resource_type: AUTOMATED_REASONING_POLICY_RESOURCE_TYPE,
        sentence: PROVIDED_ARN_INVALID,
        not_served: Some(ARN_INVALID_FOR_SERVICE_REGION),
        arn_sentence: None,
        reads_another_endpoint: Some(policy_arn_names_another_endpoint),
        reads_the_resource: Some(policy_arn_reads_as_a_policy_revision),
        operations: &["ExportAutomatedReasoningPolicyVersion"],
        refused: RefusedValues::OutsideTheMembersForm,
    },
    // `AutomatedReasoningPolicyArn` on every OTHER operation, for the values this service does
    // not read as the ARN of a policy REVISION: the corpus records the read of a policy
    // answering this sentence for such a value, and the modelled constraint envelope for an ARN
    // that NAMES one and whose form the member refused otherwise — so what this service reads
    // ahead of the walk is the revision the ARN names, and what the policy id and the version
    // behind it spell is the model's own rule. The same sentence an identifier this service read
    // and could not resolve draws ([`super::PROVIDED_ARN_INVALID`]), the two being one answer to
    // a caller: the ARN is not one this service can use.
    //
    // A value whose resource field holds more than a policy id with a cut version's version
    // behind it ([`super::policy_arn_reads_as_a_revision`]) is one of the values it could not
    // read: no policy of any endpoint is named by such an ARN, so there is nothing for the
    // member's expression to state a clause about.
    SelfReadIdentifier {
        pattern: AUTOMATED_REASONING_POLICY_ARN_PATTERN,
        resource_type: AUTOMATED_REASONING_POLICY_RESOURCE_TYPE,
        sentence: PROVIDED_ARN_INVALID,
        not_served: None,
        arn_sentence: None,
        reads_another_endpoint: None,
        reads_the_resource: Some(policy_arn_reads_as_a_policy_revision),
        operations: &[],
        refused: RefusedValues::NoArnOfItsResourceType,
    },
    // `ModelInvocationJobIdentifier`. The corpus records the stop of a batch inference job
    // answering the sentence its own handler answers for an identifier it could not use
    // ([`super::JOB_ARN_INVALID`]) for a `jobIdentifier` that is no ARN of the job — so the
    // layer that refuses such a value, the modelled walk ahead of the handler or the handler
    // itself, does not change the words.
    SelfReadIdentifier {
        pattern: MODEL_INVOCATION_JOB_IDENTIFIER_PATTERN,
        resource_type: MODEL_INVOCATION_JOB_RESOURCE_TYPE,
        sentence: JOB_ARN_INVALID,
        not_served: None,
        arn_sentence: None,
        reads_another_endpoint: None,
        reads_the_resource: None,
        operations: &[],
        refused: RefusedValues::OutsideTheMembersForm,
    },
    // `CustomModelDeploymentIdentifier`. The corpus records the READ and the DELETE of a
    // custom model deployment answering the sentence their own handlers answer for an
    // identifier they could not use ([`super::CUSTOM_MODEL_DEPLOYMENT_IDENTIFIER_INVALID`])
    // for a `customModelDeploymentIdentifier` outside the member's own `@length` — so the
    // layer that refuses such a value, the modelled walk ahead of the handler or the handler
    // itself, does not change the words. The member admits the deployment's ARN beside the
    // bare name, so what it covers is a value this service does not read as that ARN: a value
    // spelled as the deployment's ARN whose id the member's form refused keeps the clause the
    // model's own constraint words.
    //
    // Except for the REGION: the corpus records the read answering the region sentence for a
    // value of ARN form naming a region this endpoint does not serve, whatever the member's
    // form then made of the deployment id — the same two sentences the policy family's export
    // answers, read the same way ([`super::arn_region_field_names_another_region`]).
    SelfReadIdentifier {
        pattern: CUSTOM_MODEL_DEPLOYMENT_IDENTIFIER_PATTERN,
        resource_type: CUSTOM_MODEL_DEPLOYMENT_RESOURCE_TYPE,
        sentence: CUSTOM_MODEL_DEPLOYMENT_IDENTIFIER_INVALID,
        not_served: Some(ARN_INVALID_FOR_SERVICE_REGION),
        arn_sentence: None,
        reads_another_endpoint: Some(arn_region_field_names_another_region),
        reads_the_resource: None,
        operations: &["GetCustomModelDeployment", "DeleteCustomModelDeployment"],
        refused: RefusedValues::OutsideTheMembersForm,
    },
    // `TrustedAccessProgramIdentifier`.
    SelfReadIdentifier {
        pattern: TRUSTED_ACCESS_PROGRAM_IDENTIFIER_PATTERN,
        resource_type: TRUSTED_ACCESS_PROGRAM_RESOURCE_TYPE,
        sentence: TRUSTED_ACCESS_PROGRAM_IDENTIFIER_INVALID,
        not_served: None,
        arn_sentence: None,
        reads_another_endpoint: None,
        reads_the_resource: None,
        operations: &[],
        refused: RefusedValues::OutsideTheMembersForm,
    },
    // `ProjectIdentifier`. The corpus records the ARCHIVE of a project answering this service's
    // own ARN sentence ([`super::PROVIDED_ARN_INVALID`]) for a `projectIdentifier` outside the
    // member's own `@length` — so that read runs ahead of the modelled walk, exactly as the
    // other families' do. The member admits the project's ARN beside the bare id, so what it
    // covers is a value this service does not read as the ARN OF A PROJECT: an ARN that names
    // one, whose id the member's form then refused, keeps the clause the model's own constraint
    // words.
    //
    // ONLY that operation: the corpus records the project data-retention storage put stating
    // the modelled constraint envelope for its own members (`super::super::service::validation`
    // catalogues it as such), so which layer is in front of an operation is a property of THAT
    // operation here as it is for the policy family.
    SelfReadIdentifier {
        pattern: PROJECT_IDENTIFIER_PATTERN,
        resource_type: PROJECT_RESOURCE_TYPE,
        sentence: PROVIDED_ARN_INVALID,
        not_served: None,
        // The project family states ONE sentence however the value is spelled: the sentence it
        // answers an identifier it could not read with already reports the ARN, so there is no
        // second wording to pick between.
        arn_sentence: None,
        reads_another_endpoint: None,
        reads_the_resource: None,
        operations: &["ArchiveProject"],
        refused: RefusedValues::NoArnOfItsResourceType,
    },
    // `ModelIdentifier`. The corpus records the DELETE of a custom model answering TWO sentences
    // for a `modelIdentifier` its member's form refuses, and which one follows from whether the
    // value is SPELLED as an ARN: a value that is not draws the sentence its own
    // handler answers for an identifier it could not read
    // ([`super::INVALID_MODEL_IDENTIFIER_MESSAGE`], recorded for a `modelIdentifier` outside the
    // member's own `@length`), and a value spelled as an ARN that names no model draws
    // the ARN sentence ([`super::PROVIDED_ARN_INVALID`]) — so the layer that refuses such a
    // value, the modelled walk ahead of the handler or the handler itself, does not change the
    // words. The member admits two ARN forms and a bare model name, so what it covers is a value
    // this service does not read as the ARN of a model at all
    // ([`model_arn_reads_as_a_model`]): an ARN that names one, whose id the member's form then
    // refused, keeps the clause the model's own constraint words.
    SelfReadIdentifier {
        pattern: MODEL_IDENTIFIER_PATTERN,
        resource_type: CUSTOM_MODEL_RESOURCE_TYPE,
        sentence: INVALID_MODEL_IDENTIFIER_MESSAGE,
        not_served: None,
        arn_sentence: Some(PROVIDED_ARN_INVALID),
        reads_another_endpoint: None,
        reads_the_resource: Some(model_arn_reads_as_a_model),
        operations: &["DeleteCustomModel"],
        refused: RefusedValues::NoArnOfItsResourceType,
    },
    // `BaseModelIdentifier`, the same family read at the member a CUSTOMIZATION job names the
    // model it trains from by: the corpus records that create answering the model-identifier
    // sentence for a `baseModelIdentifier` outside the member's own `@length`, which is the
    // sentence its own handler answers for a base model it could not read. One family, one
    // rule, so the ARN half the delete is recorded wording is read here too.
    SelfReadIdentifier {
        pattern: BASE_MODEL_IDENTIFIER_PATTERN,
        resource_type: CUSTOM_MODEL_RESOURCE_TYPE,
        sentence: INVALID_MODEL_IDENTIFIER_MESSAGE,
        not_served: None,
        arn_sentence: Some(PROVIDED_ARN_INVALID),
        reads_another_endpoint: None,
        reads_the_resource: Some(model_arn_reads_as_a_model),
        operations: &["CreateModelCustomizationJob"],
        refused: RefusedValues::NoArnOfItsResourceType,
    },
];

/// The members this service reads a submitted ARN off that the model constrains by NO
/// EXPRESSION AT ALL, keyed by the operation whose refusals the corpus records this service's
/// own ARN sentence for and the member path carrying it.
///
/// The other half of [`SELF_READ_IDENTIFIER_SHAPES`], keyed differently because there is
/// nothing else to key it by: `ResourcePolicyResourceArn` declares a `@length` and no
/// `@pattern` (`smithy_query(query="operation",operation="GetResourcePolicy")`), so the whole
/// form the model declares for it is that bound and the documented "Amazon Resource Name (ARN)
/// of the resource" the member carries — which is the same reading
/// `crate::service`'s `carries_an_arn` takes of such a member. Every value the member's form
/// refuses is therefore one past that bound, and this service reads the ARN ahead of it: the
/// corpus records the READ of a resource policy answering [`super::PROVIDED_ARN_INVALID`] for a
/// `resourceArn` past the member's own `@length`.
///
/// Keyed by the OPERATION for the reason the entries above are: one of several layers that read
/// a submitted ARN is in front of each operation, and which one is a property of that
/// operation. An operation not listed here keeps the refusal the model's own constraint words.
///
/// What the entry covers is a value this service could NOT read as an ARN at all
/// ([`read_as_an_arn`]): the corpus records the read of a resource policy answering the member's
/// own length clause for an ARN it READ that is merely past that bound, and this sentence for a
/// value of another spelling — so what it reports is that the value is no ARN it can use, and
/// what the model's own bound reports is an ARN that is too long.
pub const SELF_READ_ARN_MEMBERS: &[(&str, &str)] = &[("GetResourcePolicy", "resourceArn")];

/// The sentence `operation` answers for `value`, submitted to its member `member_path`, where
/// that member carries an ARN this service reads itself and the model constrains it by no
/// expression ([`SELF_READ_ARN_MEMBERS`]).
#[must_use]
pub fn unreadable_arn_member(
    operation: Option<&str>,
    member_path: &str,
    value: &str,
) -> Option<&'static str> {
    let operation = operation?;
    let catalogued = SELF_READ_ARN_MEMBERS
        .iter()
        .any(|(named, member)| *named == operation && *member == member_path);
    (catalogued && !read_as_an_arn(value)).then_some(PROVIDED_ARN_INVALID)
}

/// The entry `pattern` is the key of, if this service reads the identifier of that shape
/// itself.
///
/// Compared as the WHOLE expression rather than by a substring of it: a member whose form
/// names several resource families — the taggable resource ARN names a dozen — is not a
/// member whose identifier this service reads as one resource's, so matching the shape
/// exactly is what keeps an entry to the shape it was recorded for.
///
/// The FIRST entry for the shape, which for a shape the corpus records one operation wording
/// its own way is that operation's ([`self_read_identifier_for`] is the reading that takes
/// the operation into account).
#[must_use]
pub fn self_read_identifier(pattern: &str) -> Option<&'static SelfReadIdentifier> {
    SELF_READ_IDENTIFIER_SHAPES
        .iter()
        .find(|identifier| identifier.pattern == pattern)
}

/// The entry that words `operation`'s refusals of a value submitted to the member form
/// `pattern`: the first entry for that shape the operation is one of
/// ([`SelfReadIdentifier::words`]).
///
/// `None` for an operation no entry for the shape words, which leaves the refusal the
/// model's own constraints word.
#[must_use]
pub fn self_read_identifier_for(
    pattern: &str,
    operation: Option<&str>,
) -> Option<&'static SelfReadIdentifier> {
    SELF_READ_IDENTIFIER_SHAPES
        .iter()
        .find(|identifier| identifier.pattern == pattern && identifier.words(operation))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every entry's key is the expression of ONE shape, and the catalog is read by that
    /// whole expression, so no entry reaches a member whose form merely mentions its
    /// resource type.
    #[test]
    fn the_catalog_is_keyed_by_the_whole_declared_expression() {
        for identifier in SELF_READ_IDENTIFIER_SHAPES {
            let found =
                self_read_identifier_for(identifier.pattern, identifier.operations.first().copied());
            assert!(
                found.is_some_and(|found| found.sentence == identifier.sentence),
                "case {:?}: the catalog must answer its own entry, got {found:?}",
                identifier.pattern
            );
            assert!(
                identifier
                    .pattern
                    .contains(&format!(":{}/", identifier.resource_type)),
                "case {:?}: the entry's expression must name {:?} as its ARN's resource type",
                identifier.pattern,
                identifier.resource_type
            );
        }
        // The taggable resource ARN names a dozen resource families, this catalog's two ARN
        // families among them, and is no member whose identifier this service reads.
        let taggable = "^(arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:(automated-reasoning-policy|model-invocation-job)/[a-z0-9]{12})$";
        assert!(
            self_read_identifier(taggable).is_none(),
            "case the taggable resource ARN: a form naming several families is not an entry"
        );
    }

    /// RULE, the OPERATION, VALUE and REGION halves together: the sentence a value submitted
    /// to one member form draws is the first entry for that shape the OPERATION is one of,
    /// answered only for the VALUES that entry records covering, and stated as the refusal the
    /// ARN's own fields name — so one shape states its own sentence on the operation recorded
    /// for it and the modelled constraint envelope elsewhere, states it for a value that is no
    /// ARN while leaving an ARN the member's form refuses to the model's own rule, and reports
    /// an ARN naming another region as one this endpoint will not serve rather than as one it
    /// could not read.
    #[test]
    fn an_entry_words_the_operations_and_the_values_it_names() {
        /// The region the requests below address, so a row naming another one is an ARN of a
        /// region this endpoint does not serve.
        const HOME: &str = "us-west-2";
        let policy_arn_of = |region: &str, id: &str| {
            format!("arn:aws:bedrock:{region}:000000000000:automated-reasoning-policy/{id}")
        };
        let policy_arn = |id: &str| policy_arn_of(HOME, id);
        // (case, the operation, the value, whether it is outside the member's length, the
        // sentence the form answers)
        /// One case: the operation a refusal was reached for, the value it refused, whether
        /// that value is outside the member's own length, and the sentence it draws.
        type Case = (&'static str, Option<&'static str>, String, bool, Option<&'static str>);
        let rows: Vec<Case> = vec![
            (
                "the export, for an ARN whose policy id is not one",
                Some("ExportAutomatedReasoningPolicyVersion"),
                policy_arn("NOT-A-POLICY-ID"),
                false,
                Some(PROVIDED_ARN_INVALID),
            ),
            (
                "the export, for an ARN carrying a version that is not one",
                Some("ExportAutomatedReasoningPolicyVersion"),
                format!("{}:0", policy_arn("abcdef123456")),
                false,
                Some(PROVIDED_ARN_INVALID),
            ),
            (
                "the export, for a value that is no ARN",
                Some("ExportAutomatedReasoningPolicyVersion"),
                "a".repeat(2048),
                false,
                Some(PROVIDED_ARN_INVALID),
            ),
            (
                "the export, for an ARN past the member's length",
                Some("ExportAutomatedReasoningPolicyVersion"),
                policy_arn(&"a".repeat(4096)),
                true,
                Some(PROVIDED_ARN_INVALID),
            ),
            (
                "the export, for an ARN of another region whose policy id is not one",
                Some("ExportAutomatedReasoningPolicyVersion"),
                policy_arn_of("eu-west-1", "NOT-AN-ID"),
                false,
                Some(ARN_INVALID_FOR_SERVICE_REGION),
            ),
            (
                // Past the member's own bound: that bound is read ahead of anything inside the
                // value, so the region field behind it places nothing.
                "the export, for an ARN of another region carrying an id past that ARN's length",
                Some("ExportAutomatedReasoningPolicyVersion"),
                policy_arn_of("eu-west-1", &"a".repeat(2048)),
                true,
                Some(PROVIDED_ARN_INVALID),
            ),
            (
                "the export, for an ARN of another region naming a policy",
                Some("ExportAutomatedReasoningPolicyVersion"),
                policy_arn_of("eu-west-1", "abcdef123456"),
                false,
                Some(ARN_INVALID_FOR_SERVICE_REGION),
            ),
            (
                "the export, for an ARN of another region past the member's length",
                Some("ExportAutomatedReasoningPolicyVersion"),
                policy_arn_of("ap-southeast-2", &"a".repeat(4096)),
                true,
                Some(PROVIDED_ARN_INVALID),
            ),
            (
                "the export, for an ARN of another region carrying a version that is not one",
                Some("ExportAutomatedReasoningPolicyVersion"),
                format!("{}:0", policy_arn_of("eu-central-1", "abcdef123456")),
                false,
                Some(ARN_INVALID_FOR_SERVICE_REGION),
            ),
            (
                "the export, for an ARN of another region carrying the version it cut",
                Some("ExportAutomatedReasoningPolicyVersion"),
                format!("{}:3", policy_arn_of("eu-central-1", "abcdef123456")),
                false,
                Some(ARN_INVALID_FOR_SERVICE_REGION),
            ),
            (
                "the export, for an ARN of a partition this endpoint does not serve, id too wide",
                Some("ExportAutomatedReasoningPolicyVersion"),
                format!(
                    "arn:aws-cn:bedrock:{HOME}:000000000000:automated-reasoning-policy/abcdef1234567"
                ),
                false,
                Some(ARN_INVALID_FOR_SERVICE_REGION),
            ),
            (
                // Inside what this service reads as an ARN, so the region field behind it
                // places what the value names however wide the resource field runs.
                "the export, for an ARN of another region whose resource field fills its extent",
                Some("ExportAutomatedReasoningPolicyVersion"),
                policy_arn_of("eu-west-1", &"a".repeat(25)),
                false,
                Some(ARN_INVALID_FOR_SERVICE_REGION),
            ),
            (
                // Longer than any value this service reads as an ARN, so its region field
                // places nothing.
                "the export, for an ARN of another region whose resource field is far past it",
                Some("ExportAutomatedReasoningPolicyVersion"),
                policy_arn_of("eu-west-1", &"a".repeat(1900)),
                false,
                Some(PROVIDED_ARN_INVALID),
            ),
            (
                "the export, for an ARN of another region one character past that extent",
                Some("ExportAutomatedReasoningPolicyVersion"),
                policy_arn_of("eu-west-1", &"a".repeat(26)),
                false,
                Some(ARN_INVALID_FOR_SERVICE_REGION),
            ),
            (
                "the export, for an ARN of another region whose account field is no account",
                Some("ExportAutomatedReasoningPolicyVersion"),
                "arn:aws:bedrock:eu-west-1:0:automated-reasoning-policy/abcdef123456".to_string(),
                false,
                Some(ARN_INVALID_FOR_SERVICE_REGION),
            ),
            (
                // The resource field's own spelling is not what the region is read off: this
                // value places a resource in another region whether or not the type behind
                // it carries an id.
                "the export, for an ARN of another region naming the type with no policy id",
                Some("ExportAutomatedReasoningPolicyVersion"),
                policy_arn_of("eu-west-1", ""),
                false,
                Some(ARN_INVALID_FOR_SERVICE_REGION),
            ),
            (
                // The region FIELD is what places the resource, and a field no region could
                // be places it nowhere: it names neither this endpoint nor another, so what
                // carries it is a value this service could not read.
                "the export, for an ARN whose region field is past a region's length",
                Some("ExportAutomatedReasoningPolicyVersion"),
                policy_arn_of(&"a".repeat(21), "abcdef123456"),
                false,
                Some(PROVIDED_ARN_INVALID),
            ),
            (
                "the export, for an ARN whose region field is region-shaped at its bound",
                Some("ExportAutomatedReasoningPolicyVersion"),
                policy_arn_of(&"a".repeat(20), "abcdef123456"),
                false,
                Some(ARN_INVALID_FOR_SERVICE_REGION),
            ),
            (
                // A field carrying characters no region does is no region either.
                "the export, for an ARN whose region field is spelled in another case",
                Some("ExportAutomatedReasoningPolicyVersion"),
                policy_arn_of("EU-WEST-1", "abcdef123456"),
                false,
                Some(PROVIDED_ARN_INVALID),
            ),
            (
                // The IAM role ARN carries an EMPTY region field, which names no region to
                // disagree with: a partition-global resource is written that way.
                "the export, for an ARN of another service carrying no region",
                Some("ExportAutomatedReasoningPolicyVersion"),
                "arn:aws:iam::000000000000:role/not-a-policy".to_string(),
                false,
                Some(PROVIDED_ARN_INVALID),
            ),
            (
                // The service NAMESPACE is not this service's, so the value names no policy
                // whatever is behind it — and its region field still places what it names at
                // an endpoint this one does not serve.
                "the export, for an ARN of another namespace naming another region",
                Some("ExportAutomatedReasoningPolicyVersion"),
                "arn:aws:bedrock-x:eu-west-1:000000000000:automated-reasoning-policy/abcdef123456"
                    .to_string(),
                false,
                Some(ARN_INVALID_FOR_SERVICE_REGION),
            ),
            (
                "the export, for an ARN of another namespace naming this endpoint's region",
                Some("ExportAutomatedReasoningPolicyVersion"),
                format!(
                    "arn:aws:bedrock-x:{HOME}:000000000000:automated-reasoning-policy/abcdef123456"
                ),
                false,
                Some(PROVIDED_ARN_INVALID),
            ),
            (
                "a read, for a value that is no ARN",
                Some("GetAutomatedReasoningPolicy"),
                "a".repeat(2048),
                false,
                Some(PROVIDED_ARN_INVALID),
            ),
            (
                "a read, for an ARN whose policy id is not one",
                Some("GetAutomatedReasoningPolicy"),
                policy_arn("NOT-A-POLICY-ID"),
                false,
                None,
            ),
            (
                "a read, for an ARN naming the policy type with no policy id behind it",
                Some("GetAutomatedReasoningPolicy"),
                policy_arn(""),
                false,
                Some(PROVIDED_ARN_INVALID),
            ),
            (
                // The resource field holds a policy id and the version of a cut version, so a
                // field padded past that extent names no policy revision anywhere — which is a
                // value this service could not read rather than an id its expression refused.
                "a read, for an ARN whose resource field is padded past a revision's extent",
                Some("GetAutomatedReasoningPolicy"),
                policy_arn(&"a".repeat(1024)),
                false,
                Some(PROVIDED_ARN_INVALID),
            ),
            (
                "a read, for an ARN whose resource field fills that extent",
                Some("GetAutomatedReasoningPolicy"),
                policy_arn(&"a".repeat(AUTOMATED_REASONING_POLICY_RESOURCE_MAX_LENGTH)),
                false,
                None,
            ),
            (
                "a read, for an ARN one character past that extent",
                Some("GetAutomatedReasoningPolicy"),
                policy_arn(&"a".repeat(AUTOMATED_REASONING_POLICY_RESOURCE_MAX_LENGTH + 1)),
                false,
                Some(PROVIDED_ARN_INVALID),
            ),
            (
                "a read, for an ARN whose policy id is padded PAST the member's length",
                Some("GetAutomatedReasoningPolicy"),
                policy_arn(&"a".repeat(4096)),
                true,
                Some(PROVIDED_ARN_INVALID),
            ),
            (
                "a read, for an ARN of another service",
                Some("GetAutomatedReasoningPolicy"),
                "arn:aws:iam::000000000000:role/not-a-policy".to_string(),
                false,
                Some(PROVIDED_ARN_INVALID),
            ),
            (
                "a test-case delete, for an ARN carrying a version that is not one",
                Some("DeleteAutomatedReasoningPolicyTestCase"),
                format!("{}:0", policy_arn("abcdef123456")),
                false,
                None,
            ),
            (
                "a test-case listing, for an ARN of another resource of this service",
                Some("ListAutomatedReasoningPolicyTestCases"),
                "arn:aws:bedrock:us-west-2:000000000000:model-invocation-job/abcdef123456"
                    .to_string(),
                false,
                Some(PROVIDED_ARN_INVALID),
            ),
            (
                "a build-workflow listing, for a bare identifier",
                Some("ListAutomatedReasoningPolicyBuildWorkflows"),
                "abcdef123456".to_string(),
                false,
                Some(PROVIDED_ARN_INVALID),
            ),
            (
                "a read, for an ARN of another region whose policy id is not one",
                Some("GetAutomatedReasoningPolicy"),
                policy_arn_of("eu-west-1", "NOT-A-POLICY-ID"),
                false,
                None,
            ),
            (
                "no operation in hand, for a value that is no ARN",
                None,
                "a".repeat(2048),
                false,
                Some(PROVIDED_ARN_INVALID),
            ),
        ];
        for (case, operation, value, outside_the_length, sentence) in rows {
            let found = self_read_identifier_for(AUTOMATED_REASONING_POLICY_ARN_PATTERN, operation)
                .filter(|identifier| identifier.answers(&value, true, outside_the_length))
                .map(|identifier| identifier.sentence_for(&value, Some(HOME)));
            assert_eq!(
                found, sentence,
                "case {case:?}: expected {sentence:?}, got {found:?}"
            );
        }
        // With NO region in hand — the layer handed the violations alone — the refusal states
        // the identifier this service could not read, which is every value's answer there.
        let export = self_read_identifier_for(
            AUTOMATED_REASONING_POLICY_ARN_PATTERN,
            Some("ExportAutomatedReasoningPolicyVersion"),
        )
        .expect("the export words the policy ARN's refusals");
        for value in [
            policy_arn_of("eu-west-1", "NOT-A-POLICY-ID"),
            policy_arn("NOT-A-POLICY-ID"),
        ] {
            assert_eq!(
                export.sentence_for(&value, None),
                PROVIDED_ARN_INVALID,
                "case {value:?}: with no region in hand the refusal states the identifier it \
                 could not read"
            );
        }
        // An entry naming no operation words every operation reaching its shape, whatever the
        // operation and with none in hand.
        let job = self_read_identifier(MODEL_INVOCATION_JOB_IDENTIFIER_PATTERN)
            .expect("the batch inference job identifier is in the catalog");
        for operation in [
            Some("StopModelInvocationJob"),
            Some("GetModelInvocationJob"),
            None,
        ] {
            assert!(
                job.words(operation),
                "case {operation:?}: an entry naming no operation words every one of them"
            );
        }
    }

    /// The ARN half: an entry reads a value spelled as its resource's ARN, whatever the
    /// resource id inside it is, and reads nothing else.
    #[test]
    fn an_entry_reads_an_arn_of_its_own_resource_only() {
        let job = self_read_identifier(MODEL_INVOCATION_JOB_IDENTIFIER_PATTERN)
            .expect("the batch inference job identifier is in the catalog");
        // (case, value, whether this service reads it as the job's ARN)
        let rows: &[(&str, &str, bool)] = &[
            (
                "the job's own ARN",
                "arn:aws:bedrock:us-east-1:000000000000:model-invocation-job/abcdef123456",
                true,
            ),
            (
                "the job's ARN with a resource id outside the member's form",
                "arn:aws:bedrock:us-east-1:000000000000:model-invocation-job/NOT-AN-ID",
                true,
            ),
            (
                "the job's ARN in another partition",
                "arn:aws-cn:bedrock:cn-north-1:000000000000:model-invocation-job/abcdef123456",
                true,
            ),
            (
                "an ARN of another resource of this service",
                "arn:aws:bedrock:us-east-1:000000000000:evaluation-job/abcdef123456",
                false,
            ),
            (
                "an ARN of another service",
                "arn:aws:iam::000000000000:role/model-invocation-job",
                false,
            ),
            ("a bare identifier", "abcdef123456", false),
            ("a value no identifier admits", &"r".repeat(1200), false),
            ("the empty value", "", false),
        ];
        for (case, value, reads) in rows {
            assert_eq!(
                job.reads_as_the_arn(value),
                *reads,
                "case {case:?}: expected reads_as_the_arn {reads}, got {}",
                job.reads_as_the_arn(value)
            );
        }
    }
}
