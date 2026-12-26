// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of Amazon Transcribe's CUSTOM-INPUT estate: the custom
//! vocabulary an `AWS::Transcribe::Vocabulary` declares, the medical custom vocabulary an
//! `AWS::Transcribe::MedicalVocabulary` declares, the vocabulary filter an
//! `AWS::Transcribe::VocabularyFilter` declares and the Call Analytics category an
//! `AWS::Transcribe::CallAnalyticsCategory` declares. One file of [`super`]'s per-type arms,
//! dispatched to by its `Provisioner::TranscribeResource` variant, which carries which of the
//! four the declaration is ([`Resource`]).
//!
//! ## What identifies each of them
//!
//! Every one of the four is addressed by the NAME its own declaration states and by nothing
//! else: `CreateVocabulary`, `CreateMedicalVocabulary` and `GetVocabulary` each take a
//! `VocabularyName`, `CreateVocabularyFilter` a `VocabularyFilterName` and
//! `CreateCallAnalyticsCategory` a `CategoryName`
//! (`smithy_query(query="operation",operation="CreateVocabulary,CreateMedicalVocabulary,\
//! CreateVocabularyFilter,CreateCallAnalyticsCategory",model_path="services/\
//! service-com-amazonaws-transcribe-transcribe/smithy-model/\
//! com-amazonaws-transcribe-transcribe.json")`), and none of those creates mints an
//! identifier of its own. What each type publishes is the resource's ARN, which Amazon
//! Transcribe builds around that name
//! (`arn:<partition>:transcribe:<region>:<account>:<type>/<name>`, the resource-type ARN
//! formats that service's own tagging API takes), so the ARN is computed from the declaration
//! here ([`transcribe_arn`]) exactly as that service builds one and nothing re-points it.
//!
//! Every call this module makes therefore addresses the resource by the NAME inside that ARN
//! ([`declared_name`]) rather than by the whole identifier.
//!
//! ## What each lifecycle is held open on
//!
//! A custom vocabulary and a medical custom vocabulary are NOT ready when their create
//! answers: "the processing state of your custom vocabulary. If the state is READY, you can
//! use the custom vocabulary in a `StartTranscriptionJob` request"
//! (`VocabularyState`), and a create answers one `PENDING` — so the resource's creation is
//! held open until that service reports it `READY` ([`transcribe_resource_readiness`]) and the
//! values the type publishes are read off it then ([`transcribe_ready_attributes`]).
//!
//! A vocabulary filter and a Call Analytics category carry no such state: each create answers
//! a resource a transcription request may name straight away, so both are ready as the call
//! answers.
//!
//! ## What a name the account already holds reports
//!
//! Every one of these creates refuses a name of its family the account already holds
//! (`ConflictException`). This type's PROVIDER does not pass that service's report about its
//! own namespace on: what the failed resource carries is the handler's own account of the
//! resource it was asked to create, naming the identifier the declaration asked for, under the
//! already-exists class ([`already_held`]).
//!
//! ## What a changed declaration reaches
//!
//! Each of the four has an update of its own — `UpdateVocabulary`, `UpdateMedicalVocabulary`,
//! `UpdateVocabularyFilter` and `UpdateCallAnalyticsCategory` — which takes the resource's own
//! name together with the content it is rebuilt from, so a changed declaration is applied to
//! the resource the stack created rather than replacing it. The NAME is not among those
//! members, so a declaration stating another name asks for a different resource and replaces
//! this one ([`super::super::template::name_is_create_only`]); a vocabulary FILTER's
//! `LanguageCode` is in that same position, that call taking no language at all
//! ([`super::super::template::replacement_properties`]).

use super::*;

/// Which of the four Amazon Transcribe custom-input resources a declaration is, carried by the
/// one `Provisioner` variant these arms are reached through so the four share one set of arms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resource {
    /// `AWS::Transcribe::Vocabulary`.
    Vocabulary,
    /// `AWS::Transcribe::MedicalVocabulary`.
    MedicalVocabulary,
    /// `AWS::Transcribe::VocabularyFilter`.
    VocabularyFilter,
    /// `AWS::Transcribe::CallAnalyticsCategory`.
    CallAnalyticsCategory,
}

/// The custom VOCABULARY: the list of terms a transcription request names to improve how
/// Amazon Transcribe recognises them.
pub(in crate::state) const TRANSCRIBE_VOCABULARY: &str = "AWS::Transcribe::Vocabulary";

/// The MEDICAL custom vocabulary: the same for Amazon Transcribe Medical, built from a file
/// rather than from terms stated inline.
pub(in crate::state) const TRANSCRIBE_MEDICAL_VOCABULARY: &str =
    "AWS::Transcribe::MedicalVocabulary";

/// The vocabulary FILTER: the list of words a transcription request masks or removes.
pub(in crate::state) const TRANSCRIBE_VOCABULARY_FILTER: &str =
    "AWS::Transcribe::VocabularyFilter";

/// The Call Analytics CATEGORY: the rules a Call Analytics job's transcript is matched
/// against.
pub(in crate::state) const TRANSCRIBE_CALL_ANALYTICS_CATEGORY: &str =
    "AWS::Transcribe::CallAnalyticsCategory";

/// Which of the four a resource type is, or `None` for a type that is not one of this
/// family's — the catalogue [`super::provisioner_for`] falls through to.
///
/// The ONE reading of those names, so the registry of recognised types, the return-value
/// catalogue and the provisioning arms cannot disagree about which type is which resource.
pub(in crate::state) fn resource_of(resource_type: &str) -> Option<Resource> {
    match resource_type {
        TRANSCRIBE_VOCABULARY => Some(Resource::Vocabulary),
        TRANSCRIBE_MEDICAL_VOCABULARY => Some(Resource::MedicalVocabulary),
        TRANSCRIBE_VOCABULARY_FILTER => Some(Resource::VocabularyFilter),
        TRANSCRIBE_CALL_ANALYTICS_CATEGORY => Some(Resource::CallAnalyticsCategory),
        _ => None,
    }
}

