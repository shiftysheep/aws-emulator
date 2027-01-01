// SPDX-License-Identifier: CC0-1.0

//! What a bucket's stored lifecycle configuration IS and which configurations S3 admits:
//! the published bounds on a configuration, the rejection one that breaks them earns, and
//! the validators the lifecycle write judges a configuration by.

use super::*;

/// How many rules one lifecycle configuration may carry: "An Amazon S3 Lifecycle
/// configuration can have up to 1,000 rules. This limit is not adjustable"
/// (`PutBucketLifecycleConfiguration`'s own documentation).
pub const MAX_LIFECYCLE_RULES: usize = 1_000;

/// The longest rule identifier a lifecycle rule may carry: "Unique identifier for the
/// rule. The value cannot be longer than 255 characters"
/// (`smithy_query(query="shape",shape="LifecycleRule")`, member `ID`). The `ID` shape
/// itself carries no `@length`, so nothing refuses a longer one before this check.
pub const MAX_LIFECYCLE_RULE_ID_CHARS: usize = 255;

/// How many noncurrent versions a lifecycle rule may ask to retain: "You can specify up to
/// 100 noncurrent versions to retain"
/// (`NoncurrentVersionExpiration$NewerNoncurrentVersions`'s own documentation).
pub const MAX_NEWER_NONCURRENT_VERSIONS: i32 = 100;

/// The longest key prefix a lifecycle rule may apply to, in BYTES.
///
/// A prefix identifies "one or more objects to which the rule applies" (`LifecycleRule$Prefix`
/// and `LifecycleRuleFilter$Prefix`), so what bounds it is what bounds an object key: "the
/// name for a key is a sequence of Unicode characters whose UTF-8 encoding is at most 1,024
/// bytes long" (Amazon S3 User Guide, *Creating object key names*). Neither member carries a
/// `@length`, so nothing refuses a longer one before the lifecycle validator does.
pub const MAX_LIFECYCLE_PREFIX_BYTES: usize = 1_024;

/// The elements the lifecycle API serves only in its CURRENT version, each as the document
/// spells it.
///
/// A configuration is written against one version of the API or the other: the rule-level
/// `Prefix` is the form "supported for backward compatibility"
/// (`PutBucketLifecycleConfiguration`'s own documentation), and `Filter` is what replaced it —
/// "we recommend using `Filter` instead of `Prefix` for new PUTs" (`LifecycleRule$Prefix`).
/// The members reachable only through a `Filter` therefore belong to the current version too,
/// and `NewerNoncurrentVersions` is the one of them a rule states outside the filter, so a
/// legacy rule naming it asks for a member that version of the API does not serve
/// ([`LifecycleConfigurationRejection::V1RuleNamesV2Element`]).
pub const LIFECYCLE_V2_ONLY_ELEMENTS: &[&str] = &[FILTER_ELEMENT, NEWER_NONCURRENT_VERSIONS_ARGUMENT];

/// The element a rule's filter arrives in: `LifecycleRule$Filter`, under its own declared
/// name.
pub const FILTER_ELEMENT: &str = "Filter";

/// The sentence S3 refuses a configuration that names `element` where the version of the API
/// it is written against does not serve it with.
///
/// FIXED text around the element the document named, which is the only part of it a caller can
/// act on; the two refusals that state it — a configuration mixing the two rule forms and a
/// legacy rule naming a current-version member — name the same thing to the caller, so they
/// cannot word it two ways.
pub fn lifecycle_v2_only_element_message(element: &str) -> String {
    format!("{element} element can only be used in Lifecycle V2.")
}

/// The TAG predicate of a filter, as the API publishes it in a refusal naming an action that
/// cannot be scoped by one ([`LifecycleConfigurationRejection::UnscopableAction`]): the plural
/// S3's own sentence names the predicate class with, since a conjunction may carry several.
pub const TAG_PREDICATE: &str = "Tags";

/// The OBJECT-SIZE predicate of a filter, as S3's own sentence names the predicate CLASS in a
/// refusal naming an action that cannot be scoped by one
/// ([`LifecycleConfigurationRejection::UnscopableAction`]).
///
/// Either member the API publishes it under (`LifecycleRuleFilter$ObjectSizeGreaterThan` and
/// `$ObjectSizeLessThan`) scopes a rule by the same thing — an object's size — so the refusal
/// names that one thing, the way [`TAG_PREDICATE`] names the tag class once however many tag
/// predicates a conjunction carries.
pub const OBJECT_SIZE_PREDICATE: &str = "Object Size";

/// The action a current-version transition is named by in a refusal, and the member of it
/// that carries the day count — the two names S3's transition refusals are built from.
///
/// `Transition$Days` is "indicates the number of days after creation when objects are
/// transitioned to the specified storage class"
/// (`smithy_query(query="shape",shape="Transition")`), and a refusal about it names the
/// action and that member, so both come from the model rather than from one request.
pub const TRANSITION_ACTION: (&str, &str) = ("Transition", "Days");

/// The same pair for a transition that states WHEN it is due as a date rather than as a day
/// count: the same action, and its own `Transition$Date` member — "indicates at what date the
/// object is to be moved or deleted"
/// (`smithy_query(query="shape",shape="Transition")`). A refusal names the member the
/// transitions it is about actually stated, because that is the one the caller changes.
pub const DATE_TRANSITION_ACTION: (&str, &str) = ("Transition", "Date");

/// The same pair for a NONCURRENT-version transition: the action
/// `NoncurrentVersionTransition` and its own day member `NoncurrentDays`
/// (`smithy_query(query="shape",shape="NoncurrentVersionTransition")`).
pub const NONCURRENT_VERSION_TRANSITION_ACTION: (&str, &str) =
    ("NoncurrentVersionTransition", "NoncurrentDays");

/// The action that cancels an upload still in progress, as the API publishes it
/// (`LifecycleRule$AbortIncompleteMultipartUpload`) — how a refusal names it.
pub const ABORT_INCOMPLETE_MULTIPART_UPLOAD_ACTION: &str = "AbortIncompleteMultipartUpload";

/// The action that removes a delete marker with no noncurrent versions, as the API publishes
/// it (`LifecycleExpiration$ExpiredObjectDeleteMarker`).
pub const EXPIRED_OBJECT_DELETE_MARKER_ACTION: &str = "ExpiredObjectDeleteMarker";

/// The action that expires the NONCURRENT versions of an object, as the API publishes it, and
/// the member of it that carries the day count (`LifecycleRule$NoncurrentVersionExpiration`
/// and `NoncurrentVersionExpiration$NoncurrentDays`) — the pair a refusal about either is built
/// from, stated as [`NONCURRENT_VERSION_TRANSITION_ACTION`] states the transition's.
pub const NONCURRENT_VERSION_EXPIRATION_ACTION: (&str, &str) =
    ("NoncurrentVersionExpiration", "NoncurrentDays");

/// The two actions a filter PREDICATE cannot scope, each naming the thing it acts on.
///
/// `AbortIncompleteMultipartUpload` acts on an upload still in progress, which carries no
/// object tags and has no object size yet, and `ExpiredObjectDeleteMarker` acts on a delete
/// marker, which carries neither — so a rule whose filter names a tag or an object-size bound
/// cannot carry either ([`LifecycleConfigurationRejection::UnscopableAction`]).
pub const UNSCOPABLE_LIFECYCLE_ACTIONS: [&str; 2] = [
    ABORT_INCOMPLETE_MULTIPART_UPLOAD_ACTION,
    EXPIRED_OBJECT_DELETE_MARKER_ACTION,
];

/// The default minimum-object-size behaviour a lifecycle configuration carries when the
/// request names no `TransitionDefaultMinimumObjectSize`.
///
/// One of that member's two values
/// (`smithy_query(query="shape",shape="TransitionDefaultMinimumObjectSize")`), and the one
/// whose documentation states the DEFAULT: "`all_storage_classes_128K` - Objects smaller
/// than 128 KB will not transition to any storage class by default."
pub const DEFAULT_TRANSITION_MINIMUM_OBJECT_SIZE: &str = "all_storage_classes_128K";

/// The storage classes a lifecycle transition may name, WARMEST FIRST, each with its
/// published minimum storage duration in days.
///
/// The ORDER is the one the Amazon S3 User Guide's transition chart allows a lifecycle
/// rule to follow — Standard-IA, then Intelligent-Tiering, then One Zone-IA, then Glacier
/// Instant Retrieval, then Glacier Flexible Retrieval, then Glacier Deep Archive — and
/// transitions in the other direction, from a colder class to a warmer one, are not
/// supported at all. The DAYS are each class's minimum storage duration from the same
/// guide's storage-class comparison (30 days for the two infrequent-access classes, 90 for
/// the two Glacier retrieval classes, 180 for Deep Archive, none for Intelligent-Tiering),
/// which is how long an object stays in a class before a later transition may move it on.
///
/// Every value is one of `TransitionStorageClass`'s enum values
/// (`smithy_query(query="shape",shape="TransitionStorageClass")`).
pub const TRANSITION_STORAGE_CLASS_CHAIN: [(&str, i32); 6] = [
    ("STANDARD_IA", 30),
    ("INTELLIGENT_TIERING", 0),
    ("ONEZONE_IA", 30),
    ("GLACIER_IR", 90),
    ("GLACIER", 90),
    ("DEEP_ARCHIVE", 180),
];

/// Where `storage_class` sits in [`TRANSITION_STORAGE_CLASS_CHAIN`] — the lower the rank,
/// the warmer the class — or `None` for a value that is not a transition storage class.
pub fn transition_storage_class_rank(storage_class: &str) -> Option<usize> {
    TRANSITION_STORAGE_CLASS_CHAIN
        .iter()
        .position(|(class, _)| *class == storage_class)
}

/// The published minimum storage duration of `storage_class`, in days, or `None` for a
/// value that is not a transition storage class. See [`TRANSITION_STORAGE_CLASS_CHAIN`].
pub fn minimum_storage_duration_days(storage_class: &str) -> Option<i32> {
    TRANSITION_STORAGE_CLASS_CHAIN
        .iter()
        .find(|(class, _)| *class == storage_class)
        .map(|(_, days)| *days)
}

