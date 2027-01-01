// SPDX-License-Identifier: CC0-1.0

//! What a submitted `ReplicationConfiguration` has to SAY before S3 records it.
//!
//! `PutBucketReplication` takes the configuration as its whole payload, so the container the
//! request carries is the one the bucket then replicates under — and S3 refuses, before
//! anything is written, a container that asks for a replication it cannot carry out. This
//! module is the reading of the rules that are decided on the REQUEST alone: the rules whose
//! answer needs the store (a destination bucket that is not there, one that keeps no object
//! versions) stay with the operation, which is the only place that holds it.
//!
//! One place for them, because each rule is one sentence of the published schema and several
//! of them are about the configuration as a WHOLE — the rule ids, the prefixes two rules
//! name — rather than about one member, so they cannot be read member by member where each
//! member is bound.

use crate::ops::types::{
    Destination, EncryptionConfiguration, Metrics, ReplicationConfiguration, ReplicationRule,
    ReplicationRuleAndOperator, ReplicationRuleFilter, ReplicationRuleNotOperator,
    ReplicationTimeValue, Tag,
};
use crate::state::{document_fault, DocumentFault, DocumentSchema};

/// The `<Message>` S3 refuses a replication configuration on a bucket whose versioning is not
/// enabled with.
///
/// Replication copies OBJECT VERSIONS, so a configuration applies only to a bucket that has
/// them: "for information about enabling versioning on a bucket, see Using Versioning"
/// (`PutBucketReplication`'s own documentation), and the Amazon S3 User Guide's replication
/// requirements state it outright — the source and destination buckets must have versioning
/// enabled.
///
/// FIXED text apart from the status it names, which is the one the model publishes for an
/// enabled bucket ([`super::VERSIONING_ENABLED_STATUS`]). The ONE place it is worded, because
/// the requirement is judged in two: by the operation for a configuration the codec read, and
/// ahead of the document for one it could not
/// (`crate::service::ahead_of_the_document::replication_precondition`).
#[must_use]
pub fn replication_requires_versioning_message() -> String {
    format!(
        "Versioning must be '{}' on the bucket to apply a replication configuration",
        super::VERSIONING_ENABLED_STATUS
    )
}

/// The refusal a submitted replication configuration earns: the S3 error code, the HTTP
/// status it is rendered with, the sentence beside it, and — for a refusal S3 names the
/// offending member of the request in — the `<ArgumentName>` / `<ArgumentValue>` pair.
///
/// Handed back rather than answered here, because the operation owns its error channel; these
/// fields are everything that channel needs to render the refusal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplicationConfigurationRefusal {
    /// The S3 error code, one of the codes this service publishes for a client fault.
    pub code: &'static str,
    /// The HTTP status that code is rendered with — 400 for every rule read here.
    pub status: u16,
    /// The `<Message>` S3 states the code with.
    pub message: String,
    /// The request field the refusal is ABOUT, as the schema names the element — the
    /// `<ArgumentName>` of S3's `InvalidArgument` document — or `None` for a refusal that
    /// names none. Set only on an `InvalidArgument`, which is the document that carries the
    /// pair.
    pub argument_name: Option<&'static str>,
    /// The value that field carried, as the request spelled it, for the `<ArgumentValue>`
    /// beside [`Self::argument_name`].
    pub argument_value: Option<String>,
}

impl ReplicationConfigurationRefusal {
    /// A configuration S3 cannot carry out: `InvalidRequest`, the code every semantic rule
    /// below is refused under.
    fn invalid_request(message: impl Into<String>) -> Self {
        Self {
            code: super::INVALID_REQUEST_CODE,
            status: super::INVALID_REQUEST_STATUS,
            message: message.into(),
            argument_name: None,
            argument_value: None,
        }
    }

    /// A MEMBER carrying a value that is not one for it: `InvalidArgument`, the code the
    /// member-shaped rules below are refused under.
    fn invalid_argument(message: impl Into<String>) -> Self {
        Self {
            code: super::INVALID_ARGUMENT_CODE,
            status: super::INVALID_ARGUMENT_STATUS,
            message: message.into(),
            argument_name: None,
            argument_value: None,
        }
    }

    /// The same refusal, naming the member it is about in the `<ArgumentName>` /
    /// `<ArgumentValue>` pair S3's `InvalidArgument` document carries beside its sentence:
    /// the sentence states the RULE the value broke, so the pair is what says which member of
    /// a configuration of many rules the caller has to change.
    fn naming(mut self, member: &'static str, value: impl Into<String>) -> Self {
        self.argument_name = Some(member);
        self.argument_value = Some(value.into());
        self
    }

    /// The same refusal, naming in `<ArgumentName>` the member it is about and echoing no
    /// value beside it: the member at fault is a CONTAINER of the configuration rather than a
    /// value the request spelled, so there is nothing for an `<ArgumentValue>` to carry.
    fn naming_member(mut self, member: &'static str) -> Self {
        self.argument_name = Some(member);
        self
    }

    /// A document the published schema does not admit, under that code's own fixed sentence.
    fn malformed_xml() -> Self {
        Self {
            code: super::MALFORMED_XML_CODE,
            status: super::MALFORMED_XML_STATUS,
            message: super::MALFORMED_XML_MESSAGE.to_string(),
            argument_name: None,
            argument_value: None,
        }
    }
}

/// The refusal `configuration` earns on the request alone — or `None` for one every rule read
/// here admits.
///
/// The CONTAINER as it parsed; the rule that is about the elements the caller SPELLED is
/// [`replication_document_refusal`], read over the bytes and answered ahead of this one.
///
/// The FIRST fault in document order answers, the way every other refusal of this service
/// names one.
#[must_use]
pub fn replication_configuration_refusal(
    configuration: &ReplicationConfiguration,
) -> Option<ReplicationConfigurationRefusal> {
    for rule in &configuration.rules {
        if let Some(refusal) = rule_refusal(rule) {
            return Some(refusal);
        }
    }
    // Then the identifiers against EACH OTHER, which is about the container rather than about
    // one rule: "a unique identifier for the rule" (`ReplicationRule$ID`) is the handle a caller
    // names ONE rule by, so a container naming one twice leaves every later reference to that id
    // ambiguous — which rule a caller then means by it is unanswerable. Read before the prefixes
    // two rules cover, because the identifier is what a rule is named by at all.
    if duplicate_rule_id(&configuration.rules).is_some() {
        return Some(ReplicationConfigurationRefusal::invalid_argument(
            DUPLICATE_RULE_ID_MESSAGE,
        ));
    }
    overlapping_prefixes(&configuration.rules).map(|(first, second)| {
        ReplicationConfigurationRefusal::invalid_request(overlapping_prefixes_message(
            &first, &second,
        ))
    })
}