/// Every `AWS::Transcribe::*` type a template may declare, in one list: the catalogue of
/// recognised types ([`crate::state::resource_types`]) and the catalogue of the types this
/// emulator publishes return values for
/// ([`crate::state::template::IMPLEMENTED_RESOURCE_TYPES`]) are each checked against it, so a
/// type this file registers is recognised at submit AND provisioned.
#[cfg(test)]
const EVERY_TRANSCRIBE_TYPE: &[&str] = &[
    TRANSCRIBE_CALL_ANALYTICS_CATEGORY,
    TRANSCRIBE_MEDICAL_VOCABULARY,
    TRANSCRIBE_VOCABULARY,
    TRANSCRIBE_VOCABULARY_FILTER,
];

/// Amazon Transcribe's signing name and `X-Amz-Target` prefix, from its own model
/// (`sigv4Name: transcribe`, service shape `Transcribe`, protocol `awsJson1_1`) — the wire
/// these calls are written on, as that service's own suites drive it.
const TRANSCRIBE_SIGNING_NAME: &str = "transcribe";
const TRANSCRIBE_TARGET_PREFIX: &str = "Transcribe";

/// The ARN namespace Amazon Transcribe names its resources under (that model's
/// `awsService.arnNamespace`, which is also its signing name).
const TRANSCRIBE_ARN_NAMESPACE: &str = "transcribe";

/// The `<type>` segment of each resource's ARN, as the Amazon Transcribe resource-type ARN
/// formats spell this family's `<type>/<name>` path.
const VOCABULARY_ARN_PATH: &str = "vocabulary";
const MEDICAL_VOCABULARY_ARN_PATH: &str = "medical-vocabulary";
const VOCABULARY_FILTER_ARN_PATH: &str = "vocabulary-filter";
const CALL_ANALYTICS_CATEGORY_ARN_PATH: &str = "analytics-category";

/// The operations these arms call, as Amazon Transcribe's own model names them.
const CREATE_VOCABULARY: &str = "CreateVocabulary";
const UPDATE_VOCABULARY: &str = "UpdateVocabulary";
const GET_VOCABULARY: &str = "GetVocabulary";
const DELETE_VOCABULARY: &str = "DeleteVocabulary";
const CREATE_MEDICAL_VOCABULARY: &str = "CreateMedicalVocabulary";
const UPDATE_MEDICAL_VOCABULARY: &str = "UpdateMedicalVocabulary";
const GET_MEDICAL_VOCABULARY: &str = "GetMedicalVocabulary";
const DELETE_MEDICAL_VOCABULARY: &str = "DeleteMedicalVocabulary";
const CREATE_VOCABULARY_FILTER: &str = "CreateVocabularyFilter";
const UPDATE_VOCABULARY_FILTER: &str = "UpdateVocabularyFilter";
const GET_VOCABULARY_FILTER: &str = "GetVocabularyFilter";
const DELETE_VOCABULARY_FILTER: &str = "DeleteVocabularyFilter";
const CREATE_CALL_ANALYTICS_CATEGORY: &str = "CreateCallAnalyticsCategory";
const UPDATE_CALL_ANALYTICS_CATEGORY: &str = "UpdateCallAnalyticsCategory";
const GET_CALL_ANALYTICS_CATEGORY: &str = "GetCallAnalyticsCategory";
const DELETE_CALL_ANALYTICS_CATEGORY: &str = "DeleteCallAnalyticsCategory";

/// The error codes Amazon Transcribe answers about a resource it does not hold: the
/// `NotFoundException` its reads model, and the `BadRequestException` whose own documentation
/// covers an entity that "doesn't exist" — which is the shape that service's absent-resource
/// answers actually carry.
const TRANSCRIBE_NOT_FOUND: &str = "NotFoundException";
const TRANSCRIBE_BAD_REQUEST: &str = "BadRequestException";

/// The clause every one of this service's absent-resource sentences carries, whichever family
/// words it ("The requested vocabulary couldn't be found. Check the vocabulary name and try
/// your request again.", "The category that you've specified couldn't be found. Check the
/// category name and try your request again.").
///
/// Read BESIDE the code, not instead of it: `BadRequestException` is the one shape that service
/// words BOTH an absent resource and a malformed request with, so the code alone cannot say
/// which of the two was answered. The clause carries no value from the request — none of those
/// sentences names the resource asked about — so reading it decides nothing about the caller's
/// own input.
const ABSENT_RESOURCE_CLAUSE: &str = "be found. Check the ";

/// Whether a refusal says Amazon Transcribe holds no such resource, rather than that the
/// request was wrong.
fn resource_is_absent(refusal: &Refusal) -> bool {
    refusal.code == TRANSCRIBE_NOT_FOUND
        || (refusal.code == TRANSCRIBE_BAD_REQUEST
            && refusal.message.contains(ABSENT_RESOURCE_CLAUSE))
}

/// The error code Amazon Transcribe answers for a name the account already holds
/// (`ConflictException`, the modelled 409 of every one of these creates: "A resource already
/// exists with this name. Resource names must be unique within an Amazon Web Services
/// account").
pub(in crate::state) const TRANSCRIBE_CONFLICT: &str = "ConflictException";

/// The clause this service's "that name is already taken" sentences carry, whichever family
/// words it ("The requested vocabulary filter name already exists. Use a different vocabulary
/// filter name.", "The category name that you've requested already exists. Change the category
/// name and try your request again.").
///
/// Read beside the code for the reason [`ABSENT_RESOURCE_CLAUSE`] is: the families do not all
/// answer the collision under the modelled conflict code — the Call Analytics category family
/// words it as a `BadRequestException` — so the code alone cannot say which refusal was
/// answered. The clause carries no value from the request: neither sentence names the resource
/// asked about.
const ALREADY_HELD_CLAUSE: &str = "already exists";