/// Seconds in one day, the unit a lifecycle `Date` is judged in: the member's time "is
/// always midnight UTC" (`LifecycleExpiration$Date`), so the value is a whole number of
/// these.
pub(super) const SECONDS_PER_DAY: i64 = 86_400;

/// Whether `date` is midnight UTC — the only time of day a lifecycle `Date` may carry:
/// "The date value must conform to the ISO 8601 format. The time is always midnight UTC"
/// (`LifecycleExpiration$Date`, and `Transition$Date` says the same).
pub(super) fn is_utc_midnight(date: &::aws_smithy_types::DateTime) -> bool {
    date.subsec_nanos() == 0 && date.secs().rem_euclid(SECONDS_PER_DAY) == 0
}

/// The lifecycle configuration a bucket carries: the rules it was put with, and the
/// minimum-object-size behaviour that put applied to them.
///
/// The MODELLED rules are stored whole, the way [`Bucket::replication`] stores its
/// container: `Rules` is exactly what the put carries and what
/// `GetBucketLifecycleConfiguration` reports back, so a read answers the configuration the
/// bucket actually carries rather than a re-derived copy of it. Each rule's `ID` is filled
/// in here if the request omitted it ([`ComAmazonawsS3Amazons3State::put_lifecycle_configuration`]),
/// so every later read reports the same identifier.
#[derive(Debug, Clone, Default)]
pub struct BucketLifecycle {
    /// The configuration's rules, in the order the request carried them.
    pub rules: Vec<crate::ops::types::LifecycleRule>,
    /// Which default minimum object size behaviour applies to the configuration — the
    /// value the put named, or [`DEFAULT_TRANSITION_MINIMUM_OBJECT_SIZE`] when it named
    /// none. Reported back by both the put and the read.
    ///
    /// `None` for a configuration carried by a DIRECTORY bucket: the behaviour "applies to
    /// general purpose buckets only. It is not supported for directory bucket lifecycle
    /// configurations"
    /// (`PutBucketLifecycleConfigurationRequest$TransitionDefaultMinimumObjectSize`), so such
    /// a configuration has none and neither the put nor the read reports one.
    pub transition_default_minimum_object_size: Option<String>,
}

/// Why a lifecycle configuration may not be stored on a bucket.
///
/// Each variant names the member that is wrong and the published constraint it breaks, so
/// the refusal's message states the rule the caller has to satisfy rather than one
/// request's wording. [`Self::code`] is the wire error code each one goes out with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LifecycleConfigurationRejection {
    /// The DOCUMENT the configuration arrived in does not validate against the schema S3
    /// publishes for it: an element the schema does not declare where it arrived, a
    /// container missing a child it requires, or bytes no XML reader can walk
    /// ([`lifecycle_document_rejection`] decides it).
    MalformedDocument,
    /// A configuration naming no rule at all: `BucketLifecycleConfiguration$Rules` is a
    /// REQUIRED member, so a document naming none does not validate against the schema S3
    /// publishes.
    NoRules,
    /// More rules than [`MAX_LIFECYCLE_RULES`].
    TooManyRules {
        /// How many the document carried.
        count: usize,
    },
    /// An `ID` longer than [`MAX_LIFECYCLE_RULE_ID_CHARS`] characters.
    IdTooLong {
        /// Which rule carries it, counted from 1 as the document orders them.
        rule: usize,
        /// How many characters it carried.
        length: usize,
        /// The identifier itself, which the refusal names as the argument's value.
        id: String,
    },
    /// A key prefix longer than [`MAX_LIFECYCLE_PREFIX_BYTES`], wherever the rule states it.
    PrefixTooLong {
        /// Which rule carries it, counted from 1 as the document orders them.
        rule: usize,
        /// How many bytes it carried.
        bytes: usize,
    },
    /// A `Filter`'s `And` naming several `Prefix` elements: the operator applies a logical AND
    /// to "two or more predicates" (`LifecycleRuleAndOperator`'s own documentation), and the
    /// prefix is ONE of them — a conjunction of two prefixes selects the keys that start with
    /// both, which no key does.
    AndNamesSeveralPrefixes,
    /// Two rules carrying the same `ID`, which is "unique identifier for the rule".
    DuplicateId {
        /// Which rule repeats an identifier an earlier rule already carries.
        rule: usize,
        /// The repeated identifier.
        id: String,
    },
    /// A rule naming BOTH the legacy `Prefix` and a `Filter`: the two are alternatives —
    /// "`Filter` is required if the `LifecycleRule` does not contain a `Prefix` element"
    /// (`LifecycleRule$Filter`).
    PrefixAndFilter {
        /// Which rule names both.
        rule: usize,
    },
    /// A rule naming NEITHER a `Prefix` nor a `Filter`, so nothing says which objects it
    /// applies to. Same sentence as [`Self::PrefixAndFilter`].
    NoPrefixOrFilter {
        /// Which rule names neither.
        rule: usize,
    },
    /// One configuration mixing a legacy `Prefix` rule with a `Filter` rule: a
    /// configuration is written against one version of the API or the other, and the
    /// `Prefix` form is the one "supported for backward compatibility"
    /// (`PutBucketLifecycleConfiguration`'s own documentation).
    MixedPrefixAndFilterRules {
        /// The first rule naming a legacy `Prefix`.
        prefix_rule: usize,
        /// The first rule naming a `Filter`.
        filter_rule: usize,
    },
    /// A rule written in the LEGACY form — one that identifies its objects with the
    /// rule-level `Prefix` rather than with a `Filter` — naming an element the API serves
    /// only in the current one ([`LIFECYCLE_V2_ONLY_ELEMENTS`]).
    V1RuleNamesV2Element {
        /// Which rule names it.
        rule: usize,
        /// The element it names, as the API publishes it.
        element: &'static str,
    },
    /// A `Filter` naming more than one predicate directly: "A `Filter` must have exactly
    /// one of `Prefix`, `Tag`, `ObjectSizeGreaterThan`, `ObjectSizeLessThan`, or `And`
    /// specified" (`LifecycleRule$Filter`) — several conditions travel inside `And`.
    FilterNamesSeveralPredicates {
        /// Which rule carries that filter.
        rule: usize,
        /// How many predicates it named.
        named: usize,
    },
    /// An object-size bound outside the range S3 admits for the member it arrived on: below
    /// that member's own floor, or past [`MAX_LIFECYCLE_OBJECT_SIZE_BYTES`].
    ObjectSizeOutsideRange {
        /// The member that carried it, as the API publishes it.
        member: &'static str,
        /// The LOWEST value that member admits ([`lifecycle_object_size_floor`]).
        floor: i64,
    },
    /// An object-size range no object can be in, because the minimum is not below the
    /// maximum.
    ///
    /// The refusal states the rule and no value of the request
    /// ([`INVERTED_OBJECT_SIZE_RANGE_MESSAGE`]), so the two bounds are not carried here.
    ObjectSizeRangeEmpty,
    /// A rule naming no action at all: a lifecycle rule carries "one or more lifecycle
    /// transition and expiration actions that you want Amazon S3 to perform on the objects
    /// identified by the filter" (`PutBucketLifecycleConfiguration`'s own documentation).
    NoAction {
        /// Which rule names none.
        rule: usize,
    },
    /// An `Expiration` naming more than one of `Days`, `Date` and
    /// `ExpiredObjectDeleteMarker`, which are alternatives: the delete-marker form "cannot
    /// be specified with Days or Date" (`LifecycleExpiration$ExpiredObjectDeleteMarker`).
    SeveralExpirationPredicates {
        /// Which rule carries that expiration.
        rule: usize,
        /// How many of the three it named.
        named: usize,
    },
    /// An `Expiration` naming NONE of `Days`, `Date` and `ExpiredObjectDeleteMarker`: the
    /// container is "the expiration for the lifecycle of the object in the form of date, days
    /// and, whether the object has a delete marker" (`LifecycleRule$Expiration`), so one that
    /// states none of the three states no expiration and the document it arrived in does not
    /// validate.
    ExpirationWithoutPredicate {
        /// Which rule carries that expiration.
        rule: usize,
    },
    /// A day count that is not a non-zero positive integer, where the member's own
    /// documentation requires one ("The value must be a non-zero positive integer").
    NonPositiveDays {
        /// The member that carried it.
        member: &'static str,
        /// The action that member belongs to.
        action: &'static str,
        /// The count that member carried, which the refusal names as the argument's value.
        value: i64,
    },
    /// A `Transition$Days` below zero: that one "can be `0` or any positive integer".
    NegativeDays {
        /// The member that carried it.
        member: &'static str,
        /// The action that member belongs to.
        action: &'static str,
        /// The count that member carried, which the refusal names as the argument's value.
        value: i64,
    },
    /// A `Date` whose time of day is not midnight UTC. See [`is_utc_midnight`].
    DateNotMidnight {
        /// Which rule carries it.
        rule: usize,
        /// The member that carried it.
        member: &'static str,
        /// The instant it carried, as this service renders a refused timestamp
        /// ([`refused_timestamp_text`]) — what the refusal names as the argument's value.
        value: String,
    },
    /// One rule mixing `Date`-based and `Days`-based actions: a rule is written against
    /// one clock or the other, since a day count is measured from each object's own
    /// creation while a date is the same instant for every object.
    MixedDateAndDays {
        /// WHICH actions of the rule mix them, as S3's sentence names them
        /// ([`MIXED_TRANSITION_ACTIONS`], [`MIXED_EXPIRATION_AND_TRANSITION_ACTIONS`]).
        actions: &'static str,
        /// The scope of the rule carrying them, as S3 describes a filter.
        filter: String,
    },
    /// A transition action naming no storage class, so nothing says where the object goes.
    TransitionWithoutStorageClass {
        /// Which rule carries it.
        rule: usize,
        /// The action that carried it.
        member: &'static str,
    },
    /// An action naming no day count and no date, so nothing says when it is due.
    ActionWithoutWhen {
        /// Which rule carries it.
        rule: usize,
        /// The action that carried it.
        member: &'static str,
    },
    /// Two transitions of one rule naming the same storage class, so one of them could
    /// never move the object anywhere.
    DuplicateTransitionStorageClass {
        /// The action both transitions belong to, as the API publishes it
        /// ([`TRANSITION_ACTION`], [`NONCURRENT_VERSION_TRANSITION_ACTION`]).
        action: &'static str,
        /// The scope of the rule carrying them, as S3 describes a filter.
        filter: String,
    },
    /// A transition to a WARMER class than the one an earlier transition of the same rule
    /// already moved the object to. See [`TRANSITION_STORAGE_CLASS_CHAIN`].
    ///
    /// BOXED: this is the widest of these refusals, and a rejection travels as the `Err` half
    /// of every validation result in this module, so its payload is held behind one pointer
    /// rather than widening every one of them.
    TransitionToWarmerClass(Box<TransitionChainFault>),
    /// A transition due before the class the object is in has been held for its minimum
    /// storage duration. See [`TRANSITION_STORAGE_CLASS_CHAIN`].
    ///
    /// BOXED for the reason [`Self::TransitionToWarmerClass`] is: a rejection travels as the
    /// `Err` half of every validation result in this module, so the widest payloads are held
    /// behind one pointer rather than widening every one of them.
    TransitionBeforeMinimumDuration(Box<TransitionSpacingFault>),
    /// A rule asking to retain a number of noncurrent versions outside the published range:
    /// "You can specify up to 100 noncurrent versions to retain"
    /// (`NoncurrentVersionExpiration$NewerNoncurrentVersions`), of which there is at least
    /// one ([`MAX_NEWER_NONCURRENT_VERSIONS`]).
    NewerNoncurrentVersionsOutsideRange {
        /// The action the member belongs to, as the API publishes it.
        action: &'static str,
        /// The count it named.
        count: i32,
    },
    /// A `Filter`'s `And` carrying fewer than [`MIN_LIFECYCLE_AND_PREDICATES`] predicates:
    /// the operator "is used in a Lifecycle Rule Filter to apply a logical AND to two or
    /// more predicates" (`LifecycleRuleAndOperator`'s own documentation), so a conjunction
    /// of one thing is not one.
    AndWithTooFewPredicates {
        /// Which rule carries it.
        rule: usize,
        /// How many predicates it named.
        named: usize,
    },
    /// Two tag predicates of one filter naming the same key: a tag predicate matches one
    /// key to one value, so two on the same key can never both hold.
    DuplicateTagKey {
        /// Which rule carries them.
        rule: usize,
        /// The key named twice.
        key: String,
    },
    /// A tag predicate whose key is outside the published bounds: shorter than one
    /// character, or longer than [`MAX_TAG_KEY_CHARS`].
    TagKeyOutsideBounds {
        /// Which rule carries it.
        rule: usize,
        /// How long the key is.
        chars: usize,
    },
    /// A tag predicate whose value is longer than [`MAX_TAG_VALUE_CHARS`] characters.
    TagValueTooLong {
        /// Which rule carries it.
        rule: usize,
        /// How long the value is.
        chars: usize,
    },
    /// An action that acts on something a filter PREDICATE does not describe, in a rule whose
    /// filter names one of them: an incomplete multipart upload carries no object tags yet and
    /// has no object size, and a delete marker carries neither, so neither action can be
    /// scoped by a tag or by an object-size bound.
    UnscopableAction {
        /// Which rule carries it.
        rule: usize,
        /// The action that cannot be scoped that way.
        action: &'static str,
        /// The predicate it cannot be scoped by, as the API publishes it
        /// ([`TAG_PREDICATE`], [`OBJECT_SIZE_PREDICATE`]).
        predicate: &'static str,
    },
    /// An `Expiration` due no later than the last `Transition` of the same rule, so the
    /// object would be expired before — or on the same day as — a transition that is meant
    /// to move it first.
    ExpirationNotAfterTransition {
        /// The member the rule states both due times in — `Days` for a rule written against
        /// a day count and `Date` for one written against a calendar date — which is what
        /// the sentence names and what the refusal names as the argument.
        member: &'static str,
        /// The scope of the rule carrying them, as S3 describes a filter.
        filter: String,
        /// The value the EXPIRATION's own member carried — the offending one, since it is
        /// the value the sentence says has to come later — as a refused value of that member
        /// is rendered ([`refused_epoch_millis_text`] for a date).
        value: String,
    },
}