/// Whether more than one rule of `rules` names the same `ID`.
///
/// What has to be unique is the identifier a rule NAMES, not the naming of one: a rule that names
/// no `ID` at all is identified by nothing, and two such rules collide over nothing. Read through
/// a SET, the way the priorities of a configuration are, so the walk costs one comparison per
/// rule rather than one per pair.
fn duplicate_rule_id(rules: &[ReplicationRule]) -> Option<String> {
    let mut named = ::std::collections::BTreeSet::new();
    rules
        .iter()
        .filter_map(|rule| rule.id.as_deref())
        .find(|id| !named.insert(*id))
        .map(ToString::to_string)
}

/// The refusal ONE rule of a configuration earns for the rules of the published SCHEMA its
/// parsed form states, or `None` for a rule the schema admits.
#[must_use]
pub fn replication_rule_schema_refusal(
    rule: &ReplicationRule,
) -> Option<ReplicationConfigurationRefusal> {
    rule_refusal(rule).filter(|refusal| refusal.code == super::MALFORMED_XML_CODE)
}

/// The refusal ONE rule of a configuration earns, or `None` for a rule every rule read here
/// admits.
fn rule_refusal(rule: &ReplicationRule) -> Option<ReplicationConfigurationRefusal> {
    // "This parameter is no longer supported. To replicate existing objects, see Replicating
    // existing objects with S3 Batch Replication" (`ReplicationRule$ExistingObjectReplication`):
    // the container is still in the published shape of a rule, but S3 no longer accepts a PUT
    // that names it, whatever `Status` it states — such a document does not validate against
    // the schema the service publishes for this payload, which is what `MalformedXML` reports,
    // and the replication of objects already in the bucket is asked for through S3 Batch
    // Operations instead. Read first, because a document the schema does not admit is refused
    // before anything it says is read.
    if rule.existing_object_replication.is_some() {
        return Some(ReplicationConfigurationRefusal::malformed_xml());
    }

    // "A unique identifier for the rule. The maximum value is 255 characters"
    // (`ReplicationRule$ID`): the identifier is the handle a caller names this rule by, so a
    // value past that bound, or one carrying a character outside the ASCII an identifier is
    // written in, identifies no rule — a value that is not one for the member carrying it,
    // which S3 reports naming that member and echoing what it carried.
    if let Some(id) = rule.id.as_deref() {
        if !id.is_ascii() {
            return Some(
                ReplicationConfigurationRefusal::invalid_argument(NON_ASCII_RULE_ID_MESSAGE)
                    .naming(RULE_ID_ELEMENT, id),
            );
        }
        if id.chars().count() > MAX_RULE_ID_CHARS {
            return Some(
                ReplicationConfigurationRefusal::invalid_argument(rule_id_length_message())
                    .naming(RULE_ID_ELEMENT, id),
            );
        }
    }

    // "The priority indicates which rule has precedence whenever two or more replication rules
    // conflict … the higher the number, the higher the priority" (`ReplicationRule$Priority`):
    // the precedence is a RANK among the container's rules, counted up from the lowest one a rule
    // may carry, so the member's space is that floor through the largest number its `integer`
    // reaches, and a number outside it ranks the rule nowhere at all — a configuration S3 cannot
    // carry out as given, refused under the sentence stating that range.
    if rule
        .priority
        .is_some_and(|priority| priority < MIN_RULE_PRIORITY)
    {
        return Some(ReplicationConfigurationRefusal::invalid_request(
            priority_outside_its_range_message(),
        ));
    }

    // The two SCHEMAS of a replication rule scope it two ways: the deprecated bare `Prefix`
    // ("an object key name prefix that identifies the object or objects to which the rule
    // applies", `ReplicationRule$Prefix`) is the earlier one, and `Filter` ("a filter that
    // identifies the subset of objects to which the replication rule applies",
    // `ReplicationRuleFilter`) is the later one — the one whose presence decides which schema
    // the configuration is written in ("if you don't specify the `Filter` element, Amazon S3
    // assumes that the replication configuration is the earlier version, V1",
    // `ReplicaModifications`). A rule naming BOTH is written in neither, and scopes itself
    // twice over: a document the published schema does not admit, which is what
    // `MalformedXML` reports under that code's own published sentence.
    if rule.prefix.is_some() && rule.filter.is_some() {
        return Some(ReplicationConfigurationRefusal::malformed_xml());
    }

    // A filter's conjunction "is used in a Lifecycle Rule Filter to apply a logical AND to two
    // or more predicates" (`ReplicationRuleAndOperator`'s own documentation), and the key
    // prefix, each tag of the predicate list and the exclusion are one predicate each — so a
    // conjunction naming fewer than two of them combines nothing: what it states is what the
    // filter's own `Prefix` or `Tag` states, which is the member the published schema declares
    // a filter of one predicate in. That is a document the schema does not admit rather than a
    // selection S3 cannot carry out, so it answers the schema refusal's own code and fixed
    // sentence — read through the same count the lifecycle filter's conjunction is judged by
    // ([`super::MIN_LIFECYCLE_AND_PREDICATES`]), so the two families cannot disagree about what
    // a conjunction is. Read before anything the selection implies.
    if rule
        .filter
        .as_ref()
        .and_then(|filter| filter.and.as_ref())
        .is_some_and(|and| and_predicates(and) < super::MIN_LIFECYCLE_AND_PREDICATES)
    {
        return Some(ReplicationConfigurationRefusal::malformed_xml());
    }

    // A tag predicate matches ONE key to one value ("the rule applies only to objects that
    // have the tag in their tag set", `ReplicationRuleFilter$Tag`), so a container of such
    // predicates naming one key TWICE states two values for the same key: one object cannot
    // carry both, and which of the two the rule selects by is unanswerable. S3 refuses such a
    // filter rather than applying a selection it cannot read
    // ([`filter_repeats_a_tag_key`] reads the rule over every container of predicates the
    // filter carries), and it is refused before anything the selection IMPLIES is read.
    if rule.filter.as_ref().is_some_and(filter_repeats_a_tag_key) {
        return Some(ReplicationConfigurationRefusal::invalid_request(
            DUPLICATE_TAG_KEYS_MESSAGE,
        ));
    }

    // "If your `Filter` includes a `Tag` element, including within a `Not` or `Or` element,
    // the `DeleteMarkerReplication` `Status` must be set to Disabled, because Amazon S3 does
    // not support replicating delete markers for tag-based rules"
    // (`smithy_query(query="doc",shape="DeleteMarkerReplication")`): a rule selecting objects
    // by tag asks for a delete-marker replication S3 does not perform, because a delete
    // marker carries no tags to select it by.
    if rule
        .filter
        .as_ref()
        .is_some_and(filter_names_a_tag_predicate)
        && super::replication::replicates_delete_markers(rule)
    {
        return Some(ReplicationConfigurationRefusal::invalid_request(
            DELETE_MARKERS_WITH_TAG_FILTER_MESSAGE,
        ));
    }

    destination_refusal(&rule.destination).or_else(|| source_selection_refusal(rule))
}