/// Whether a refusal says the name the declaration asks for is already held by a resource of
/// that family, rather than that the request was wrong.
fn name_is_already_held(refusal: &Refusal) -> bool {
    refusal.code == TRANSCRIBE_CONFLICT
        || (refusal.code == TRANSCRIBE_BAD_REQUEST
            && refusal.message.contains(ALREADY_HELD_CLAUSE))
}
/// The sentence this type's provider words a name already in use with, and the class it files
/// that collision under.
///
/// The provider names the RESOURCE it was asked for and states that it is already there — its
/// own account of the collision rather than that service's sentence about its own namespace, and
/// rather than the uniform already-exists sentence most providers report
/// ([`super::already_in_use`]). Recorded behaviour, read from the `ResourceStatusReason` of the
/// failed resource of a second stack declaring a name the account already holds (in the
/// behavioral corpus `simparity-behavioral-aws-v1`, checks
/// `cloudformation__transcribe.deploy-transcribe-vocabulary-filter-duplicate-name-rejected-\
/// leaving-original` and
/// `cloudformation__transcribe.deploy-transcribe-call-analytics-category-duplicate-name-\
/// rejected-leaving-original`, each of which reads the quoted handler message and the
/// `HandlerErrorCode` out of that reason and holds the pair to
/// `('Resource "<the declared name>" already exists', 'AlreadyExists')` — the declared name being
/// the one variable part, which those checks normalise before comparing). Amazon Transcribe's own
/// sentences for the same condition ("The requested vocabulary filter name already exists. Use a
/// different vocabulary filter name.", "The category name that you've requested already exists.
/// Change the category name and try your request again.") are NOT what those reasons carry, and
/// neither is the uniform sentence: answering either fails both checks. The fixed text is the
/// provider's; the one variable part is the name the declaration asked for.
///
/// The refusal keeps the modelled CONFLICT code of those creates ([`TRANSCRIBE_CONFLICT`], "A
/// resource already exists with this name. Resource names must be unique within an Amazon Web
/// Services account"), whichever of its codes the family answered the collision under, and the
/// class is stated per type beside the rest of the per-type reporting
/// ([`super::Provisioner::handler_error_class`] maps that code onto the already-exists class for
/// these types). Answering the already-exists CODE here instead would replace this sentence with
/// CloudFormation's own report of WHICH STACK holds the name
/// ([`super::super::provisioning::already_managed_reason`] is reached for that class alone),
/// which is not what those recorded resources carry: the holder there is another stack of the
/// Region and the reason is still the handler's own sentence.
fn already_held(name: &str) -> Refusal {
    Refusal {
        code: TRANSCRIBE_CONFLICT.to_string(),
        message: format!("Resource \"{name}\" already exists"),
    }
}

/// The members every one of these calls addresses its resource by, which are also the
/// properties the declaring types state the name in.
const VOCABULARY_NAME_MEMBER: &str = "VocabularyName";
const VOCABULARY_FILTER_NAME_MEMBER: &str = "VocabularyFilterName";
const CATEGORY_NAME_MEMBER: &str = "CategoryName";

/// The member every read of a vocabulary reports its processing state in, and the value that
/// state settles at once the build has succeeded (modelled `VocabularyState`:
/// `FAILED | PENDING | READY`).
const VOCABULARY_STATE_MEMBER: &str = "VocabularyState";
const VOCABULARY_STATE_PENDING: &str = "PENDING";
const VOCABULARY_STATE_READY: &str = "READY";

/// The member a vocabulary whose build FAILED carries that service's account of the failure
/// in, which is the sentence such a resource's failure is reported with.
const FAILURE_REASON_MEMBER: &str = "FailureReason";

/// The member a Call Analytics category's own read reports the category under
/// (`CategoryProperties`).
const CATEGORY_PROPERTIES_MEMBER: &str = "CategoryProperties";

/// The member every one of these creates takes its tag set as: the `[{Key, Value}]` list that
/// model's own `Tag` shape spells ([`tags_as_list`] with [`UPPER_CASED_TAG`]).
const TAGS_MEMBER: &str = "Tags";

/// The attribute every one of the four types publishes, which is also what its `Ref` returns:
/// the resource's ARN — the handle every tagging call of that service takes for one of these
/// resources.
pub(in crate::state) const TRANSCRIBE_ARN_ATTRIBUTE: &str = "Arn";

/// The members the three vocabulary families' reads report the instants and the built file's
/// location in, which those types publish under the same names.
const LAST_MODIFIED_TIME_MEMBER: &str = "LastModifiedTime";
const DOWNLOAD_URI_MEMBER: &str = "DownloadUri";

/// The members a Call Analytics category's own `CategoryProperties` reports its two instants
/// in, which that type publishes under the same names.
const CREATE_TIME_MEMBER: &str = "CreateTime";
const LAST_UPDATE_TIME_MEMBER: &str = "LastUpdateTime";

/// What a published value is carried as on that service's own wire, so the text an attribute
/// reports is read the one way that kind of value is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reported {
    /// A string member, reported as it came.
    Text,
    /// A `@timestamp` member, which a JSON protocol carries as a value rather than as text
    /// ([`instant_text`] is the one reading of that direction).
    Instant,
}

/// The values a resource of this family publishes BESIDE its ARN, as
/// `(attribute, member, how it is carried)` — the read-only members that service's own read of
/// the resource reports, under the names the declaring type publishes them as.
///
/// In the SORTED order a resource's own attribute map holds them, so the names
/// [`published_attributes`] reports are the keys a resource really answers
/// ([`crate::state::template::published_attribute_names`] is held to exactly that).
const VOCABULARY_REPORTED: &[(&str, &str, Reported)] = &[
    (DOWNLOAD_URI_MEMBER, DOWNLOAD_URI_MEMBER, Reported::Text),
    (
        LAST_MODIFIED_TIME_MEMBER,
        LAST_MODIFIED_TIME_MEMBER,
        Reported::Instant,
    ),
    (
        VOCABULARY_STATE_MEMBER,
        VOCABULARY_STATE_MEMBER,
        Reported::Text,
    ),
];
const VOCABULARY_FILTER_REPORTED: &[(&str, &str, Reported)] = &[
    (DOWNLOAD_URI_MEMBER, DOWNLOAD_URI_MEMBER, Reported::Text),
    (
        LAST_MODIFIED_TIME_MEMBER,
        LAST_MODIFIED_TIME_MEMBER,
        Reported::Instant,
    ),
];
const CALL_ANALYTICS_CATEGORY_REPORTED: &[(&str, &str, Reported)] = &[
    (CREATE_TIME_MEMBER, CREATE_TIME_MEMBER, Reported::Instant),
    (
        LAST_UPDATE_TIME_MEMBER,
        LAST_UPDATE_TIME_MEMBER,
        Reported::Instant,
    ),
];