/// What a transition chain that runs from a colder class to a WARMER one states: the action
/// both transitions belong to, the set of objects the rule applies to, the two classes, and the
/// value the caller has to raise.
///
/// Its own struct because the variant carrying it is boxed — see
/// [`LifecycleConfigurationRejection::TransitionToWarmerClass`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransitionChainFault {
    /// The action both transitions belong to and the member carrying their due time
    /// ([`TRANSITION_ACTION`], [`DATE_TRANSITION_ACTION`] or
    /// [`NONCURRENT_VERSION_TRANSITION_ACTION`]).
    pub action: (&'static str, &'static str),
    /// The scope of the rule carrying them, as S3 describes a filter.
    pub filter: String,
    /// The COLDER class, the one the earlier transition names.
    pub colder: String,
    /// The WARMER class, the one the later transition names.
    pub warmer: String,
    /// The value the WARMER transition's own due-time member carried — the value the sentence
    /// says the colder transition's has to be greater than, as the request stated it
    /// ([`DocumentedTransition::value`]).
    pub value: String,
}

/// What a transition chain that moves an object on before its class's minimum storage duration
/// has run states: the action both transitions belong to, the set of objects the rule applies
/// to, the two classes, how many days apart they have to be, and the value the caller has to
/// raise.
///
/// Its own struct because the variant carrying it is boxed — see
/// [`LifecycleConfigurationRejection::TransitionBeforeMinimumDuration`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransitionSpacingFault {
    /// The action both transitions belong to and the member carrying their day counts.
    pub action: (&'static str, &'static str),
    /// The scope of the rule carrying them, as S3 describes a filter.
    pub filter: String,
    /// The class the object is in, whose minimum storage duration is the gap.
    pub earlier: String,
    /// The class the later transition names.
    pub later: String,
    /// How many days apart they have to be.
    pub minimum: i32,
    /// The day count the refusal echoes: the LATER transition's own, which is the value the
    /// sentence says has to be that many days past the earlier one's.
    pub value: String,
}

impl LifecycleConfigurationRejection {
    /// The wire error code S3 answers this refusal with.
    ///
    /// Three codes from S3's published "Error responses" list, all HTTP 400, chosen the way
    /// [`CorsConfigurationRejection::code`] chooses between the first two: a document that
    /// does not satisfy the schema the API publishes — the rule COUNT included, since the
    /// published schema is what bounds a configuration at [`MAX_LIFECYCLE_RULES`] rules —
    /// is [`MALFORMED_XML_CODE`]; a single member whose VALUE is outside what that member
    /// accepts, or whose value cannot hold beside the value of another member of the same
    /// action, is [`INVALID_ARGUMENT_CODE`]; and a configuration whose members are each
    /// acceptable but which together ask for something S3 cannot carry out is
    /// [`INVALID_REQUEST_CODE`].
    pub fn code(&self) -> &'static str {
        match self {
            Self::MalformedDocument
            | Self::NoRules
            | Self::TooManyRules { .. }
            | Self::PrefixAndFilter { .. }
            | Self::NoPrefixOrFilter { .. }
            | Self::FilterNamesSeveralPredicates { .. }
            | Self::SeveralExpirationPredicates { .. }
            | Self::ExpirationWithoutPredicate { .. }
            | Self::TransitionWithoutStorageClass { .. }
            | Self::ActionWithoutWhen { .. }
            | Self::AndWithTooFewPredicates { .. } => MALFORMED_XML_CODE,
            Self::TagKeyOutsideBounds { .. } | Self::TagValueTooLong { .. } => {
                INVALID_REQUEST_CODE
            }
            Self::IdTooLong { .. }
            | Self::DuplicateId { .. }
            | Self::NonPositiveDays { .. }
            | Self::NegativeDays { .. }
            | Self::DateNotMidnight { .. }
            | Self::TransitionToWarmerClass(..)
            | Self::TransitionBeforeMinimumDuration(..)
            | Self::ExpirationNotAfterTransition { .. }
            | Self::NewerNoncurrentVersionsOutsideRange { .. } => INVALID_ARGUMENT_CODE,
            Self::MixedDateAndDays { .. }
            | Self::MixedPrefixAndFilterRules { .. }
            | Self::V1RuleNamesV2Element { .. }
            | Self::PrefixTooLong { .. }
            | Self::AndNamesSeveralPrefixes
            | Self::ObjectSizeOutsideRange { .. }
            | Self::ObjectSizeRangeEmpty
            | Self::NoAction { .. }
            | Self::DuplicateTagKey { .. }
            | Self::UnscopableAction { .. }
            | Self::DuplicateTransitionStorageClass { .. } => INVALID_REQUEST_CODE,
        }
    }

    /// The `<Message>` this refusal goes out with.
    ///
    /// A refusal S3 answers [`MALFORMED_XML_CODE`] with carries that code's own FIXED
    /// published text ([`MALFORMED_XML_MESSAGE`]) rather than anything about this
    /// configuration: the code says the document did not validate against the published
    /// schema, and the schema is the same for every document. Every other refusal states
    /// the rule the caller has to satisfy, which is what [`Display`](std::fmt::Display)
    /// writes.
    pub fn message(&self) -> String {
        if self.code() == MALFORMED_XML_CODE {
            return MALFORMED_XML_MESSAGE.to_string();
        }
        self.to_string()
    }

    /// The `<ArgumentName>` / `<ArgumentValue>` pair this refusal names the argument it is
    /// about by, or `None` for one that is about no single argument.
    ///
    /// S3's `InvalidArgument` document carries that pair beside its code and message, and the
    /// MESSAGE of a refused day count states the rule the value broke rather than the value —
    /// the same sentence for every count that breaks it — so the pair is the only part of the
    /// refusal that says which member the caller has to change and what it sent. The name is
    /// the member as the API publishes it and the value is the count that member carried, so
    /// neither is invented here.
    ///
    /// A refusal about a SET of members that names no single value — a rule written against
    /// two clocks, whose sentence names the actions rather than one count — answers `None`, and
    /// so does one S3 answers a code of its own rather than [`INVALID_ARGUMENT_CODE`].
    pub fn argument(&self) -> Option<(&'static str, String)> {
        match self {
            Self::NonPositiveDays { member, value, .. }
            | Self::NegativeDays { member, value, .. } => Some((member, value.to_string())),
            Self::IdTooLong { id, .. } | Self::DuplicateId { id, .. } => {
                Some((RULE_ID_ARGUMENT, id.clone()))
            }
            Self::DateNotMidnight { value, .. } => Some((DATE_ARGUMENT, value.clone())),
            // The expiration that is not after the rule's last transition names the member
            // both due times are stated in and the value the EXPIRATION carried: the sentence
            // states neither, so the pair is the only part of the refusal that says which
            // value the caller has to raise and what it sent.
            Self::ExpirationNotAfterTransition { member, value, .. } => {
                Some((member, value.clone()))
            }
            Self::NewerNoncurrentVersionsOutsideRange { count, .. } => {
                Some((NEWER_NONCURRENT_VERSIONS_ARGUMENT, count.to_string()))
            }
            // The chain that runs the wrong way, and the one that moves an object on before
            // its class's minimum storage duration has run, each name the due-time member of
            // the action that carried them and the value one of the two transitions stated:
            // the sentence states no value at all, so the pair is the only part of the refusal
            // that says which member the caller has to change and what it sent.
            Self::TransitionToWarmerClass(fault) => {
                Some((fault.action.1, fault.value.clone()))
            }
            Self::TransitionBeforeMinimumDuration(fault) => {
                Some((fault.action.1, fault.value.clone()))
            }
            _ => None,
        }
    }
}