/// The refusal a rule's `Destination` earns for the values its own members carry.
fn destination_refusal(destination: &Destination) -> Option<ReplicationConfigurationRefusal> {
    // "Destination bucket owner account ID. In a cross-account scenario, if you direct Amazon
    // S3 to change replica ownership to the Amazon Web Services account that owns the
    // destination bucket … this is the account ID of the destination bucket owner"
    // (`Destination$Account`): the member states WHOSE the destination is, so a value stating
    // nothing at all — the element the document spelled empty — names no account, and a value
    // that is not the account the destination really belongs to states an ownership it does
    // not have. This emulator serves one account ([`::engine::emulator_account_id`]), which
    // owns every bucket it holds, so that is the one account a destination of this store can
    // be owned by. Either way the refusal names the member and echoes what it carried.
    if let Some(account) = destination.account.as_deref() {
        if account.is_empty() {
            return Some(
                ReplicationConfigurationRefusal::invalid_argument(
                    INVALID_DESTINATION_ACCOUNT_MESSAGE,
                )
                .naming(DESTINATION_ACCOUNT_ELEMENT, account),
            );
        }
        if account != ::engine::emulator_account_id() {
            return Some(
                ReplicationConfigurationRefusal::invalid_argument(FOREIGN_DESTINATION_OWNER_MESSAGE)
                    .naming(DESTINATION_ACCOUNT_ELEMENT, account),
            );
        }
    }
    replication_time_refusal(destination)
}

/// The refusal a destination's S3 Replication Time Control and replication metrics earn.
///
/// S3 RTC is "a container specifying S3 Replication Time Control (S3 RTC), including whether
/// S3 RTC is enabled and the time when all objects and operations on objects must be
/// replicated. Must be specified together with a `Metrics` block"
/// (`Destination$ReplicationTime`) — those metrics are what MEASURE the control, so a control
/// that is ENABLED beside metrics that are not is the same requirement broken as a control
/// named with no metrics at all, and carries that requirement's own sentence
/// ([`REPLICATION_TIME_AND_METRICS_MESSAGE`]); the control also needs the threshold those
/// metrics report against. And the time a `ReplicationTimeValue` states has one published
/// value: "contains an integer specifying time in minutes. Valid value: 15"
/// (`ReplicationTimeValue$Minutes`).
///
/// A container named with the other one MISSING is the same rule read over the absence, which
/// the operation answers where the rest of that destination is read — bar the one asymmetry the
/// published schema states: replication METRICS are a setting of their own ("a container
/// specifying replication metrics-related settings enabling replication metrics and events",
/// `Destination$Metrics`), so a destination may enable them with no time control at all, while
/// the `EventThreshold` inside them is the threshold the CONTROL is measured against and pairs
/// with it — a block naming the threshold where the destination states no ENABLED control is
/// refused for that member ([`EVENT_THRESHOLD_WITHOUT_REPLICATION_TIME_MESSAGE`]).
///
/// The requirements are read in the order S3 answers them: the THRESHOLD the control is
/// measured against before the agreement between the two containers' statuses, so a
/// destination that breaks both is told about the element it owes rather than about a status
/// it would still have to add that element to.
fn replication_time_refusal(destination: &Destination) -> Option<ReplicationConfigurationRefusal> {
    let control_enabled = destination
        .replication_time
        .as_ref()
        .is_some_and(|time| time.status == REPLICATION_TIME_ENABLED);
    if let Some(time) = destination.replication_time.as_ref() {
        if let Some(refusal) = minutes_refusal(&time.time, INVALID_TIME_MINUTES_MESSAGE) {
            return Some(refusal);
        }
    }
    let metrics = destination.metrics.as_ref()?;
    // The THRESHOLD is a member of the TIME CONTROL's requirement rather than of the metrics on
    // their own: it is "the time threshold for emitting the
    // `s3:Replication:OperationMissedThreshold` event" (`Metrics$EventThreshold`), and that event
    // is missed against the control's own time — so a block stating one where the destination
    // states no control, or states one that is not ENABLED, states a threshold nothing is
    // measured against. That is a value the member may not carry in such a destination, which is
    // the member class of refusal ([`super::INVALID_ARGUMENT_CODE`], HTTP 400), under the
    // sentence stating when the threshold may not be there
    // ([`EVENT_THRESHOLD_WITHOUT_REPLICATION_TIME_MESSAGE`]). Metrics on their own, with no
    // threshold inside them, remain a destination S3 applies.
    if metrics.event_threshold.is_some() && !control_enabled {
        return Some(ReplicationConfigurationRefusal::invalid_argument(
            EVENT_THRESHOLD_WITHOUT_REPLICATION_TIME_MESSAGE,
        ));
    }
    // The THRESHOLD first: the control is measured against it, so a `Metrics` block that names
    // none leaves the control with nothing to report against however that block's own status
    // reads — which is why S3 answers this requirement for such a destination rather than the
    // agreement between the two statuses (recorded behaviour for a destination whose control is
    // enabled beside metrics that are not and name no threshold).
    if let Some(refusal) = metrics_threshold_refusal(metrics, control_enabled) {
        return Some(refusal);
    }
    if control_enabled && metrics.status != METRICS_ENABLED {
        return Some(ReplicationConfigurationRefusal::invalid_argument(
            METRICS_STATUS_MUST_MATCH_MESSAGE,
        ));
    }
    None
}