/// The values a resource of `resource` publishes beside its ARN.
fn reported_values(resource: Resource) -> &'static [(&'static str, &'static str, Reported)] {
    match resource {
        Resource::Vocabulary | Resource::MedicalVocabulary => VOCABULARY_REPORTED,
        Resource::VocabularyFilter => VOCABULARY_FILTER_REPORTED,
        Resource::CallAnalyticsCategory => CALL_ANALYTICS_CATEGORY_REPORTED,
    }
}

/// The attribute names a resource of `resource` publishes: its ARN, which the naming rules
/// compute from the declaration, and the read-only values that service's own read reports
/// ([`reported_values`]).
///
/// `Arn` sorts before every one of those names, so each list is in the sorted order a
/// resource's attribute map holds them in — which
/// [`tests::published_attributes_are_the_arn_and_the_reported_values`] holds these to.
const VOCABULARY_ATTRIBUTES: &[&str] = &[
    TRANSCRIBE_ARN_ATTRIBUTE,
    DOWNLOAD_URI_MEMBER,
    LAST_MODIFIED_TIME_MEMBER,
    VOCABULARY_STATE_MEMBER,
];
const VOCABULARY_FILTER_ATTRIBUTES: &[&str] = &[
    TRANSCRIBE_ARN_ATTRIBUTE,
    DOWNLOAD_URI_MEMBER,
    LAST_MODIFIED_TIME_MEMBER,
];
const CALL_ANALYTICS_CATEGORY_ATTRIBUTES: &[&str] = &[
    TRANSCRIBE_ARN_ATTRIBUTE,
    CREATE_TIME_MEMBER,
    LAST_UPDATE_TIME_MEMBER,
];

/// The attribute names a resource of `resource` publishes.
pub(in crate::state) fn published_attributes(resource: Resource) -> &'static [&'static str] {
    match resource {
        Resource::Vocabulary | Resource::MedicalVocabulary => VOCABULARY_ATTRIBUTES,
        Resource::VocabularyFilter => VOCABULARY_FILTER_ATTRIBUTES,
        Resource::CallAnalyticsCategory => CALL_ANALYTICS_CATEGORY_ATTRIBUTES,
    }
}

/// [`published_attributes`] keyed by the resource TYPE, for the catalogue of what each published
/// type's schema declares ([`crate::state::template::published_attribute_names`]): `None` for a
/// type that is not one of this family's, which is the answer that catalogue falls through on.
///
/// One lookup rather than two, so the catalogue's arm resolves the type once and carries no
/// unreachable fallback.
pub(in crate::state) fn transcribe_attribute_names(
    resource_type: &str,
) -> Option<&'static [&'static str]> {
    resource_of(resource_type).map(published_attributes)
}

/// The attributes one READ of a resource of this family gives it: the values that service
/// reports for it, each under the name the declaring type publishes it as.
///
/// A value the read does not carry contributes no attribute, so a resource keeps the EMPTY
/// stand-in the naming rules computed for it until that service reports one — which is what
/// makes a `DownloadUri` appear only once the build has produced a file to serve.
fn reported_attributes(resource: Resource, read: &Value) -> BTreeMap<String, String> {
    let mut attributes = BTreeMap::new();
    for (attribute, member, carried) in reported_values(resource) {
        let Some(value) = read.get(*member) else {
            continue;
        };
        let text = match carried {
            Reported::Text => value.as_str().map(ToString::to_string),
            Reported::Instant => instant_text(value),
        };
        if let Some(text) = text.filter(|text| !text.is_empty()) {
            attributes.insert((*attribute).to_string(), text);
        }
    }
    attributes
}

/// The ARN Amazon Transcribe names one resource of this family by, built from the `<type>`
/// segment that service puts the family in and the name the declaration states.
///
/// Here, beside the arms that address a resource by the name INSIDE that ARN, so the identity
/// the naming rules publish for a resource and the one these calls use cannot be built
/// differently.
pub(in crate::state) fn transcribe_arn(resource: Resource, region: &str, name: &str) -> String {
    let path = match resource {
        Resource::Vocabulary => VOCABULARY_ARN_PATH,
        Resource::MedicalVocabulary => MEDICAL_VOCABULARY_ARN_PATH,
        Resource::VocabularyFilter => VOCABULARY_FILTER_ARN_PATH,
        Resource::CallAnalyticsCategory => CALL_ANALYTICS_CATEGORY_ARN_PATH,
    };
    ::emulator_server::emulator_arn(TRANSCRIBE_ARN_NAMESPACE, region, &format!("{path}/{name}"))
}

/// The NAME a resource of this family is held under, read off the identifier that is its
/// physical id: the segment after the resource path that ARN carries.
///
/// The ONE reading of that direction here, so the create, the update, the delete and the drift
/// read all address the same resource. None of these names admits a `/` at all (every one of
/// them is `^[0-9a-zA-Z._-]+$`), so the tail of the ARN's resource path IS the name; an
/// identifier carrying no path is passed through as it came, which the owning operation's own
/// validation of its name member is what refuses.
fn declared_name(physical_resource_id: &str) -> &str {
    physical_resource_id
        .rsplit_once('/')
        .map_or(physical_resource_id, |(_, name)| name)
}

/// The member of a create or update that carries the resource's own name, for the resource the
/// declaration is.
fn name_member(resource: Resource) -> &'static str {
    match resource {
        Resource::Vocabulary | Resource::MedicalVocabulary => VOCABULARY_NAME_MEMBER,
        Resource::VocabularyFilter => VOCABULARY_FILTER_NAME_MEMBER,
        Resource::CallAnalyticsCategory => CATEGORY_NAME_MEMBER,
    }
}