/// The rule identifier as the API publishes it (`LifecycleRule$ID`), which is how a refusal
/// about one names the argument the caller has to change.
pub const RULE_ID_ARGUMENT: &str = "ID";

/// The member a transition names its target class in (`Transition$StorageClass` and
/// `NoncurrentVersionTransition$StorageClass` are both spelled `StorageClass`), which is what
/// a refusal about two transitions naming one class names.
pub const STORAGE_CLASS_ARGUMENT: &str = "StorageClass";

/// The element one lifecycle rule arrives in, as restXml spells it
/// (`BucketLifecycleConfiguration$Rules` carries `xmlName: Rule`) \u2014 what a refusal about two
/// actions of ONE rule names the container by.
pub const RULE_ELEMENT: &str = "Rule";

/// The member an action states a day COUNT in (`LifecycleExpiration$Days` and
/// `Transition$Days` are both spelled `Days` in the document) \u2014 the counterpart of
/// [`DATE_ARGUMENT`], which is the member the same action states a calendar date in.
pub const DAYS_ARGUMENT: &str = "Days";

/// How a refusal comparing two due times of one rule words the comparison for the member they
/// are stated in: a calendar DATE is an instant, so one has to be LATER than the other, and a
/// day COUNT is a number, so one has to be GREATER \u2014 the same relation either way, worded as
/// the member's own units are read.
fn later_than_comparative(member: &str) -> &'static str {
    match member == DATE_ARGUMENT {
        true => "later than",
        false => "greater than",
    }
}

/// The ends of the range an object-size predicate's value is stated against, in BYTES.
///
/// The FLOOR is the member's own: `ObjectSizeGreaterThan` states "the minimum object size to
/// which the rule applies", and every object is larger than nothing, so zero is a bound it may
/// state; `ObjectSizeLessThan` is the maximum, and no object is smaller than nothing, so a
/// maximum of zero selects no object at all and the member's own floor is one byte up
/// ([`lifecycle_object_size_floor`]). The UPPER end is the largest object size either member is
/// compared against, and is the one S3's own sentence for this refusal states ([`LifecycleConfigurationRejection::ObjectSizeOutsideRange`]),
/// neither member carrying a `@range` that would bound it before the lifecycle validator does.
pub const MIN_OBJECT_SIZE_GREATER_THAN_BYTES: i64 = 0;
/// See [`MIN_OBJECT_SIZE_GREATER_THAN_BYTES`].
pub const MIN_OBJECT_SIZE_LESS_THAN_BYTES: i64 = 1;
/// See [`MIN_OBJECT_SIZE_GREATER_THAN_BYTES`].
pub const MAX_LIFECYCLE_OBJECT_SIZE_BYTES: i64 = 1_099_511_627_776_000;

/// The member a filter's lower bound on an object size arrives on, and the member its upper
/// bound arrives on, as the API publishes them (`LifecycleRuleFilter$ObjectSizeGreaterThan` and
/// `$ObjectSizeLessThan`, the same two members `LifecycleRuleAndOperator` carries).
pub const OBJECT_SIZE_GREATER_THAN_MEMBER: &str = "ObjectSizeGreaterThan";
/// See [`OBJECT_SIZE_GREATER_THAN_MEMBER`].
pub const OBJECT_SIZE_LESS_THAN_MEMBER: &str = "ObjectSizeLessThan";

/// The lowest object size `member` may state. See [`MIN_OBJECT_SIZE_GREATER_THAN_BYTES`].
fn lifecycle_object_size_floor(member: &str) -> i64 {
    match member == OBJECT_SIZE_LESS_THAN_MEMBER {
        true => MIN_OBJECT_SIZE_LESS_THAN_BYTES,
        false => MIN_OBJECT_SIZE_GREATER_THAN_BYTES,
    }
}

/// How S3's sentence names the actions of a rule whose TRANSITIONS are written against two
/// clocks: "Found mixed 'Date' and 'Days' based Transition actions in lifecycle rule for filter
/// '…'" — recorded behaviour, in which the actions and the filter description are the only
/// variable parts.
pub const MIXED_TRANSITION_ACTIONS: &str = "Transition actions";

/// And how it names them when the rule's EXPIRATION is the half that disagrees with its
/// transitions: the same sentence, naming both kinds of action.
pub const MIXED_EXPIRATION_AND_TRANSITION_ACTIONS: &str = "Expiration and Transition actions";

/// The same for the date an action is measured from (`LifecycleExpiration$Date` and
/// `Transition$Date` are both spelled `Date` in the document).
pub const DATE_ARGUMENT: &str = "Date";

/// And for the count of noncurrent versions a rule retains
/// (`NoncurrentVersionExpiration$NewerNoncurrentVersions`).
pub const NEWER_NONCURRENT_VERSIONS_ARGUMENT: &str = "NewerNoncurrentVersions";

/// The `<Message>` S3 refuses an object-size range whose minimum is not below its maximum
/// with.
///
/// FIXED text, naming the two MEMBERS the caller has to reconcile and nothing of the request:
/// the sizes the rule named are not in it, so two filters that invert the range the same way
/// are refused with one sentence. The members are spelled as the API publishes them
/// (`LifecycleRuleFilter$ObjectSizeGreaterThan` and `$ObjectSizeLessThan`), each in the single
/// quotes S3's own sentence puts a member name in.
pub const INVERTED_OBJECT_SIZE_RANGE_MESSAGE: &str =
    "'ObjectSizeLessThan' has to be a value greater than 'ObjectSizeGreaterThan'.";

/// The `<Message>` S3 refuses a filter `And` naming several `Prefix` elements with.
///
/// FIXED text, naming the operator and the member it may state once, with nothing of the
/// request in it: the two prefixes the conjunction named are not in it, so every such
/// conjunction is refused with one sentence. The member is spelled as the API publishes it
/// (`LifecycleRuleAndOperator$Prefix`), in the single quotes S3's own sentence puts it in.
pub const AND_SEVERAL_PREFIXES_MESSAGE: &str = "An And operator may only contain one 'Prefix'.";