/// The refusal a `Metrics` block's `EventThreshold` earns: the threshold the metrics report
/// against ("a container specifying the time threshold for emitting the
/// `s3:Replication:OperationMissedThreshold` event", `Metrics$EventThreshold`), which the
/// control is measured against and so is owed wherever the control is enabled.
///
/// A block that names none while the control is enabled is refused naming the container at
/// fault in `<ArgumentName>` ([`REPLICATION_METRICS_ELEMENT`]): the sentence states the
/// requirement, so the pair is what says WHICH element of a configuration of many rules the
/// caller has to add it to.
fn metrics_threshold_refusal(
    metrics: &Metrics,
    control_enabled: bool,
) -> Option<ReplicationConfigurationRefusal> {
    match metrics.event_threshold.as_ref() {
        Some(threshold) => minutes_refusal(threshold, INVALID_EVENT_THRESHOLD_MINUTES_MESSAGE),
        None => control_enabled.then(|| {
            ReplicationConfigurationRefusal::invalid_argument(EVENT_THRESHOLD_REQUIRED_MESSAGE)
                .naming_member(REPLICATION_METRICS_ELEMENT)
        }),
    }
}

/// The refusal the `ReplicationTimeValue` `value` earns for the minutes it states, which
/// `outside_the_valid_value` is the sentence of — one per container such a value arrives in.
///
/// "Valid value: 15" (`ReplicationTimeValue$Minutes`) is the whole published space of the
/// member, so a value outside it asks for a time S3 does not replicate within, which is a
/// value that is not one for the member carrying it. A container stating NO minutes at all is
/// a different fault: the element the published schema requires inside it is not there, so the
/// DOCUMENT is what did not validate ([`ReplicationConfigurationRefusal::malformed_xml`]).
fn minutes_refusal(
    value: &ReplicationTimeValue,
    outside_the_valid_value: &'static str,
) -> Option<ReplicationConfigurationRefusal> {
    match value.minutes {
        None => Some(ReplicationConfigurationRefusal::malformed_xml()),
        Some(minutes) if minutes != REPLICATION_TIME_MINUTES => Some(
            ReplicationConfigurationRefusal::invalid_argument(outside_the_valid_value),
        ),
        Some(_) => None,
    }
}

/// The refusal a rule's `SourceSelectionCriteria` earns.
///
/// "By default, Amazon S3 doesn't replicate objects that are stored at rest using server-side
/// encryption with KMS keys. To replicate Amazon Web Services KMS-encrypted objects, add the
/// following: `SourceSelectionCriteria`, `SseKmsEncryptedObjects`, `Status`,
/// `EncryptionConfiguration`, and `ReplicaKmsKeyID`" (`PutBucketReplication`'s own
/// documentation): the criteria select those objects, and a replica of one is sealed under a
/// key of the DESTINATION — so a rule that opts in needs that key named, which
/// `EncryptionConfiguration` is what names ("specifies the ID (Key ARN or Alias ARN) of the
/// customer managed Amazon Web Services KMS key … for the destination bucket",
/// `EncryptionConfiguration$ReplicaKmsKeyID`, or the related multi-Region key
/// `EncryptionConfiguration$UseSourceMultiRegionKey` names instead).
///
/// Criteria that NAME no such container need no key: one carrying only
/// `ReplicaModifications` ("you can specify this element and set the status to `Enabled` to
/// replicate modifications on replicas", `SourceSelectionCriteria$ReplicaModifications`)
/// selects no KMS-encrypted object, so there is nothing for a destination key to seal.
///
/// A rule that NAMES the container is held to the key whatever status it states — recorded
/// behaviour, and the reading the requirement's own sentence states: the criteria put S3 in
/// charge of those objects, and the only place a replica of one could be sealed is a key of
/// the destination, so the configuration has to name that key for the rule to be applicable at
/// all. Which of those objects the rule then COPIES is the status's own question, read where
/// the replication is carried out ([`super::replication`]).
///
/// And the requirement holds in BOTH directions: a destination naming the
/// `EncryptionConfiguration` while the rule selects none of the KMS-encrypted objects states a
/// key that would seal nothing, which is refused the same way
/// ([`MISSING_SSE_KMS_ENCRYPTED_OBJECTS_MESSAGE`]).
fn source_selection_refusal(
    rule: &ReplicationRule,
) -> Option<ReplicationConfigurationRefusal> {
    let opted_in = rule
        .source_selection_criteria
        .as_ref()
        .is_some_and(|criteria| criteria.sse_kms_encrypted_objects.is_some());
    let names_encryption = rule.destination.encryption_configuration.is_some();
    if !opted_in {
        // The requirement read the OTHER way: a destination carrying an
        // `EncryptionConfiguration` states the key a replica of a KMS-ENCRYPTED object is
        // sealed under, and the `SseKmsEncryptedObjects` beside it is what puts S3 in charge of
        // those objects at all — "to replicate Amazon Web Services KMS-encrypted objects, add
        // the following: `SourceSelectionCriteria`, `SseKmsEncryptedObjects`, `Status`,
        // `EncryptionConfiguration`, and `ReplicaKmsKeyID`" names the five together. So a rule
        // naming the container and selecting none of those objects asks for a key that seals
        // nothing, which is a configuration S3 cannot carry out rather than a payload it cannot
        // parse ([`MISSING_SSE_KMS_ENCRYPTED_OBJECTS_MESSAGE`], recorded behaviour).
        return names_encryption.then(|| {
            ReplicationConfigurationRefusal::invalid_request(
                MISSING_SSE_KMS_ENCRYPTED_OBJECTS_MESSAGE,
            )
        });
    }
    let names_key = rule
        .destination
        .encryption_configuration
        .as_ref()
        .is_some_and(names_a_replica_key);
    (!names_key).then(|| {
        ReplicationConfigurationRefusal::invalid_request(MISSING_REPLICA_KEY_MESSAGE)
    })
}

/// Whether a destination's `EncryptionConfiguration` NAMES the key a replica of a
/// KMS-encrypted object is sealed under.
///
/// Two members name one: `ReplicaKmsKeyID` "specifies the ID (Key ARN or Alias ARN) of the
/// customer managed Amazon Web Services KMS key … for the destination bucket" — so an element
/// the document spelled EMPTY states no id and names no key — and `UseSourceMultiRegionKey`
/// names the source object's multi-Region key instead, which it does when its status is the
/// one that turns it on: a container stating the opt-out, or no status at all, names no key
/// either ([`USE_SOURCE_MULTI_REGION_KEY_ENABLED`]).
fn names_a_replica_key(encryption: &EncryptionConfiguration) -> bool {
    let names_a_managed_key = encryption
        .replica_kms_key_id
        .as_deref()
        .is_some_and(|key| !key.trim().is_empty());
    let uses_the_source_key = encryption
        .use_source_multi_region_key
        .as_ref()
        .is_some_and(|key| key.status == USE_SOURCE_MULTI_REGION_KEY_ENABLED);
    names_a_managed_key || uses_the_source_key
}