/// Every property a resource of this family publishes, which is what a declaration may state:
/// a property no arm here maps onto the owning create's request is refused rather than dropped
/// silently ([`refuse_unmapped_properties`]).
fn published_properties(resource: Resource) -> &'static [&'static str] {
    match resource {
        Resource::Vocabulary => &[
            VOCABULARY_NAME_MEMBER,
            "LanguageCode",
            "Phrases",
            "VocabularyFileUri",
            TAGS_MEMBER,
        ],
        Resource::MedicalVocabulary => &[
            VOCABULARY_NAME_MEMBER,
            "LanguageCode",
            "VocabularyFileUri",
            TAGS_MEMBER,
        ],
        Resource::VocabularyFilter => &[
            VOCABULARY_FILTER_NAME_MEMBER,
            "LanguageCode",
            "Words",
            "VocabularyFilterFileUri",
            TAGS_MEMBER,
        ],
        Resource::CallAnalyticsCategory => {
            &[CATEGORY_NAME_MEMBER, "Rules", "InputType", TAGS_MEMBER]
        }
    }
}

/// The declared properties that are members of the resource's own CREATE under the same name —
/// every published property but the name, which is sent from the resource's own identity, and
/// the tags, which travel as the list that call's `Tags` member takes.
fn create_members(resource: Resource) -> &'static [(&'static str, &'static str)] {
    match resource {
        Resource::Vocabulary => &[
            ("LanguageCode", "LanguageCode"),
            ("Phrases", "Phrases"),
            ("VocabularyFileUri", "VocabularyFileUri"),
        ],
        Resource::MedicalVocabulary => &[
            ("LanguageCode", "LanguageCode"),
            ("VocabularyFileUri", "VocabularyFileUri"),
        ],
        Resource::VocabularyFilter => &[
            ("LanguageCode", "LanguageCode"),
            ("Words", "Words"),
            ("VocabularyFilterFileUri", "VocabularyFilterFileUri"),
        ],
        Resource::CallAnalyticsCategory => &[("Rules", "Rules"), ("InputType", "InputType")],
    }
}

/// The declared properties the resource's own UPDATE carries, which is every create member but
/// the ones that call does not take: `UpdateVocabularyFilter` takes no `LanguageCode` at all,
/// so a declaration stating another language asks for a different filter and replaces the
/// resource ([`super::super::template::replacement_properties`]).
fn update_members(resource: Resource) -> &'static [(&'static str, &'static str)] {
    match resource {
        Resource::VocabularyFilter => &[
            ("Words", "Words"),
            ("VocabularyFilterFileUri", "VocabularyFilterFileUri"),
        ],
        other => create_members(other),
    }
}

/// The operation that creates one resource of this family.
fn create_operation(resource: Resource) -> &'static str {
    match resource {
        Resource::Vocabulary => CREATE_VOCABULARY,
        Resource::MedicalVocabulary => CREATE_MEDICAL_VOCABULARY,
        Resource::VocabularyFilter => CREATE_VOCABULARY_FILTER,
        Resource::CallAnalyticsCategory => CREATE_CALL_ANALYTICS_CATEGORY,
    }
}

/// The operation that applies a changed declaration to one resource of this family.
fn update_operation(resource: Resource) -> &'static str {
    match resource {
        Resource::Vocabulary => UPDATE_VOCABULARY,
        Resource::MedicalVocabulary => UPDATE_MEDICAL_VOCABULARY,
        Resource::VocabularyFilter => UPDATE_VOCABULARY_FILTER,
        Resource::CallAnalyticsCategory => UPDATE_CALL_ANALYTICS_CATEGORY,
    }
}

/// The operation that reads one resource of this family back.
fn read_operation(resource: Resource) -> &'static str {
    match resource {
        Resource::Vocabulary => GET_VOCABULARY,
        Resource::MedicalVocabulary => GET_MEDICAL_VOCABULARY,
        Resource::VocabularyFilter => GET_VOCABULARY_FILTER,
        Resource::CallAnalyticsCategory => GET_CALL_ANALYTICS_CATEGORY,
    }
}

/// The operation that removes one resource of this family.
fn delete_operation(resource: Resource) -> &'static str {
    match resource {
        Resource::Vocabulary => DELETE_VOCABULARY,
        Resource::MedicalVocabulary => DELETE_MEDICAL_VOCABULARY,
        Resource::VocabularyFilter => DELETE_VOCABULARY_FILTER,
        Resource::CallAnalyticsCategory => DELETE_CALL_ANALYTICS_CATEGORY,
    }
}

/// Create the resource one of these types declares, in Amazon Transcribe itself — so a client
/// that deployed the stack finds it in that service's own `ListVocabularies`,
/// `ListMedicalVocabularies`, `ListVocabularyFilters` or `ListCallAnalyticsCategories`, reads
/// it back through its own `Get…`, and can name it in a transcription request.
///
/// The declaration IS the request ([`create_members`]): the resource's own name travels from
/// its identity, the content it is built from and the language it is in are that create's own
/// members under the same names, and the tags CloudFormation gives the resource travel beside
/// the declaration's own as the list that call's `Tags` member takes. Amazon Transcribe's own
/// validation is what judges them — a name outside the pattern it keys the resource by, a file
/// it cannot read, and content past its published limits are all that service's refusals, which
/// fail the RESOURCE and roll the stack back rather than publishing an ARN for a resource
/// nothing holds. A name the account ALREADY HOLDS is the one refusal this type's provider words
/// itself ([`already_held`]).
///
/// What the resource publishes is the ARN built around the name it was created under, which is
/// also what the naming rules already computed for it: none of these creates answers an
/// identifier of its own. The read-only values beside it are read off that service's own report
/// of the resource the create just made ([`reported_attributes`]), so a template that reads one
/// sees that service's own answer rather than a value composed here.
pub(super) async fn create_transcribe_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, published_properties(resource_kind))?;
    let name = declared_name(&resource.physical_resource_id).to_string();
    let mut request = Map::new();
    request.insert(
        name_member(resource_kind).to_string(),
        Value::String(name.clone()),
    );
    if let Some(properties) = resource.properties.as_object() {
        copy_members(properties, create_members(resource_kind), &mut request);
    }
    let tags = tags_of(&resource.properties, propagated);
    if !tags.is_empty() {
        request.insert(
            TAGS_MEMBER.to_string(),
            tags_as_list(&tags, UPPER_CASED_TAG),
        );
    }
    match call_transcribe(
        ctx,
        region,
        create_operation(resource_kind),
        &Value::Object(request),
    )
    .await
    {
        Ok(_) => {}
        // A name the account already holds is the one refusal this type's PROVIDER words itself:
        // what the failed resource reports for it is the handler's own sentence under the
        // already-exists class, never that service's report about its own namespace
        // ([`already_held`]).
        Err(refusal) if name_is_already_held(&refusal) => return Err(already_held(&name)),
        Err(refusal) => return Err(refusal),
    }
    Ok(Created::attributes(
        published_values(ctx, region, resource_kind, &name).await?,
    ))
}