impl std::fmt::Display for LifecycleConfigurationRejection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            // The code's own FIXED published text: the document did not validate against the
            // published schema, and that schema is the same for every document, so this
            // variant's sentence is never read (see
            // [`LifecycleConfigurationRejection::message`]) and states the rule only.
            Self::MalformedDocument => write!(
                f,
                "the document does not validate against the published lifecycle \
                 configuration schema"
            ),
            Self::NoRules => write!(
                f,
                "LifecycleConfiguration.Rules names no Rule; a lifecycle configuration \
                 carries at least one rule"
            ),
            Self::TooManyRules { count } => write!(
                f,
                "LifecycleConfiguration.Rules carries {count} rules, more than the \
                 {MAX_LIFECYCLE_RULES} rules one lifecycle configuration may hold"
            ),
            Self::IdTooLong { .. } => write!(
                f,
                "ID length should not exceed allowed limit of {MAX_LIFECYCLE_RULE_ID_CHARS}"
            ),
            // S3's own wording for the bound, stating the member's published maximum and
            // nothing of the request: the prefix a rule stated is not in it, so every prefix
            // past the bound is refused with one sentence.
            Self::PrefixTooLong { .. } => write!(
                f,
                "The maximum size of a prefix is {MAX_LIFECYCLE_PREFIX_BYTES}"
            ),
            Self::DuplicateId { .. } => write!(
                f,
                "Rule ID must be unique. Found same ID for more than one rule"
            ),
            Self::PrefixAndFilter { rule } => write!(
                f,
                "Rule {rule}: names both Prefix and Filter; a rule identifies its objects \
                 with one or the other"
            ),
            Self::NoPrefixOrFilter { rule } => write!(
                f,
                "Rule {rule}: names neither Prefix nor Filter; Filter is required when a \
                 rule carries no Prefix"
            ),
            Self::MixedPrefixAndFilterRules { .. } => {
                f.write_str(&lifecycle_v2_only_element_message(FILTER_ELEMENT))
            }
            Self::V1RuleNamesV2Element { element, .. } => {
                f.write_str(&lifecycle_v2_only_element_message(element))
            }
            Self::AndNamesSeveralPrefixes => f.write_str(AND_SEVERAL_PREFIXES_MESSAGE),
            Self::FilterNamesSeveralPredicates { rule, named } => write!(
                f,
                "Rule {rule}: Filter names {named} of Prefix, Tag, ObjectSizeGreaterThan, \
                 ObjectSizeLessThan and And; a filter names exactly one of them, and \
                 several conditions travel inside And"
            ),
            // S3's own wording for the bound on an object-size predicate, naming the member and
            // the two ends of the range it admits and nothing of the request: the size the
            // filter stated is not in it, so every value outside the range is refused with one
            // sentence.
            Self::ObjectSizeOutsideRange { member, floor } => write!(
                f,
                "'{member}' should be between {floor} and {MAX_LIFECYCLE_OBJECT_SIZE_BYTES}."
            ),
            Self::ObjectSizeRangeEmpty => f.write_str(INVERTED_OBJECT_SIZE_RANGE_MESSAGE),
            Self::NoAction { .. } => write!(
                f,
                "At least one action needs to be specified in a rule"
            ),
            // The code's own FIXED published text: an `Expiration` that states none of the
            // three forms the container publishes is a document the published schema does not
            // validate, and that schema is the same for every document, so this variant's
            // sentence is never read (see [`LifecycleConfigurationRejection::message`]) and
            // states the rule only.
            Self::ExpirationWithoutPredicate { rule } => write!(
                f,
                "Rule {rule}: Expiration names none of Days, Date and \
                 ExpiredObjectDeleteMarker; an expiration names exactly one of them"
            ),
            Self::SeveralExpirationPredicates { rule, named } => write!(
                f,
                "Rule {rule}: Expiration names {named} of Days, Date and \
                 ExpiredObjectDeleteMarker; an expiration names exactly one of them"
            ),
            Self::NonPositiveDays { member, action, .. } => write!(
                f,
                "'{member}' for {action} action must be a positive integer"
            ),
            // S3's own wording for the floor a transition's day count has — "the value can be
            // `0` or any positive integer" (`Transition$Days`) — which it states as the value
            // being nonnegative rather than as the two cases it admits.
            Self::NegativeDays { member, action, .. } => write!(
                f,
                "'{member}' in {action} action must be nonnegative"
            ),
            Self::DateNotMidnight { .. } => write!(f, "'Date' must be at midnight GMT"),
            // S3's own wording for a rule written against two clocks, which names the ACTIONS
            // that disagree and the set of objects the rule applies to and nothing else: a day
            // count is measured from each object's own creation and a date is the same instant
            // for every object, so the two cannot be read on one scale.
            Self::MixedDateAndDays { actions, filter } => write!(
                f,
                "Found mixed 'Date' and 'Days' based {actions} in lifecycle rule for {filter}"
            ),
            Self::TransitionWithoutStorageClass { rule, member } => write!(
                f,
                "Rule {rule}: {member} names no StorageClass, so nothing says which \
                 storage class the object transitions to"
            ),
            Self::ActionWithoutWhen { rule, member } => write!(
                f,
                "Rule {rule}: {member} says when it is due with neither a day count nor a \
                 date"
            ),
            // S3's own wording for two transitions of one rule that name one class: the
            // member they have to differ in, the action carrying them and the set of objects
            // the rule applies to are its only variable parts — the class named twice is not
            // in it, so every rule that repeats one is refused with one sentence.
            Self::DuplicateTransitionStorageClass { action, filter } => write!(
                f,
                "'{STORAGE_CLASS_ARGUMENT}' must be different for '{action}' actions in same \
                 '{RULE_ELEMENT}' with {filter}"
            ),
            Self::TransitionToWarmerClass(fault) => {
                let TransitionChainFault {
                    action: (action, days),
                    filter,
                    colder,
                    warmer,
                    ..
                } = fault.as_ref();
                write!(
                    f,
                    "'{days}' in the '{action}' action for StorageClass '{colder}' for \
                     {filter} must be greater than '{days}' in the '{action}' action for \
                     StorageClass '{warmer}' for {filter}"
                )
            }
            // The fixed text is S3's own wording for this refusal, down to the second
            // clause naming the EARLIER transition by the rule's filter alone — it repeats
            // neither the day member nor the "for filter" clause after it — and the only
            // parts taken from the request are the two storage classes and the filter.
            Self::TransitionBeforeMinimumDuration(fault) => {
                let TransitionSpacingFault {
                    action: (action, days),
                    filter,
                    earlier,
                    later,
                    minimum,
                    ..
                } = fault.as_ref();
                write!(
                    f,
                    "'{days}' in the '{action}' action for StorageClass '{later}' for {filter} \
                     must be {minimum} days more than '{filter}' in the \
                     '{action}' action for StorageClass '{earlier}'"
                )
            }
            Self::NewerNoncurrentVersionsOutsideRange { action, .. } => write!(
                f,
                "'{NEWER_NONCURRENT_VERSIONS_ARGUMENT}' for {action} action must be a positive \
                 integer and not exceed {MAX_NEWER_NONCURRENT_VERSIONS}"
            ),
            // The code's own FIXED published text: an `And` of fewer than two predicates is
            // a document the published schema does not validate, and the schema is the same
            // for every document, so this variant's sentence is never read (see
            // [`LifecycleConfigurationRejection::message`]) and states the rule only.
            Self::AndWithTooFewPredicates { rule, named } => write!(
                f,
                "Rule {rule}: Filter And names {named} predicates, fewer than the \
                 {MIN_LIFECYCLE_AND_PREDICATES} a logical AND applies to"
            ),
            Self::DuplicateTagKey { .. } => {
                write!(f, "Duplicate Tag Keys are not allowed.")
            }
            Self::TagKeyOutsideBounds { .. } => write!(f, "{}", tag_key_bounds_message()),
            Self::TagValueTooLong { .. } => write!(
                f,
                "A Tag's Value must be a length between 0 and {MAX_TAG_VALUE_CHARS}."
            ),
            Self::UnscopableAction {
                action, predicate, ..
            } => write!(f, "{action} cannot be specified with {predicate}."),
            // The same sentence for either clock the rule is written against, with the member
            // it states both due times in and the comparison that member is read under
            // ([`later_than_comparative`]) as its variable parts beside the rule's scope.
            Self::ExpirationNotAfterTransition { member, filter, .. } => write!(
                f,
                "'{member}' in the Expiration action for {filter} must be {} \
                 '{member}' in the Transition action",
                later_than_comparative(member)
            ),
        }
    }
}

impl std::error::Error for LifecycleConfigurationRejection {}

/// Whether `rules` may be stored as a bucket's lifecycle configuration, reporting the first
/// published rule they break.
///
/// Checked BEFORE anything is written, so a refused put leaves the bucket's current
/// lifecycle configuration exactly as it was — the order every other bucket subresource put
/// keeps. The counts are judged before the per-rule values, so a configuration past the
/// published rule ceiling is refused for that rather than for whichever rule happens to
/// come first.
pub fn validate_lifecycle_configuration(
    rules: &[crate::ops::types::LifecycleRule],
) -> Result<(), LifecycleConfigurationRejection> {
    use LifecycleConfigurationRejection as Rejection;

    if rules.is_empty() {
        return Err(Rejection::NoRules);
    }
    if rules.len() > MAX_LIFECYCLE_RULES {
        return Err(Rejection::TooManyRules { count: rules.len() });
    }

    let mut ids: BTreeSet<&str> = BTreeSet::new();
    let mut prefix_rule: Option<usize> = None;
    let mut filter_rule: Option<usize> = None;

    for (index, rule) in rules.iter().enumerate() {
        // Counted from 1, the way the document orders the rules, so a message names the
        // rule a caller can find in what it sent.
        let position = index + 1;

        if let Some(id) = rule.id.as_deref() {
            let length = id.chars().count();
            if length > MAX_LIFECYCLE_RULE_ID_CHARS {
                return Err(Rejection::IdTooLong {
                    rule: position,
                    length,
                    id: id.to_string(),
                });
            }
            if !ids.insert(id) {
                return Err(Rejection::DuplicateId {
                    rule: position,
                    id: id.to_string(),
                });
            }
        }

        match (rule.prefix.is_some(), rule.filter.is_some()) {
            (true, true) => return Err(Rejection::PrefixAndFilter { rule: position }),
            (false, false) => return Err(Rejection::NoPrefixOrFilter { rule: position }),
            (true, false) => prefix_rule = prefix_rule.or(Some(position)),
            (false, true) => filter_rule = filter_rule.or(Some(position)),
        }
        if let (Some(prefix_rule), Some(filter_rule)) = (prefix_rule, filter_rule) {
            return Err(Rejection::MixedPrefixAndFilterRules {
                prefix_rule,
                filter_rule,
            });
        }

        // Every prefix the rule states, judged against the published bound on a key prefix.
        validate_lifecycle_prefixes(position, rule)?;
        // A rule written in the LEGACY form cannot name a member the current version of the
        // API introduced: a `Filter` is refused beside the legacy `Prefix` above, and
        // `NewerNoncurrentVersions` is the other such member ([`LIFECYCLE_V2_ONLY_ELEMENTS`]).
        if rule.prefix.is_some() && names_newer_noncurrent_versions(rule) {
            return Err(Rejection::V1RuleNamesV2Element {
                rule: position,
                element: NEWER_NONCURRENT_VERSIONS_ARGUMENT,
            });
        }

        if let Some(filter) = &rule.filter {
            validate_lifecycle_filter(position, filter)?;
        }
        validate_lifecycle_actions(position, rule)?;
    }

    Ok(())
}

/// Every key prefix one rule states — the legacy `Prefix`, the `Prefix` of its `Filter` and
/// the `Prefix` inside that filter's `And` — judged against [`MAX_LIFECYCLE_PREFIX_BYTES`].
///
/// One reading for all three, because they state the same thing: the keys the rule applies to.
/// See [`validate_lifecycle_configuration`].
pub(super) fn validate_lifecycle_prefixes(
    position: usize,
    rule: &crate::ops::types::LifecycleRule,
) -> Result<(), LifecycleConfigurationRejection> {
    let filter = rule.filter.as_ref();
    let and = filter.and_then(|filter| filter.and.as_ref());
    let stated = [
        rule.prefix.as_deref(),
        filter.and_then(|filter| filter.prefix.as_deref()),
        and.and_then(|and| and.prefix.as_deref()),
    ];
    for prefix in stated.into_iter().flatten() {
        // BYTES, the unit the published bound on a key is stated in — a prefix of multi-byte
        // characters reaches it with fewer characters than bytes.
        if prefix.len() > MAX_LIFECYCLE_PREFIX_BYTES {
            return Err(LifecycleConfigurationRejection::PrefixTooLong {
                rule: position,
                bytes: prefix.len(),
            });
        }
    }
    Ok(())
}