/// How many PREDICATES a filter's conjunction names: the key prefix it states, each tag of its
/// predicate list, and the exclusion it names — one predicate each, the three members
/// `ReplicationRuleAndOperator` declares
/// (`smithy_query(query="shape",shape="ReplicationRuleAndOperator")`).
fn and_predicates(and: &ReplicationRuleAndOperator) -> usize {
    usize::from(and.prefix.is_some())
        + and.tags.as_ref().map_or(0, Vec::len)
        + usize::from(and.not.is_some())
}

/// Whether `filter` names a set of objects by TAG, wherever the tag travels: the `Tag` a filter
/// names directly, the ones its `And` conjunction carries, and the ones a `Not` exclusion
/// names — "including within a `Not` or `Or` element"
/// (`smithy_query(query="doc",shape="DeleteMarkerReplication")`).
#[must_use]
pub fn filter_names_a_tag_predicate(filter: &ReplicationRuleFilter) -> bool {
    filter.tag.is_some()
        || filter.and.as_ref().is_some_and(and_names_a_tag_predicate)
        || filter.not.as_ref().is_some_and(not_names_a_tag_predicate)
}

/// See [`filter_names_a_tag_predicate`] — the conjunction's half of it.
fn and_names_a_tag_predicate(and: &ReplicationRuleAndOperator) -> bool {
    and.tags.as_ref().is_some_and(|tags| !tags.is_empty())
        || and.not.as_ref().is_some_and(not_names_a_tag_predicate)
}

/// See [`filter_names_a_tag_predicate`] — the exclusion's half of it, which carries a `Tag`
/// of its own or an `Or` of several.
fn not_names_a_tag_predicate(not: &ReplicationRuleNotOperator) -> bool {
    not.tag.is_some()
        || not.or.as_ref().is_some_and(|or| {
            or.tags.as_ref().is_some_and(|tags: &Vec<Tag>| !tags.is_empty())
        })
}

/// Whether `filter` names one tag KEY twice inside one container of tag predicates — the
/// conjunction's `TagSet` and the `Or` of an exclusion, which are the two places the schema
/// declares a LIST of predicates (`smithy_query(query="shape",shape="ReplicationRuleAndOperator")`
/// and `smithy_query(query="shape",shape="ReplicationRuleOrOperator")`).
///
/// Judged per CONTAINER, because that is the scope a repetition is unanswerable in: the
/// predicates of one list all have to hold of the object, so two of them on one key ask for a
/// tag carrying two values at once. A key named in a conjunction and again under an exclusion
/// is no repetition — the one states what the rule selects and the other what it leaves out,
/// which is a selection S3 can carry out.
#[must_use]
pub fn filter_repeats_a_tag_key(filter: &ReplicationRuleFilter) -> bool {
    filter.and.as_ref().is_some_and(and_repeats_a_tag_key)
        || filter.not.as_ref().is_some_and(not_repeats_a_tag_key)
}

/// See [`filter_repeats_a_tag_key`] — the conjunction's half of it, which carries the
/// predicate list itself and may carry an exclusion of its own.
fn and_repeats_a_tag_key(and: &ReplicationRuleAndOperator) -> bool {
    and.tags.as_deref().is_some_and(repeats_a_tag_key)
        || and.not.as_ref().is_some_and(not_repeats_a_tag_key)
}

/// See [`filter_repeats_a_tag_key`] — the exclusion's half of it: the `Or` it names several
/// predicates under is a container of its own, and its single `Tag` is one predicate, which
/// repeats nothing.
fn not_repeats_a_tag_key(not: &ReplicationRuleNotOperator) -> bool {
    not.or
        .as_ref()
        .is_some_and(|or| or.tags.as_deref().is_some_and(repeats_a_tag_key))
}

/// Whether `tags` names one key more than once. The KEY is what identifies the predicate's
/// subject, so two predicates on one key repeat it whatever values they state — including two
/// predicates stating the same value twice.
fn repeats_a_tag_key(tags: &[Tag]) -> bool {
    let mut named = ::std::collections::BTreeSet::new();
    tags.iter().any(|tag| !named.insert(tag.key.as_str()))
}

/// The two prefixes of a configuration whose rules OVERLAP, or `None` for one whose rules
/// each cover their own subset of the bucket.
///
/// Read over the rules written in the EARLIER schema — the ones scoped by the deprecated bare
/// `Prefix` ([`super::replication::written_in_earlier_schema`]) — because that schema has
/// nothing that says which of two rules covering one object wins: `Priority` "indicates which
/// rule has precedence whenever two or more replication rules conflict"
/// (`ReplicationRule$Priority`) and belongs to the later schema, which is why a rule of it may
/// overlap another. The prefixes compared are the ones those rules STATE, which is the member
/// that schema scopes a rule with; two of them overlap when one is a prefix of the other, a
/// prefix stated EMPTY ("to include all objects in a bucket, specify an empty string",
/// `ReplicationRule$Prefix`) overlapping every one.
///
/// The FIRST pair in document order, so a configuration is told about the first conflict it
/// names. Every pair of those rules is compared, which is work bounded by the rule COUNT the
/// operation has already refused a configuration past
/// ([`super::MAX_REPLICATION_RULES`], checked before this runs) and by the prefixes the one
/// payload carried.
#[must_use]
pub fn overlapping_prefixes(rules: &[ReplicationRule]) -> Option<(String, String)> {
    let scoped: Vec<&str> = rules
        .iter()
        .filter(|rule| super::replication::written_in_earlier_schema(rule))
        .filter_map(|rule| rule.prefix.as_deref())
        .collect();
    for (index, prefix) in scoped.iter().enumerate() {
        for other in scoped.iter().skip(index + 1) {
            if prefix.starts_with(*other) || other.starts_with(*prefix) {
                return Some(((*prefix).to_string(), (*other).to_string()));
            }
        }
    }
    None
}