/// The attributes a resource of this family publishes once it has been created or changed: the
/// ARN built around the name it is held under, and the read-only values that service's own read
/// reports for it.
async fn published_values(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    name: &str,
) -> Result<BTreeMap<String, String>, Refusal> {
    let read = read_transcribe_resource(ctx, region, resource_kind, name).await?;
    let mut attributes = read
        .as_ref()
        .map(|read| reported_attributes(resource_kind, read))
        .unwrap_or_default();
    attributes.insert(
        TRANSCRIBE_ARN_ATTRIBUTE.to_string(),
        transcribe_arn(resource_kind, region, name),
    );
    Ok(attributes)
}

/// Apply a CHANGED declaration to the resource the stack created, through that resource's own
/// update — the one call Amazon Transcribe publishes that changes one that exists.
///
/// Each of those calls takes the resource's own name together with the content it is rebuilt
/// from ([`update_members`]), addressed by the name the resource was created under, which is
/// the one this resource's identifier carries. Its tags are not among them: that service holds
/// them through its own tagging calls rather than through the update.
pub(super) async fn update_transcribe_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    refuse_unmapped_properties_of(
        &resource.resource_type,
        declared,
        published_properties(resource_kind),
    )?;
    let name = declared_name(&resource.physical_resource_id).to_string();
    let mut request = Map::new();
    request.insert(
        name_member(resource_kind).to_string(),
        Value::String(name.clone()),
    );
    if let Some(properties) = declared.as_object() {
        copy_members(properties, update_members(resource_kind), &mut request);
    }
    call_transcribe(
        ctx,
        region,
        update_operation(resource_kind),
        &Value::Object(request),
    )
    .await?;
    Ok(Created::attributes(
        published_values(ctx, region, resource_kind, &name).await?,
    ))
}

/// Delete the resource a stack created, by the name it was created under — the one handle each
/// of those deletes takes, which this resource's identifier carries.
///
/// One Amazon Transcribe no longer holds ([`resource_is_absent`]) is already in the state the
/// delete asks for.
pub(super) async fn delete_transcribe_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let mut request = Map::new();
    request.insert(
        name_member(resource_kind).to_string(),
        Value::String(declared_name(physical_resource_id).to_string()),
    );
    match call_transcribe(
        ctx,
        region,
        delete_operation(resource_kind),
        &Value::Object(request),
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if resource_is_absent(&refusal) => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// Whether Amazon Transcribe has finished building the resource a stack declared.
///
/// Only a custom vocabulary and a medical custom vocabulary have a build to wait on: "the
/// processing state of your custom vocabulary. If the state is READY, you can use the custom
/// vocabulary in a `StartTranscriptionJob` request", so [`VOCABULARY_STATE_READY`] is the
/// state the resource's creation is finished in and [`VOCABULARY_STATE_PENDING`] is the one it
/// is still coming up in. Every other state is one no wait brings a NEW vocabulary out of —
/// `FAILED` is the modelled end of a build that did not produce a vocabulary — so the
/// resource's creation failed with that service's own account of it rather than waiting the
/// window out. A vocabulary that service no longer holds is in the same position, nothing
/// being left to build it.
///
/// A vocabulary filter and a Call Analytics category report no state at all and are ready as
/// their create answers, so nothing is asked of that service for one.
pub(super) async fn transcribe_resource_readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    if !has_a_build(resource_kind) {
        return Ok(Readiness::Ready);
    }
    let Some(read) = read_transcribe_resource(ctx, region, resource_kind, physical_resource_id)
        .await?
    else {
        return Ok(Readiness::Failed(format!(
            "Amazon Transcribe holds no resource under the name {}",
            declared_name(physical_resource_id)
        )));
    };
    let state = reported_text(&read, VOCABULARY_STATE_MEMBER).unwrap_or_default();
    if state == VOCABULARY_STATE_READY {
        return Ok(Readiness::Ready);
    }
    if state == VOCABULARY_STATE_PENDING {
        return Ok(Readiness::Pending(state));
    }
    // That service reports the build settled somewhere a transcription request cannot name the
    // vocabulary from, and it carries its own account of why: that sentence is what the failed
    // resource is reported with.
    Ok(Readiness::Failed(
        reported_text(&read, FAILURE_REASON_MEMBER).unwrap_or_else(|| {
            format!(
                "Amazon Transcribe reports {} with {VOCABULARY_STATE_MEMBER} {state}",
                declared_name(physical_resource_id)
            )
        }),
    ))
}

/// Whether a resource of `resource` has a BUILD its creation is held open on: only the two
/// vocabulary families publish a `VocabularyState` at all, a filter and a category each being
/// usable as their create answers.
fn has_a_build(resource: Resource) -> bool {
    matches!(resource, Resource::Vocabulary | Resource::MedicalVocabulary)
}

/// The attributes Amazon Transcribe publishes for the resource NOW THAT IT IS UP: the read-only
/// values its own read reports, which a create answering a vocabulary `PENDING` could not
/// carry. The ARN is not among them — it is built from the declared name rather than reported —
/// so the value the create recorded stands.
pub(super) async fn transcribe_ready_attributes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<BTreeMap<String, String>, Refusal> {
    Ok(
        read_transcribe_resource(ctx, region, resource_kind, physical_resource_id)
            .await?
            .map(|read| reported_attributes(resource_kind, &read))
            .unwrap_or_default(),
    )
}