/// Whether `rule` states `NewerNoncurrentVersions`, in either of the two noncurrent-version
/// actions that carry the member.
pub(super) fn names_newer_noncurrent_versions(rule: &crate::ops::types::LifecycleRule) -> bool {
    let expiration = rule
        .noncurrent_version_expiration
        .as_ref()
        .is_some_and(|expiration| expiration.newer_noncurrent_versions.is_some());
    let transition = rule
        .noncurrent_version_transitions
        .iter()
        .flatten()
        .any(|transition| transition.newer_noncurrent_versions.is_some());
    expiration || transition
}

/// Whether one rule's `Filter` names a set of objects, reporting the first published rule it
/// breaks. See [`validate_lifecycle_configuration`].
pub(super) fn validate_lifecycle_filter(
    position: usize,
    filter: &crate::ops::types::LifecycleRuleFilter,
) -> Result<(), LifecycleConfigurationRejection> {
    use LifecycleConfigurationRejection as Rejection;

    // A filter is a CHOICE of one predicate, read through the crate's one reading of that
    // rule ([`super::filter_names_several_predicates`]). An EMPTY filter is not a refusal:
    // "If the Filter element is left empty, the Lifecycle Rule applies to all objects in the
    // bucket" (`LifecycleRuleFilter`'s own documentation).
    if let Some(named) = filter_names_several_predicates(&[
        filter.prefix.is_some(),
        filter.tag.is_some(),
        filter.object_size_greater_than.is_some(),
        filter.object_size_less_than.is_some(),
        filter.and.is_some(),
    ]) {
        return Err(Rejection::FilterNamesSeveralPredicates {
            rule: position,
            named,
        });
    }

    // The conjunction "is used in a Lifecycle Rule Filter to apply a logical AND to two or
    // more predicates" (`LifecycleRuleAndOperator`): a prefix, each tag and each object-size
    // bound are one predicate each, so an `And` carrying fewer than
    // [`MIN_LIFECYCLE_AND_PREDICATES`] is a conjunction of one thing, which is not one.
    if let Some(and) = &filter.and {
        let predicates = usize::from(and.prefix.is_some())
            + and.tags.as_ref().map_or(0, Vec::len)
            + usize::from(and.object_size_greater_than.is_some())
            + usize::from(and.object_size_less_than.is_some());
        if predicates < MIN_LIFECYCLE_AND_PREDICATES {
            return Err(Rejection::AndWithTooFewPredicates {
                rule: position,
                named: predicates,
            });
        }
    }

    // Every tag predicate the filter names, wherever it names it: the filter's own `Tag` and
    // each tag inside its `And` are the same predicate — "a tag key and value" an object
    // must carry — so neither may be judged a way of its own.
    let tags: Vec<crate::ops::types::Tag> = lifecycle_filter_tags(filter).cloned().collect();
    for tag in &tags {
        // The published bounds every tag of this service is judged by
        // ([`MAX_TAG_KEY_CHARS`] and [`MAX_TAG_VALUE_CHARS`]), counted in the units the
        // service counts tag text in ([`super::tag_text_length`]), so a predicate cannot
        // name a tag no object could carry. The key's floor is one character — `Tag$Key`
        // targets `ObjectKey`, `length {min 1}` — and the value's is none.
        let key_chars = super::tag_text_length(&tag.key);
        if key_chars == 0 || key_chars > MAX_TAG_KEY_CHARS {
            return Err(Rejection::TagKeyOutsideBounds {
                rule: position,
                chars: key_chars,
            });
        }
        let value_chars = super::tag_text_length(&tag.value);
        if value_chars > MAX_TAG_VALUE_CHARS {
            return Err(Rejection::TagValueTooLong {
                rule: position,
                chars: value_chars,
            });
        }
    }
    // Read through the crate's one reading of the tag-predicate uniqueness rule, which the
    // S3 Intelligent-Tiering filter is judged by too.
    if let Some(repeated) = first_repeated_tag_key(&tags) {
        return Err(Rejection::DuplicateTagKey {
            rule: position,
            key: repeated.to_string(),
        });
    }

    validate_lifecycle_object_sizes(
        position,
        filter.object_size_greater_than,
        filter.object_size_less_than,
    )?;
    if let Some(and) = &filter.and {
        validate_lifecycle_object_sizes(
            position,
            and.object_size_greater_than,
            and.object_size_less_than,
        )?;
    }

    Ok(())
}

/// Whether a filter's object-size bounds describe a size some object can have.
pub(super) fn validate_lifecycle_object_sizes(
    position: usize,
    greater_than: Option<i64>,
    less_than: Option<i64>,
) -> Result<(), LifecycleConfigurationRejection> {
    use LifecycleConfigurationRejection as Rejection;

    // The rule index is no part of either refusal below; it is taken so every per-rule
    // validator of this module is called the same way.
    let _ = position;
    for (member, bytes) in [
        (OBJECT_SIZE_GREATER_THAN_MEMBER, greater_than),
        (OBJECT_SIZE_LESS_THAN_MEMBER, less_than),
    ] {
        if let Some(bytes) = bytes {
            let floor = lifecycle_object_size_floor(member);
            // A bound NO object size can satisfy is what is refused: a minimum at or past the
            // largest object S3 holds selects no object, and so does a maximum of nothing. An
            // upper bound PAST that largest object selects every object, which is a predicate
            // S3 carries out, so it is stored — the sentence states the published range of an
            // object's size either way.
            let outside = bytes < floor
                || (member == OBJECT_SIZE_GREATER_THAN_MEMBER
                    && bytes > MAX_LIFECYCLE_OBJECT_SIZE_BYTES);
            if outside {
                return Err(Rejection::ObjectSizeOutsideRange { member, floor });
            }
        }
    }
    if let (Some(greater_than), Some(less_than)) = (greater_than, less_than) {
        if greater_than >= less_than {
            return Err(Rejection::ObjectSizeRangeEmpty);
        }
    }

    Ok(())
}