/// The refusal the DOCUMENT `document` earns for its SHAPE, or `None` for one the published
/// schema admits.
///
/// Walked by the one reading of that question this service has
/// ([`super::document_fault`], over [`REPLICATION_DOCUMENT`]), so the replication document and
/// every other document of this service cannot drift apart on what "validates" means. What it
/// covers is what only the BYTES still carry: an element the schema declares NOWHERE in the
/// container it arrived in — a codec reads an element it does not know by IGNORING it, so a
/// document that misspells, misnests or invents one parses to a configuration missing whatever
/// that element was meant to carry — a child the schema declares at most once inside its
/// container being named there TWICE, which a codec binds to the last value it reads, and bytes
/// no XML reader can walk at all.
///
/// The one repetition S3 answers with a sentence of its OWN is a filter conjunction naming two
/// prefixes ([`AND_OPERATOR_ONE_PREFIX_MESSAGE`]) — the conjunction is "a container for specifying
/// rule filters" (`ReplicationRuleFilter$And`) whose `Prefix` is one member and whose `Tags` is
/// the list, so a second prefix inside it asks for a selection the container cannot express;
/// every other fault is a document that does not validate against the published schema, which is
/// what `MalformedXML` reports. The one exception is mapped here, exactly as
/// [`super::lifecycle_document_rejection`] maps its own.
///
/// Read on the request's own bytes before this service's store is reached, so no caller's
/// payload is walked while the store's guard is held.
#[must_use]
pub fn replication_document_refusal(document: &[u8]) -> Option<ReplicationConfigurationRefusal> {
    match document_fault(&REPLICATION_DOCUMENT, document)? {
        DocumentFault::RepeatedChild { container, child }
            if (container, child) == (AND_OPERATOR_ELEMENT, PREFIX_ELEMENT) =>
        {
            Some(ReplicationConfigurationRefusal::invalid_request(
                AND_OPERATOR_ONE_PREFIX_MESSAGE,
            ))
        }
        _ => Some(ReplicationConfigurationRefusal::malformed_xml()),
    }
}

/// The tables below as the one schema a replication configuration document is walked against.
///
/// Nothing is REQUIRED here: every child the model marks `@required` inside this payload is one
/// the request boundary refuses a document for leaving out — with the same code and the same
/// fixed sentence this walk answers — and the one such member the OPERATION words itself is the
/// `Rules` a configuration states at least one of, which it refuses naming the element
/// (`crate::ops::put_bucket_replication`). Nothing is NUMERIC: the figures this document carries
/// are modelled integers, so the codec binds each from the text itself. A child this schema
/// declares once states that member once, whatever the occurrences carry
/// ([`DocumentSchema::repeats_that_agree`]).
const REPLICATION_DOCUMENT: DocumentSchema = DocumentSchema {
    elements: DECLARED_REPLICATION_ELEMENTS,
    required: &[],
    repeatable: REPEATABLE_REPLICATION_ELEMENTS,
    numeric: &[],
    repeats_that_agree: false,
};

/// The children each container of a replication configuration document DECLARES — the ROOT
/// element first, which is the container the payload IS
/// (`PutBucketReplicationRequest$ReplicationConfiguration` carries `xmlName:
/// ReplicationConfiguration`), so a body whose root names another container of this API does not
/// validate either.
///
/// Source: the payload's own shape closure
/// (`smithy_query(query="closure",operation="PutBucketReplication",
/// model_path="services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json")`),
/// each structure's children being its members under the element name restXml spells them with
/// — their own declared names, except the LISTS of the closure, which carry an `xmlName` and are
/// `@xmlFlattened`: `ReplicationConfiguration$Rules` is spelled `Rule`, the conjunction's and the
/// exclusion's `TagSet` `Tag`, and `ReplicationRuleOrOperator$Prefixes` `Prefix`. A member whose
/// target is a string, a number or an enum is a LEAF, so it declares no child and has no row.
///
/// The ORDER a container's children arrive in is no part of this reading: recorded behaviour
/// SERVES a configuration whose rule states its members in another order, and one whose
/// destination names the class a replica is stored in after the time control that measures its
/// replication.
///
/// The two containers a `ReplicationTimeValue` arrives in are spelled with their own member names
/// (`ReplicationTime$Time` and `Metrics$EventThreshold`), which is what the document names them.
pub const DECLARED_REPLICATION_ELEMENTS: &[(&str, &[&str])] = &[
    ("ReplicationConfiguration", &["Role", "Rule"]),
    (
        "Rule",
        &[
            "ID",
            "Priority",
            "Prefix",
            "Filter",
            "Status",
            "SourceSelectionCriteria",
            "ExistingObjectReplication",
            "Destination",
            "DeleteMarkerReplication",
        ],
    ),
    ("Filter", &["Prefix", "Tag", "And", "Not"]),
    ("And", &["Prefix", "Tag", "Not"]),
    ("Not", &["Prefix", "Tag", "Or"]),
    ("Or", &["Prefix", "Tag"]),
    ("Tag", &["Key", "Value"]),
    (
        "SourceSelectionCriteria",
        &["SseKmsEncryptedObjects", "ReplicaModifications"],
    ),
    ("SseKmsEncryptedObjects", &["Status"]),
    ("ReplicaModifications", &["Status"]),
    ("ExistingObjectReplication", &["Status"]),
    ("DeleteMarkerReplication", &["Status"]),
    (
        "Destination",
        &[
            "Bucket",
            "Account",
            "StorageClass",
            "AccessControlTranslation",
            "EncryptionConfiguration",
            "ReplicationTime",
            "Metrics",
        ],
    ),
    ("AccessControlTranslation", &["Owner"]),
    (
        "EncryptionConfiguration",
        &["ReplicaKmsKeyID", "UseSourceMultiRegionKey"],
    ),
    ("UseSourceMultiRegionKey", &["Status"]),
    ("ReplicationTime", &["Status", "Time"]),
    ("Metrics", &["Status", "EventThreshold"]),
    ("Time", &["Minutes"]),
    ("EventThreshold", &["Minutes"]),
];

/// The elements the one repetition with a sentence of its own is about, spelled as the schema
/// names each (`ReplicationRuleFilter$And` and `ReplicationRuleAndOperator$Prefix`).
const AND_OPERATOR_ELEMENT: &str = "And";
/// See [`AND_OPERATOR_ELEMENT`].
const PREFIX_ELEMENT: &str = "Prefix";

/// The elements of a replication configuration document the schema declares a LIST of, each
/// with the container it is a list IN, so that container may name it as often as the list has
/// entries: `ReplicationConfiguration$Rules` is `xmlFlattened` with `xmlName` `Rule`, the
/// `TagSet` of a filter's conjunction with `xmlName` `Tag`, and an exclusion's `Or` carries a
/// list of each (`smithy_query(query="shape",shape="ReplicationConfiguration")`,
/// `smithy_query(query="shape",shape="ReplicationRuleAndOperator")` and
/// `smithy_query(query="shape",shape="ReplicationRuleOrOperator")`).
pub const REPEATABLE_REPLICATION_ELEMENTS: &[(&str, &str)] = &[
    ("ReplicationConfiguration", "Rule"),
    ("And", "Tag"),
    ("Or", "Tag"),
    ("Or", "Prefix"),
];