/// The resource's configuration as Amazon Transcribe reports it, for drift detection: the
/// declared properties its own read carries back. A resource that read no longer holds was
/// deleted, which is what `None` reports.
///
/// A vocabulary's read reports the language it was built in, a filter's the same, and a
/// category's own `CategoryProperties` the rules it matches on; the content a vocabulary was
/// built from is not reported at all — that service answers a `DownloadUri` for it instead —
/// so a property the actual read does not carry is not evidence of anything
/// ([`super::drift`]).
pub(super) async fn describe_transcribe_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let Some(read) = read_transcribe_resource(ctx, region, resource_kind, physical_resource_id)
        .await?
    else {
        return Ok(None);
    };
    let reported: &[(&str, &str)] = match resource_kind {
        Resource::Vocabulary | Resource::MedicalVocabulary | Resource::VocabularyFilter => {
            &[("LanguageCode", "LanguageCode")]
        }
        Resource::CallAnalyticsCategory => &[("Rules", "Rules"), ("InputType", "InputType")],
    };
    Ok(Some(reported_as_properties(&read, reported)))
}

/// What Amazon Transcribe reports for ONE resource of this family, by the name it was created
/// under, or `None` for one it no longer holds.
///
/// A Call Analytics category's read answers the category inside its own `CategoryProperties`
/// member, while the three vocabulary reads answer their members at the top level — so the
/// document this returns is the resource itself either way.
async fn read_transcribe_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let mut request = Map::new();
    request.insert(
        name_member(resource_kind).to_string(),
        Value::String(declared_name(physical_resource_id).to_string()),
    );
    let answered = match call_transcribe(
        ctx,
        region,
        read_operation(resource_kind),
        &Value::Object(request),
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal) if resource_is_absent(&refusal) => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    if resource_kind == Resource::CallAnalyticsCategory {
        return Ok(answered.get(CATEGORY_PROPERTIES_MEMBER).cloned());
    }
    Ok(Some(answered))
}