/// Whether one rule's ACTIONS are a set of things S3 can do to the objects the rule
/// identifies, reporting the first published rule they break.
///
/// A rule's actions are judged together rather than one at a time, because three of the
/// published rules are about the whole set: a rule carries at least one action, measures
/// every one of them from a date or from a day count but not from both, and moves an object
/// through the storage classes in one direction only. See
/// [`validate_lifecycle_configuration`].
pub(super) fn validate_lifecycle_actions(
    position: usize,
    rule: &crate::ops::types::LifecycleRule,
) -> Result<(), LifecycleConfigurationRejection> {
    use LifecycleConfigurationRejection as Rejection;

    let mut actions = 0usize;
    let mut days_based = false;
    let mut date_based = false;
    // How S3 describes the set of objects this rule applies to, which is what every refusal
    // about the rule as a WHOLE names it by ([`lifecycle_rule_scope`]).
    let filter = lifecycle_rule_scope(rule);
    // The day the rule's expiration is due on, on whichever of the two scales the rule is
    // written against — the same scale the transitions below are collected on, since a rule
    // mixing the two is refused — with the MEMBER it was stated in and the value that member
    // carried, which is what a refusal comparing it with a transition names.
    let mut expiration_due: Option<(i64, &'static str, String)> = None;

    if let Some(expiration) = &rule.expiration {
        let named = [
            expiration.days.is_some(),
            expiration.date.is_some(),
            expiration.expired_object_delete_marker.is_some(),
        ]
        .into_iter()
        .filter(|named| *named)
        .count();
        if named > 1 {
            return Err(Rejection::SeveralExpirationPredicates {
                rule: position,
                named,
            });
        }
        // An `Expiration` is "the expiration ... in the form of date, days and, whether the
        // object has a delete marker" (`LifecycleRule$Expiration`): a container that states
        // none of the three states no expiration at all, which is a document the published
        // schema does not validate rather than a rule carrying no action.
        if named == 0 {
            return Err(Rejection::ExpirationWithoutPredicate { rule: position });
        }
        actions += named;

        if let Some(days) = expiration.days {
            if days <= 0 {
                return Err(Rejection::NonPositiveDays {
                    member: "Days",
                    action: "Expiration",
                    value: i64::from(days),
                });
            }
            days_based = true;
            expiration_due = Some((i64::from(days), DAYS_ARGUMENT, days.to_string()));
        }
        if let Some(date) = &expiration.date {
            if !is_utc_midnight(date) {
                return Err(Rejection::DateNotMidnight {
                    rule: position,
                    member: "Expiration.Date",
                    value: refused_timestamp_text(date),
                });
            }
            date_based = true;
            expiration_due = Some((
                date.secs() / SECONDS_PER_DAY,
                DATE_ARGUMENT,
                refused_epoch_millis_text(date),
            ));
        }
    }

    // Each transition as (the day it is due, the class it moves the object to), kept in TWO
    // lists: a days-based transition counts from each object's creation and a date-based one
    // from the epoch, so the two are on different scales and only transitions on the SAME
    // scale describe a sequence the object moves through. A rule whose transitions state both
    // scales is refused below, once each scale's own chain has been read.
    let mut by_days: Vec<DocumentedTransition<'_>> = Vec::new();
    let mut by_date: Vec<DocumentedTransition<'_>> = Vec::new();
    // Which clock the TRANSITIONS themselves are written against, tracked apart from the
    // rule's: S3 words a rule whose transitions disagree with each other and one whose
    // expiration disagrees with its transitions as two sentences, each naming the actions that
    // disagree ([`MIXED_TRANSITION_ACTIONS`],
    // [`MIXED_EXPIRATION_AND_TRANSITION_ACTIONS`]).
    let mut transition_days_based = false;
    let mut transition_date_based = false;
    for transition in rule.transitions.iter().flatten() {
        actions += 1;
        let Some(storage_class) = transition.storage_class.as_deref() else {
            return Err(Rejection::TransitionWithoutStorageClass {
                rule: position,
                member: "Transition",
            });
        };
        match (transition.days, &transition.date) {
            // A `Transition` states WHEN it is due as a date or as a day count, never as both:
            // the two members are alternatives, the way an `Expiration`'s three forms are
            // ([`Rejection::SeveralExpirationPredicates`]), so an action naming both is a
            // document the published schema does not validate rather than a rule written
            // against two clocks. A rule whose SEVERAL actions disagree is the other thing,
            // and is refused below as the actions that disagree.
            (Some(_), Some(_)) => return Err(Rejection::MalformedDocument),
            (None, None) => {
                return Err(Rejection::ActionWithoutWhen {
                    rule: position,
                    member: "Transition",
                })
            }
            (Some(days), None) => {
                if days < 0 {
                    return Err(Rejection::NegativeDays {
                        member: "Days",
                        action: "Transition",
                        value: i64::from(days),
                    });
                }
                // No FLOOR is checked here. A transition's `Days` "can be 0 or any
                // positive integer" (`Transition$Days`), and the 30-day minimum storage
                // duration of the infrequent-access classes is what an object already IN
                // one of them is charged for, not a bound on when a rule may move an object
                // into it — so a transition to `STANDARD_IA` one day after creation is a
                // configuration S3 stores. The duration is still what separates one
                // transition from the NEXT ([`validate_transition_order`]).
                days_based = true;
                transition_days_based = true;
                by_days.push(DocumentedTransition {
                    due_day: i64::from(days),
                    storage_class,
                    value: days.to_string(),
                });
            }
            (None, Some(date)) => {
                if !is_utc_midnight(date) {
                    return Err(Rejection::DateNotMidnight {
                        rule: position,
                        member: "Transition.Date",
                        value: refused_timestamp_text(date),
                    });
                }
                date_based = true;
                transition_date_based = true;
                by_date.push(DocumentedTransition {
                    due_day: date.secs() / SECONDS_PER_DAY,
                    storage_class,
                    value: refused_epoch_millis_text(date),
                });
            }
        }
    }

    // The CHAIN each scale's transitions describe, read before the rule's clocks are compared:
    // every transition in one list is measured from the same instant, so the sequence it
    // describes is answerable whatever the other list holds — and S3 answers the chain first,
    // since the day counts the caller has to reorder are the ones the transitions state.
    validate_transition_order(TRANSITION_ACTION, &filter, by_days.clone())?;
    validate_transition_order(DATE_TRANSITION_ACTION, &filter, by_date.clone())?;

    // And then the TRANSITIONS as a set: one rule's transitions are written against ONE clock,
    // because a day count is measured from each object's own creation and a date is the same
    // instant for every object — so a rule whose transitions state both describes no one
    // sequence, which S3 reports as the actions that disagree, naming the set of objects the
    // rule applies to.
    if transition_days_based && transition_date_based {
        return Err(Rejection::MixedDateAndDays {
            actions: MIXED_TRANSITION_ACTIONS,
            filter,
        });
    }
    // Past that point exactly one of the two lists holds anything, so this is the rule's
    // transitions on the one scale it is written against.
    let transitions: Vec<DocumentedTransition<'_>> = by_days.into_iter().chain(by_date).collect();

    if let Some(expiration) = &rule.noncurrent_version_expiration {
        let mut named = 0usize;
        if let Some(days) = expiration.noncurrent_days {
            if days <= 0 {
                return Err(Rejection::NonPositiveDays {
                    member: NONCURRENT_VERSION_EXPIRATION_ACTION.1,
                    action: NONCURRENT_VERSION_EXPIRATION_ACTION.0,
                    value: i64::from(days),
                });
            }
            named += 1;
        }
        if let Some(count) = expiration.newer_noncurrent_versions {
            // ONE range for the member, stated as S3 states it: "you can specify up to 100
            // noncurrent versions to retain" and at least one, so a count at either end of
            // the range is refused by the same sentence naming the action that carried it.
            if !(1..=MAX_NEWER_NONCURRENT_VERSIONS).contains(&count) {
                return Err(Rejection::NewerNoncurrentVersionsOutsideRange {
                    action: NONCURRENT_VERSION_EXPIRATION_ACTION.0,
                    count,
                });
            }
            named += 1;
        }
        actions += named;
    }

    // The noncurrent transitions are measured in days a version has been noncurrent, which
    // is a scale of its own rather than the rule's date-or-days one, so they are ordered
    // against each other and nothing else.
    let mut noncurrent_transitions: Vec<DocumentedTransition<'_>> = Vec::new();
    for transition in rule.noncurrent_version_transitions.iter().flatten() {
        actions += 1;
        let Some(storage_class) = transition.storage_class.as_deref() else {
            return Err(Rejection::TransitionWithoutStorageClass {
                rule: position,
                member: NONCURRENT_VERSION_TRANSITION_ACTION.0,
            });
        };
        let Some(days) = transition.noncurrent_days else {
            return Err(Rejection::ActionWithoutWhen {
                rule: position,
                member: NONCURRENT_VERSION_TRANSITION_ACTION.0,
            });
        };
        // NO FLOOR of one day here, unlike the noncurrent EXPIRATION above: that member's own
        // documentation states one ("the value must be a non-zero positive integer",
        // `NoncurrentVersionExpiration$NoncurrentDays`) and this one's does not
        // (`NoncurrentVersionTransition$NoncurrentDays` states only what the count measures),
        // so a transition of a version that became noncurrent today is a configuration S3
        // stores. A count below zero is no number of days at all.
        if days < 0 {
            return Err(Rejection::NegativeDays {
                member: NONCURRENT_VERSION_TRANSITION_ACTION.1,
                action: NONCURRENT_VERSION_TRANSITION_ACTION.0,
                value: i64::from(days),
            });
        }
        if let Some(count) = transition.newer_noncurrent_versions {
            if !(1..=MAX_NEWER_NONCURRENT_VERSIONS).contains(&count) {
                return Err(Rejection::NewerNoncurrentVersionsOutsideRange {
                    action: NONCURRENT_VERSION_TRANSITION_ACTION.0,
                    count,
                });
            }
        }
        noncurrent_transitions.push(DocumentedTransition {
            due_day: i64::from(days),
            storage_class,
            value: days.to_string(),
        });
    }

    if let Some(abort) = &rule.abort_incomplete_multipart_upload {
        let Some(days) = abort.days_after_initiation else {
            return Err(Rejection::ActionWithoutWhen {
                rule: position,
                member: ABORT_INCOMPLETE_MULTIPART_UPLOAD_ACTION,
            });
        };
        if days <= 0 {
            return Err(Rejection::NonPositiveDays {
                member: "DaysAfterInitiation",
                action: ABORT_INCOMPLETE_MULTIPART_UPLOAD_ACTION,
                value: i64::from(days),
            });
        }
        actions += 1;
    }

    if actions == 0 {
        return Err(Rejection::NoAction { rule: position });
    }

    // The NONCURRENT chain, measured in days a version has been noncurrent, which is a scale of
    // its own: it is ordered against itself and nothing else.
    validate_transition_order(
        NONCURRENT_VERSION_TRANSITION_ACTION,
        &filter,
        noncurrent_transitions,
    )?;

    // And then the rule as a WHOLE: its expiration and its transitions are measured from one
    // clock too, for the reason the transitions are — so a rule whose expiration states a date
    // beside transitions stating day counts, or the other way round, is refused as the actions
    // that disagree.
    if days_based && date_based {
        return Err(Rejection::MixedDateAndDays {
            actions: MIXED_EXPIRATION_AND_TRANSITION_ACTIONS,
            filter,
        });
    }

    // Two actions act on something a filter PREDICATE cannot describe: an incomplete
    // multipart upload carries no object tags yet and has no object size until it completes,
    // and a delete marker carries neither — it is a placeholder for a versioned object, with
    // no tag set and no content. A rule whose filter names a tag or an object-size bound
    // therefore cannot carry either action: it could never be scoped the way the filter asks,
    // and the refusal names the PREDICATE the filter stated.
    //
    // Judged AFTER the rule's actions have been read, because this is about the action
    // standing beside the FILTER while those are about the actions themselves: a rule whose
    // actions do not describe one sequence at all is refused for that first, and only a rule
    // whose actions S3 could carry out is then asked whether its filter can scope them.
    let scoped_by = |predicate: &'static str| -> bool {
        rule.filter.as_ref().is_some_and(|filter| {
            let and = filter.and.as_ref();
            match predicate {
                TAG_PREDICATE => lifecycle_filter_tags(filter).next().is_some(),
                OBJECT_SIZE_PREDICATE => {
                    filter.object_size_greater_than.is_some()
                        || filter.object_size_less_than.is_some()
                        || and.is_some_and(|and| {
                            and.object_size_greater_than.is_some()
                                || and.object_size_less_than.is_some()
                        })
                }
                // A predicate nothing above reads is one no filter of this family states, so
                // no filter names it: a predicate added beside the two cannot be read as the
                // other one.
                _ => false,
            }
        })
    };
    // An action a rule STATES, whatever the state it states: the delete-marker action is named
    // by the element being there — "cannot be specified with" is about the rule specifying it —
    // so a rule carrying the element beside a predicate neither value of it could be scoped by
    // is refused for naming it at all.
    let unscopable = |action: &str| match action {
        ABORT_INCOMPLETE_MULTIPART_UPLOAD_ACTION => rule.abort_incomplete_multipart_upload.is_some(),
        EXPIRED_OBJECT_DELETE_MARKER_ACTION => rule
            .expiration
            .as_ref()
            .is_some_and(|expiration| expiration.expired_object_delete_marker.is_some()),
        // Likewise: an action this reading does not know is one no rule states here, so a row
        // added to [`UNSCOPABLE_LIFECYCLE_ACTIONS`] cannot be read as another action's member.
        _ => false,
    };
    for action in UNSCOPABLE_LIFECYCLE_ACTIONS {
        if !unscopable(action) {
            continue;
        }
        for predicate in [TAG_PREDICATE, OBJECT_SIZE_PREDICATE] {
            if scoped_by(predicate) {
                return Err(Rejection::UnscopableAction {
                    rule: position,
                    action,
                    predicate,
                });
            }
        }
    }

    // A transition MOVES the object and an expiration REMOVES it, so an expiration due on or
    // before the last transition would take the object away before that transition could
    // ever run: the expiration has to fall strictly after every transition of the same rule.
    // Both are on the one scale the rule is written against, the mixed case having been
    // refused above.
    if let (Some((expiration, member, value)), Some(transition)) = (
        expiration_due,
        transitions.iter().map(|transition| transition.due_day).max(),
    ) {
        if expiration <= transition {
            return Err(Rejection::ExpirationNotAfterTransition {
                member,
                filter: filter.clone(),
                value,
            });
        }
    }

    Ok(())
}