/// The longest `ReplicationRule$ID` a configuration may name: "a unique identifier for the
/// rule. The maximum value is 255 characters" (that member's own documentation).
pub const MAX_RULE_ID_CHARS: usize = 255;

/// The `<Message>` S3 refuses an `ID` past [`MAX_RULE_ID_CHARS`] with: the published bound,
/// spelled as the first length the member does NOT admit, and nothing of the request.
#[must_use]
pub fn rule_id_length_message() -> String {
    format!("ID must be less than {} characters", MAX_RULE_ID_CHARS + 1)
}

/// The `<Message>` S3 refuses an `ID` carrying a character outside ASCII with: the
/// requirement itself, as fixed text naming the member and the character class an identifier
/// is written in.
///
/// The sentence AWS words this refusal with is not recovered: the recorded unit compares the
/// message and withholds what it expects, so this states the requirement in the wording family
/// the recordings did confirm for this operation. The CODE, the status and the refusal itself
/// are the recorded ones; the open wording is filed as its own report
/// (`issues/things-that-do-not-work/…-s3-two-putbucketreplication-refusal-sentences-are-not-aws-wording.md`).
pub const NON_ASCII_RULE_ID_MESSAGE: &str = "ID must only contain ASCII characters";

/// The members an `InvalidArgument` of this configuration names in its `<ArgumentName>`,
/// spelled as the schema names the element (`ReplicationRule$ID` and `Destination$Account`).
pub const RULE_ID_ELEMENT: &str = "ID";
/// See [`RULE_ID_ELEMENT`].
pub const DESTINATION_ACCOUNT_ELEMENT: &str = "Account";

/// The lowest `Priority` a replication rule may carry, and the highest.
///
/// The priority "indicates which rule has precedence whenever two or more replication rules
/// conflict… the higher the number, the higher the priority" (`ReplicationRule$Priority`): it is
/// a RANK, and a rank is counted up from the first position rather than through zero, so the
/// member's space runs from that floor to the largest number the `integer` it is typed as reaches
/// (`smithy_query(query="shape",shape="ReplicationRule")` reports `Priority` as an integer, whose
/// space is the 32-bit one).
pub const MIN_RULE_PRIORITY: i32 = 0;
/// See [`MIN_RULE_PRIORITY`].
pub const MAX_RULE_PRIORITY: i32 = i32::MAX;

/// The `<Message>` S3 refuses a `Priority` outside [`MIN_RULE_PRIORITY`]..=[`MAX_RULE_PRIORITY`]
/// with: the published RANGE, both ends of it, and nothing of the request — the sentence states
/// the space the member has rather than the number that missed it.
#[must_use]
pub fn priority_outside_its_range_message() -> String {
    format!("Priority must be between {MIN_RULE_PRIORITY} and {MAX_RULE_PRIORITY}.")
}

/// The `<Message>` S3 refuses a configuration two of whose rules name one `ID` with: the
/// requirement itself, as fixed text naming the member — neither the identifier that was found
/// twice nor the rules carrying it are part of it.
pub const DUPLICATE_RULE_ID_MESSAGE: &str = "Rule Id must be unique";

/// The `<Message>` S3 refuses a tag-based rule asking for its delete markers to be replicated
/// with: the requirement the `DeleteMarkerReplication` container publishes, as fixed text.
pub const DELETE_MARKERS_WITH_TAG_FILTER_MESSAGE: &str =
    "Delete marker replication is not supported if any Tag filter is specified. Please refer \
     to S3 Developer Guide for more information.";

/// The `<Message>` S3 refuses a destination whose `Account` is no account id with: the
/// requirement itself, as fixed text naming the member and what it has to carry. Which value
/// was not an account travels in the refusal's `<ArgumentName>` / `<ArgumentValue>` pair
/// ([`DESTINATION_ACCOUNT_ELEMENT`]).
pub const INVALID_DESTINATION_ACCOUNT_MESSAGE: &str = "Account must contain a valid AccountId";

/// The `<Message>` S3 refuses a destination whose `Account` names an account that does not own
/// the destination bucket with: a sentence stating that the owner differs from the one the
/// member named, fixed text naming the member and nothing of the request.
pub const FOREIGN_DESTINATION_OWNER_MESSAGE: &str =
    "The destination bucket owner is different from the one specified in Account";

/// The `ReplicationTimeStatus` of a control that IS enabled
/// (`smithy_query(query="shape",shape="com.amazonaws.s3#ReplicationTimeStatus")` publishes
/// `[Enabled, Disabled]`).
pub const REPLICATION_TIME_ENABLED: &str = "Enabled";

/// The `MetricsStatus` of metrics that ARE enabled (same two values,
/// `smithy_query(query="shape",shape="com.amazonaws.s3#MetricsStatus")`).
pub const METRICS_ENABLED: &str = "Enabled";

/// The `SseKmsEncryptedObjectsStatus` that OPTS IN to replicating the objects stored under
/// SSE-KMS (`smithy_query(query="shape",shape="com.amazonaws.s3#SseKmsEncryptedObjectsStatus")`
/// publishes `[Enabled, Disabled]`).
pub const SSE_KMS_ENCRYPTED_OBJECTS_ENABLED: &str = "Enabled";

/// The other of those two statuses: the one that OPTS OUT, and so the one a named container
/// selects none of those objects under — read where a replication is carried out, not where a
/// configuration is judged (see [`source_selection_refusal`]).
pub const SSE_KMS_ENCRYPTED_OBJECTS_DISABLED: &str = "Disabled";

/// The `UseSourceMultiRegionKeyStatus` that turns the source object's multi-Region key into
/// the key a replica is sealed under
/// (`smithy_query(query="shape",shape="com.amazonaws.s3#UseSourceMultiRegionKeyStatus")`
/// publishes `[Enabled, Disabled]`): a container stating anything else names no key.
pub const USE_SOURCE_MULTI_REGION_KEY_ENABLED: &str = "Enabled";

/// The minutes a `ReplicationTimeValue` may state: "Valid value: 15"
/// (`ReplicationTimeValue$Minutes`) — the whole published space of the member.
pub const REPLICATION_TIME_MINUTES: i32 = 15;