/// Call one Amazon Transcribe operation in process, on the awsJson wire that service
/// publishes.
async fn call_transcribe(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    request: &Value,
) -> Result<Value, Refusal> {
    call_json_rpc(
        ctx,
        TRANSCRIBE_SIGNING_NAME,
        region,
        AWS_JSON_1_1,
        &format!("{TRANSCRIBE_TARGET_PREFIX}.{operation}"),
        request,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A type this family registers is a type a template may DECLARE: a registered type the
    /// catalogue of recognised types does not carry would be refused at submit with
    /// "Unrecognized resource types", so no stack could ever reach the arms that provision it.
    #[test]
    fn every_registered_type_is_recognized() {
        for resource_type in EVERY_TRANSCRIBE_TYPE {
            assert!(
                crate::state::resource_types::is_recognized(resource_type),
                "case {resource_type:?}: expected the catalogue of recognised types to carry \
                 it, it does not"
            );
        }
    }

    /// And it is a type something PROVISIONS: a recognised type with no provisioner would
    /// deploy as declared-only, and a client that deployed it would read nothing back from
    /// Amazon Transcribe.
    #[test]
    fn every_registered_type_has_a_provisioner() {
        for resource_type in EVERY_TRANSCRIBE_TYPE {
            assert!(
                crate::state::provisioner::provisioner_for(resource_type).is_some(),
                "case {resource_type:?}: expected a provisioner, got none"
            );
        }
    }

    /// The ARN each type publishes is built around the `<type>/<name>` path Amazon Transcribe
    /// puts that family in, and the NAME these arms address the resource by is the one inside
    /// it — so the identity the naming rules publish round-trips through [`declared_name`] for
    /// every one of the four, in any Region and for any name the pattern admits.
    #[test]
    fn a_published_arn_carries_the_name_the_calls_address() {
        let rows = [
            (Resource::Vocabulary, "us-east-1", "a-vocabulary", "vocabulary"),
            (
                Resource::MedicalVocabulary,
                "eu-west-1",
                "med.vocab_1",
                "medical-vocabulary",
            ),
            (
                Resource::VocabularyFilter,
                "ap-south-1",
                "Filter-9",
                "vocabulary-filter",
            ),
            (
                Resource::CallAnalyticsCategory,
                "us-west-2",
                "Category_A.1",
                "analytics-category",
            ),
        ];
        for (resource, region, name, path) in rows {
            let arn = transcribe_arn(resource, region, name);
            assert!(
                arn.ends_with(&format!(":{path}/{name}")),
                "case {resource:?}: expected an ARN ending in {path}/{name}, got {arn:?}"
            );
            assert!(
                arn.contains(&format!(":transcribe:{region}:")),
                "case {resource:?}: expected the ARN to name {region}, got {arn:?}"
            );
            let read_back = declared_name(&arn);
            assert_eq!(
                read_back, name,
                "case {resource:?}: expected the name {name:?} back out of {arn:?}, got \
                 {read_back:?}"
            );
        }
    }

    /// An identifier that is not an ARN at all is passed through as it came: the owning
    /// operation's own validation of its name member is what refuses one it will not take.
    #[test]
    fn an_identifier_with_no_path_is_the_name_itself() {
        let actual = declared_name("a-bare-name");
        assert_eq!(
            actual, "a-bare-name",
            "case \"an identifier carrying no resource path\": expected it back unchanged, got \
             {actual:?}"
        );
    }

    /// The names a type publishes are its ARN and the read-only values that service's own read
    /// reports, in the sorted order a resource's attribute map holds them — so the catalogue the
    /// registry serves and the attributes a resource really answers cannot drift apart.
    #[test]
    fn published_attributes_are_the_arn_and_the_reported_values() {
        for resource in [
            Resource::Vocabulary,
            Resource::MedicalVocabulary,
            Resource::VocabularyFilter,
            Resource::CallAnalyticsCategory,
        ] {
            let mut expected = vec![TRANSCRIBE_ARN_ATTRIBUTE];
            expected.extend(reported_values(resource).iter().map(|(name, _, _)| *name));
            let published = published_attributes(resource);
            assert_eq!(
                published, expected,
                "case {resource:?}: expected {expected:?}, got {published:?}"
            );
            let mut sorted = published.to_vec();
            sorted.sort_unstable();
            assert_eq!(
                published, sorted,
                "case {resource:?}: expected the sorted order a resource's attribute map holds \
                 them in, got {published:?}"
            );
        }
    }

    /// A name the account already holds is reported by the PROVIDER: its own account of the
    /// resource it was asked to create, whose one variable part is the identifier the
    /// declaration asked for — never that service's own report about its namespace, and never
    /// the uniform sentence most providers word a collision with.
    ///
    /// Asserted by taking the sentence APART rather than by rebuilding it: what the rule says is
    /// that the quoted identifier is the declared name, so the rows span the name shapes the
    /// families' patterns admit and each one checks that the text around the quotes is fixed and
    /// the text inside them is that row's name.
    #[test]
    fn a_held_name_is_reported_in_the_handlers_own_words() {
        for name in ["estate-vocabulary", "Category_A.1", "f", "med.vocab_1"] {
            let refusal = already_held(name);
            let quoted = refusal
                .message
                .strip_prefix("Resource \"")
                .and_then(|rest| rest.strip_suffix("\" already exists"));
            assert_eq!(
                quoted,
                Some(name),
                "case {name:?}: expected the handler's collision sentence to quote the declared \
                 name and nothing else, got {:?}",
                refusal.message
            );
            assert!(
                !refusal
                    .message
                    .contains(crate::state::early_validation::already_exists(
                        TRANSCRIBE_VOCABULARY_FILTER,
                        name
                    )
                    .as_str()),
                "case {name:?}: expected the provider's own sentence rather than the uniform \
                 already-exists one, got {:?}",
                refusal.message
            );
            assert_eq!(
                refusal.code, TRANSCRIBE_CONFLICT,
                "case {name:?}: expected the modelled conflict code that service answers a taken \
                 name under, got {:?}",
                refusal.code
            );
        }
    }

    /// A refusal is read as "that name is already held" only where it SAYS so: the modelled
    /// conflict code, or the `BadRequestException` carrying that service's own already-exists
    /// clause — never another refusal under the same code, which is the request being wrong.
    ///
    /// The rows span the two families that word the collision differently and the classes of
    /// `BadRequestException` that are NOT about a taken name.
    #[test]
    fn only_a_taken_name_answer_is_read_as_a_held_name() {
        let rows = [
            (
                "the modelled conflict code",
                TRANSCRIBE_CONFLICT,
                "A resource already exists with this name.",
                true,
            ),
            (
                "the vocabulary filter family's taken-name sentence",
                TRANSCRIBE_BAD_REQUEST,
                "The requested vocabulary filter name already exists. Use a different vocabulary \
                 filter name.",
                true,
            ),
            (
                "the Call Analytics category family's own, with its curly apostrophe",
                TRANSCRIBE_BAD_REQUEST,
                "The category name that you\u{2019}ve requested already exists. Change the \
                 category name and try your request again.",
                true,
            ),
            (
                "an absent resource",
                TRANSCRIBE_BAD_REQUEST,
                "The requested vocabulary couldn't be found. Check the vocabulary name and try \
                 your request again.",
                false,
            ),
            (
                "a request stating its content two ways at once",
                TRANSCRIBE_BAD_REQUEST,
                "Your request includes both Phrases and VocabularyFileUri. Specify the terms of \
                 your custom vocabulary one way or the other and try your request again.",
                false,
            ),
        ];
        for (case, code, message, expected) in rows {
            let refusal = Refusal {
                code: code.to_string(),
                message: message.to_string(),
            };
            let actual = name_is_already_held(&refusal);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected a held-name verdict of {expected}, got {actual}"
            );
        }
    }

    /// A refusal is read as "that service holds no such resource" only where it SAYS so: the
    /// modelled not-found code, or the `BadRequestException` carrying that service's own
    /// absent-resource clause — never another refusal under the same code, which is the request
    /// being wrong and must fail the resource rather than pass as an absent one.
    ///
    /// The rows span the families that word the clause differently and the classes of
    /// `BadRequestException` that are NOT about presence: a request stating its content two ways
    /// at once, a resource that is still being processed, and a tag key in the reserved
    /// namespace.
    #[test]
    fn only_an_absent_resource_answer_is_read_as_a_missing_resource() {
        let rows = [
            (
                "the modelled not-found code",
                TRANSCRIBE_NOT_FOUND,
                "We can't find the requested resource.",
                true,
            ),
            (
                "the vocabulary families' absent-resource sentence",
                TRANSCRIBE_BAD_REQUEST,
                "The requested vocabulary couldn't be found. Check the vocabulary name and try \
                 your request again.",
                true,
            ),
            (
                "the vocabulary filter family's own",
                TRANSCRIBE_BAD_REQUEST,
                "The requested vocabulary filter couldn't be found. Check the vocabulary filter \
                 name and try your request again.",
                true,
            ),
            (
                "the Call Analytics category family's own, with its curly apostrophes",
                TRANSCRIBE_BAD_REQUEST,
                "The category that you\u{2019}ve specified couldn\u{2019}t be found. Check the \
                 category name and try your request again.",
                true,
            ),
            (
                "a request stating its content two ways at once",
                TRANSCRIBE_BAD_REQUEST,
                "Your request includes both Phrases and VocabularyFileUri. Specify the terms of \
                 your custom vocabulary one way or the other and try your request again.",
                false,
            ),
            (
                "a resource that is still being processed",
                TRANSCRIBE_BAD_REQUEST,
                "The custom vocabulary a-name is in the PENDING state and can't be deleted. \
                 Wait until it is no longer being processed and try your request again.",
                false,
            ),
            (
                "a tag key in the reserved namespace",
                TRANSCRIBE_BAD_REQUEST,
                "Your request includes the tag key aws:team, which uses the reserved aws: \
                 prefix.",
                false,
            ),
            (
                "a conflict over a name the account already holds",
                TRANSCRIBE_CONFLICT,
                "The requested vocabulary filter name already exists. Use a different vocabulary \
                 filter name.",
                false,
            ),
        ];
        for (case, code, message, expected) in rows {
            let refusal = Refusal {
                code: code.to_string(),
                message: message.to_string(),
            };
            let actual = resource_is_absent(&refusal);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected an absent-resource verdict of {expected}, got {actual}"
            );
        }
    }
}