/// The fewest predicates a lifecycle filter's `And` may carry: the operator "is used in a
/// Lifecycle Rule Filter to apply a logical AND to two or more predicates"
/// (`LifecycleRuleAndOperator`'s own documentation).
pub const MIN_LIFECYCLE_AND_PREDICATES: usize = 2;

/// Every TAG predicate `filter` names, wherever it names it: the filter's own `Tag` and each
/// tag inside its `And`.
///
/// One reading for both, because they are the same predicate — a tag key and value an object
/// must carry — so a filter cannot be judged one way at the top level and another inside a
/// conjunction.
pub(super) fn lifecycle_filter_tags(
    filter: &crate::ops::types::LifecycleRuleFilter,
) -> impl Iterator<Item = &crate::ops::types::Tag> {
    filter.tag.as_ref().into_iter().chain(
        filter
            .and
            .as_ref()
            .and_then(|and| and.tags.as_ref())
            .into_iter()
            .flatten(),
    )
}

/// How S3 describes the set of objects one lifecycle rule applies to, which is what its
/// refusals name the rule by — the WHOLE clause, because which word opens it depends on which
/// schema the rule is written in.
///
/// Recorded behavior: a rule carrying a `Filter` is described as
/// `filter '(<predicates>)'` and one written in the earlier schema — the bare
/// `LifecycleRule$Prefix`, "an object key name prefix that identifies one or more objects to
/// which the rule applies", which is "no longer used; use Filter instead" — as
/// `prefix '<prefix>'`. A rule scopes itself one way or the other and a rule naming both is
/// refused, so the clause names one of them.
///
/// Inside a filter the predicates are its own: a prefix as `prefix=<prefix>`, a tag as
/// `tag: key=<key>, value=<value>`, a size bound as `objectsizegreaterthan=<bytes>` — the
/// member spelled in lower case — and several of them joined by
/// [`LIFECYCLE_SCOPE_CONJUNCTION`], which is what a filter's `And` states about them ("apply a
/// logical AND to two or more predicates", `LifecycleRuleAndOperator`). A filter that names
/// none applies to every object in the bucket (`LifecycleRuleFilter`) and is described as the
/// empty conjunction it is.
///
/// Each predicate is read wherever the filter states it — its own members or the members inside
/// its `And` — because a predicate states the same thing about the set of objects in either
/// place.
pub(super) fn lifecycle_rule_scope(rule: &crate::ops::types::LifecycleRule) -> String {
    let Some(filter) = rule.filter.as_ref() else {
        // The earlier schema: the rule is scoped by its own `Prefix` and the clause names
        // that prefix. A rule that states neither is refused before any sentence describes it
        // ([`LifecycleConfigurationRejection::NoPrefixOrFilter`]), so the empty prefix here is
        // the one such a rule stated empty.
        return format!("prefix '{}'", rule.prefix.as_deref().unwrap_or_default());
    };
    let and = filter.and.as_ref();
    let prefix = filter
        .prefix
        .as_deref()
        .or_else(|| and.and_then(|and| and.prefix.as_deref()));
    // A filter that states no prefix at all describes no prefix predicate, so the description
    // names none; one that states the element and leaves it EMPTY states a prefix every key
    // matches, which the description names as the empty value it is.
    let mut predicates: Vec<String> = prefix
        .map(|prefix| format!("prefix={prefix}"))
        .into_iter()
        .collect();
    // Every tag the filter names, wherever it names it, through the one reading of that
    // ([`lifecycle_filter_tags`]).
    for tag in lifecycle_filter_tags(filter) {
        predicates.push(format!("tag: key={}, value={}", tag.key, tag.value));
    }
    // And the two SIZE bounds, each named by its own member in lower case
    // ([`OBJECT_SIZE_GREATER_THAN_PREDICATE`] and [`OBJECT_SIZE_LESS_THAN_PREDICATE`]).
    for (member, bytes) in [
        (
            OBJECT_SIZE_GREATER_THAN_PREDICATE,
            filter
                .object_size_greater_than
                .or_else(|| and.and_then(|and| and.object_size_greater_than)),
        ),
        (
            OBJECT_SIZE_LESS_THAN_PREDICATE,
            filter
                .object_size_less_than
                .or_else(|| and.and_then(|and| and.object_size_less_than)),
        ),
    ] {
        if let Some(bytes) = bytes {
            predicates.push(format!("{member}={bytes}"));
        }
    }
    format!("filter '({})'", predicates.join(LIFECYCLE_SCOPE_CONJUNCTION))
}

/// What joins the predicates of a rule that filters on several things at once: the word a
/// conjunction is written with, which is what a filter's `And` states about them — "apply a
/// logical AND to two or more predicates" (`LifecycleRuleAndOperator`).
const LIFECYCLE_SCOPE_CONJUNCTION: &str = " and ";

/// How a filter's lower bound on an object's size is named where a refusal describes the set of
/// objects a rule applies to: the member as the API publishes it
/// (`LifecycleRuleFilter$ObjectSizeGreaterThan`) in lower case, which is the spelling recorded
/// behaviour writes it in.
const OBJECT_SIZE_GREATER_THAN_PREDICATE: &str = "objectsizegreaterthan";

/// The same for its upper bound (`LifecycleRuleFilter$ObjectSizeLessThan`).
const OBJECT_SIZE_LESS_THAN_PREDICATE: &str = "objectsizelessthan";

/// One transition of a rule as the DOCUMENT stated it, on the scale its own action measures.
#[derive(Clone)]
pub(super) struct DocumentedTransition<'a> {
    /// The day it is due on: days after the object was created, days after the version became
    /// noncurrent, or — for a transition stated as a date — days since the epoch.
    pub due_day: i64,
    /// The class it moves the object to.
    pub storage_class: &'a str,
    /// The value its own due-time member carried, as a refusal echoes that member's value
    /// (the day count as sent, or a date as [`refused_epoch_millis_text`] renders one).
    pub value: String,
}

/// Whether `transitions` move an object through the storage classes in the one direction S3
/// supports, holding it in each class for that class's minimum storage duration first.
///
/// Two transitions due on the SAME day are the same fault read at zero distance: an object
/// cannot be in two classes at once, so the colder of the two has to be due later.
///
/// See [`TRANSITION_STORAGE_CLASS_CHAIN`] for both published rules.
pub(super) fn validate_transition_order(
    action: (&'static str, &'static str),
    filter: &str,
    mut transitions: Vec<DocumentedTransition<'_>>,
) -> Result<(), LifecycleConfigurationRejection> {
    use LifecycleConfigurationRejection as Rejection;

    // Whether these transitions state WHEN they are due as calendar dates rather than as day
    // counts, which is what the action's own due-time member says ([`DATE_TRANSITION_ACTION`]).
    let states_dates = action.1 == DATE_ARGUMENT;

    // Due order, not document order: the rule is about the sequence the object actually
    // moves through, and a configuration may list its transitions in any order.
    transitions.sort_by_key(|transition| transition.due_day);
    for pair in transitions.windows(2) {
        // Destructured rather than indexed, so nothing here can be out of bounds.
        let [earlier, later] = pair else {
            continue;
        };
        // The value the refusal echoes: the one stated by the LATER of the two in due order,
        // which is the value each sentence states SECOND — a chain running the wrong way names
        // the colder transition's class first and says its own due time has to be greater than
        // the later one's, and a chain that moves the object on too soon names the later
        // transition first and the earlier one's class second.
        let echoed = later.value.clone();
        if earlier.storage_class == later.storage_class {
            return Err(Rejection::DuplicateTransitionStorageClass {
                action: action.0,
                filter: filter.to_string(),
            });
        }
        // An unranked class is one `TransitionStorageClass` does not name, which the
        // boundary validator refuses before any of this runs; nothing is claimed about its
        // place in the chain here.
        let (Some(earlier_rank), Some(later_rank)) = (
            transition_storage_class_rank(earlier.storage_class),
            transition_storage_class_rank(later.storage_class),
        ) else {
            continue;
        };
        // Two transitions due on the SAME day ask for the object to be in two classes at once,
        // which is the chain running the wrong way read at zero distance: the COLDER of the two
        // is the one that has to come later. Judged before the rank comparison, because the
        // order two transitions of one day sort into says nothing about which the caller meant
        // first.
        if later.due_day == earlier.due_day {
            let (colder, warmer) = match later_rank > earlier_rank {
                true => (later.storage_class, earlier.storage_class),
                false => (earlier.storage_class, later.storage_class),
            };
            return Err(Rejection::TransitionToWarmerClass(Box::new(
                TransitionChainFault {
                    action,
                    filter: filter.to_string(),
                    colder: colder.to_string(),
                    warmer: warmer.to_string(),
                    value: echoed,
                },
            )));
        }
        if later_rank < earlier_rank {
            return Err(Rejection::TransitionToWarmerClass(Box::new(
                TransitionChainFault {
                    action,
                    filter: filter.to_string(),
                    colder: earlier.storage_class.to_string(),
                    warmer: later.storage_class.to_string(),
                    value: echoed,
                },
            )));
        }
        let minimum = minimum_storage_duration_days(earlier.storage_class).unwrap_or_default();
        let gap = later.due_day.saturating_sub(earlier.due_day);
        // The minimum storage duration separates two transitions stated as DAY COUNTS, which
        // are both measured from the same instant — the object's own creation, or the moment
        // its version became noncurrent — so the distance between them IS how long the object
        // is held in the earlier class. Two transitions stated as DATES are absolute instants
        // that say nothing about that: an object created after the earlier date enters the
        // earlier class when it is written rather than on that date, so the gap between two
        // dates is not a duration in the class, and S3 requires only that such a chain runs in
        // the one direction it supports (judged above).
        if states_dates {
            continue;
        }
        if gap < i64::from(minimum) {
            return Err(Rejection::TransitionBeforeMinimumDuration(Box::new(
                TransitionSpacingFault {
                    action,
                    filter: filter.to_string(),
                    earlier: earlier.storage_class.to_string(),
                    later: later.storage_class.to_string(),
                    minimum,
                    value: echoed,
                },
            )));
        }
    }

    Ok(())
}