/// The `<Message>` S3 refuses a `ReplicationTime` whose `Time` states minutes outside
/// [`REPLICATION_TIME_MINUTES`] with: fixed text about the VALUE, naming neither the value the
/// request carried nor the one value the member admits.
pub const INVALID_TIME_MINUTES_MESSAGE: &str = "Invalid time minute value";

/// The same for the minutes a `Metrics` block's `EventThreshold` states, which is its own
/// sentence: the two containers are two members, and the refusal says which one was not a time
/// S3 replicates within.
pub const INVALID_EVENT_THRESHOLD_MINUTES_MESSAGE: &str = "Invalid event threshold minute value";

/// The `<Message>` S3 refuses a destination that asks for S3 Replication Time Control without
/// the metrics that measure it with: the requirement itself, as fixed text naming the two
/// containers and both ways to satisfy it. Nothing of the request is in it.
///
/// ONE sentence for the requirement however a destination breaks it — naming the control with no
/// metrics at all, and naming both with the control enabled beside metrics that are not — so the
/// two layers cannot word one refusal two ways. The metrics' own side of the pairing, an
/// `EventThreshold` with no enabled control to be measured against, is a member refusal with a
/// sentence of its own ([`EVENT_THRESHOLD_WITHOUT_REPLICATION_TIME_MESSAGE`]).
pub const REPLICATION_TIME_AND_METRICS_MESSAGE: &str =
    "Replication destination must contain both ReplicationTime and Metrics or neither.";

/// The `<Message>` S3 refuses a `Metrics` block carrying an `EventThreshold` where the
/// destination states no S3 RTC, or one that is `Disabled`, with: the rule itself, as fixed text
/// naming the two containers it is about and nothing drawn from the request.
///
/// The threshold is "the time threshold for emitting the
/// `s3:Replication:OperationMissedThreshold` event" (`Metrics$EventThreshold`), and that event is
/// missed against the time the CONTROL states — so the member may carry a threshold only where
/// there is an enabled control to measure it against, which is what the sentence states and what
/// recorded behaviour refuses under [`super::INVALID_ARGUMENT_CODE`]. It is NOT the pairing
/// sentence [`REPLICATION_TIME_AND_METRICS_MESSAGE`] states: metrics ALONE are a destination S3
/// applies, so what is refused here is the threshold inside them rather than the metrics beside a
/// missing control.
pub const EVENT_THRESHOLD_WITHOUT_REPLICATION_TIME_MESSAGE: &str =
    "Metrics cannot contain an event threshold when ReplicationTime is not specified or Disabled";

/// The `<Message>` S3 refuses a destination whose S3 RTC is enabled beside metrics that are
/// not with: the requirement itself, as fixed text naming the two containers whose statuses
/// have to agree — the metrics measure the control, so a control nothing measures and metrics
/// that measure no control are both asked for by one such destination.
///
/// The sentence AWS words this refusal with is not recovered either, for the reason
/// [`NON_ASCII_RULE_ID_MESSAGE`] gives and under the same report.
pub const METRICS_STATUS_MUST_MATCH_MESSAGE: &str =
    "Metrics must be enabled when ReplicationTime is enabled";

/// The same for a destination whose metrics name no `EventThreshold` while its S3 RTC is
/// enabled: fixed text naming the container and the element it owes.
pub const EVENT_THRESHOLD_REQUIRED_MESSAGE: &str =
    "ReplicationMetrics must contain an event threshold";

/// The `<ArgumentName>` that refusal names the member at fault in: the REPLICATION METRICS of
/// the destination, as S3 names that container in an argument refusal — the name its own
/// sentence ([`EVENT_THRESHOLD_REQUIRED_MESSAGE`]) states the requirement of, rather than the
/// `Metrics` the document spells the element with.
pub const REPLICATION_METRICS_ELEMENT: &str = "ReplicationMetrics";

/// The `<Message>` S3 refuses a rule opting in to SSE-KMS objects with no replica key with:
/// the requirement itself, as fixed text naming both members that satisfy it.
pub const MISSING_REPLICA_KEY_MESSAGE: &str =
    "ReplicaKmsKeyID or UseSourceMultiRegionKey must be specified in EncryptionConfiguration \
     when SseKmsEncryptedObjects is enabled.";

/// The `<Message>` S3 refuses the same requirement read the other way with — a destination that
/// names the key and a rule that selects none of the objects sealed under it: the requirement
/// itself, as fixed text naming the member the rule owes and the container that owes it.
pub const MISSING_SSE_KMS_ENCRYPTED_OBJECTS_MESSAGE: &str =
    "SseKmsEncryptedObjects must be specified if EncryptionConfiguration is present.";

/// The `<Message>` S3 refuses a configuration two of whose rules cover overlapping prefixes
/// with.
///
/// Fixed text but for the two prefixes it names, which are the rules' own, taken from the
/// request: the sentence states that an overlap was found and says nothing else about the
/// configuration — which rules carry the prefixes is no part of it.
#[must_use]
pub fn overlapping_prefixes_message(first: &str, second: &str) -> String {
    format!("Found overlapping prefixes '{first}' and '{second}'")
}

/// The `<Message>` S3 refuses a filter conjunction naming more than one `Prefix` with: the
/// requirement itself, as fixed text naming the container and the element it may carry one of.
pub const AND_OPERATOR_ONE_PREFIX_MESSAGE: &str = "An And operator may only contain one 'Prefix'.";

/// The `<Message>` S3 refuses a filter naming one tag key in two predicates of one container
/// with ([`filter_repeats_a_tag_key`]): fixed text stating the rule and nothing of the
/// request — neither the key that was repeated nor how often it was named is part of it.
pub const DUPLICATE_TAG_KEYS_MESSAGE: &str = "Duplicate Tag Keys are not allowed.";

/// The `<Message>` S3 refuses a tag predicate of a replication filter whose `Key` carries no
/// characters with: fixed text naming the half of the predicate that was empty.
///
/// A tag predicate matches ONE key to one value ("the rule applies only to objects that have
/// the tag in their tag set", `ReplicationRuleFilter$Tag`), so a predicate with no key selects
/// nothing. The model refuses the value at the request boundary (`Tag$Key` is `@required` with
/// `length {min 1}`), and this is the sentence that refusal carries for this family
/// (`crate::service::published_refusal`).
pub const EMPTY_TAG_KEY_MESSAGE: &str = "Tag key cannot be empty.";
