// SPDX-License-Identifier: CC0-1.0

//! Why a bucket's event notification configuration cannot be applied — the refusal class, the
//! wire code and status each one goes out with, and the sentence S3 publishes for it.
//!
//! Split out of `state.rs` so the refusal this container earns lives in one file beside the
//! document walk that reads it (`state/notification_document.rs`) rather than inside the
//! bucket store; the behaviour is unchanged.

use super::*;

/// Why a `NotificationConfiguration` cannot be applied to a bucket.
///
/// Every one of these is a request S3 refuses with HTTP 400 rather than recording, so a
/// refused put leaves the bucket's current configuration exactly as it was. WHICH code the
/// 400 carries follows from what is wrong with the container ([`Self::code`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotificationConfigurationRejection {
    /// The DOCUMENT the configuration arrived in does not validate against the schema S3
    /// publishes for it: an element the schema does not declare where it arrived, a container
    /// repeating a child it declares once, or bytes no XML reader can walk
    /// ([`notification_document_rejection`] decides it). S3 answers that the document did
    /// not validate rather than reporting whatever the configuration parsed out of it says,
    /// since a codec reads an element it does not know by IGNORING it.
    MalformedDocument,
    /// An event outside [`EVENT_VALUES`]. The sentence S3 sends for this is FIXED text, so
    /// the value is not interpolated into it: it travels in the `<ArgumentValue>` beside the
    /// pair's `Event` ([`NotificationConfigurationRejection::argument`]).
    UnsupportedEvent {
        /// The value that is not a published event, as the request spelled it.
        event: String,
    },
    /// A configuration naming no event at all: `Events` is a REQUIRED member of each
    /// configuration shape, so a configuration with an empty list asks for nothing to be
    /// published and cannot be applied.
    NoEvents {
        /// The member the configuration arrived on.
        member: &'static str,
    },
    /// A filter rule whose `Name` is not one of [`FILTER_RULE_NAME_VALUES`].
    InvalidFilterRuleName {
        /// The rule's `Name`, or the empty string when it named none.
        name: String,
    },
    /// A second rule of one KIND inside a single `Filter`: "overlapping prefixes and
    /// suffixes are not supported" (`FilterRule$Name`), so one filter carries at most one
    /// prefix rule and at most one suffix rule.
    DuplicateFilterRuleKind {
        /// The kind named twice, as the request vocabulary spells it (`prefix`/`suffix`).
        kind: &'static str,
    },
    /// Two rules of one document the KEY FILTERS leave ambiguous: both are notified of one
    /// event, their prefixes overlap, their suffixes overlap, and a key-name rule takes part in
    /// the conflict, EITHER of them restricting the keys it matches
    /// ([`either_restricts_keys`]): the key filters are what the caller has to change, which is
    /// the condition this refusal's own sentence states over two rules, and the field the
    /// refusal names
    /// ([`NotificationConfigurationRejection::argument`]).
    AmbiguousConfiguration,
    /// Two rules that share an event type and are told apart by no key-name rule at all: both
    /// are notified of one event and NEITHER of them restricts the keys it matches, so one
    /// object event
    /// would be published for both, and the conflict is in the EVENT — which is the field the
    /// refusal names and carries the shared values of. Two configurations over the whole bucket
    /// are such a pair, and so
    /// are two entries of ONE configuration's `Events` list, which stand under that
    /// configuration's single key filter and are therefore one rule written twice rather than
    /// two rules. One may name the `s3:<Type>:*` form, which "stands
    /// for every event of that type", and the other an event of that type, or both may name one
    /// value outright.
    OverlappingEventTypes {
        /// The two `Event` values the pair overlaps in, as the request spelled them: the one
        /// each configuration names that the other is notified of too, in the order the
        /// document carried the two configurations and separated by `, ` — the value the
        /// refusal's `<ArgumentValue>` carries
        /// ([`NotificationConfigurationRejection::argument`]).
        events: String,
    },
    /// Two configurations carrying the same `Id`: "An optional UNIQUE identifier for
    /// configurations in a notification configuration" (`NotificationId`).
    DuplicateConfigurationId {
        /// The id that is used twice.
        id: String,
    },
    /// A destination reference S3 cannot read as an ARN of the service that destination
    /// lives in: the member requires one, so a value that does not parse as such an ARN —
    /// a bare resource name, a truncated ARN, an ARN of another service — names no
    /// destination at all. The sentence is FIXED text and the member and the value travel
    /// in the `<ArgumentName>` / `<ArgumentValue>` pair beside it
    /// ([`NotificationConfigurationRejection::argument`]).
    InvalidDestinationArn {
        /// The member the ARN arrived on (`Topic`, `Queue` or `CloudFunction`).
        member: &'static str,
        /// The service field such an ARN has to name.
        service: &'static str,
        /// The value that is not such an ARN, as the request spelled it.
        arn: String,
    },
    /// A destination reference that IS an ARN and does not satisfy the pattern the member it
    /// arrived on publishes ([`NotificationDestination::arn_pattern`]): the refusal QUOTES
    /// that pattern, so what the caller is told to satisfy is the constraint itself.
    DestinationArnPattern {
        /// The member the ARN arrived on (`CloudFunction` is the one that publishes a
        /// pattern).
        member: &'static str,
        /// The pattern the value does not satisfy, as the member publishes it.
        pattern: &'static str,
        /// The value that does not satisfy it, as the request spelled it.
        arn: String,
    },
    /// A destination reference naming a FIFO resource: a QUEUE whose name ends in
    /// [`FIFO_QUEUE_SUFFIX`] is a first-in-first-out one, and Amazon S3 publishes event
    /// notifications to none — so the destination names a resource of a KIND S3 cannot
    /// publish to, which S3 says in a sentence of its own
    /// ([`fifo_destination_unsupported_message`]) rather than in the generic
    /// destination-validation text: the fix is to use a standard queue, which no
    /// "validation failed" sentence tells the caller. A FIFO TOPIC is refused for the ARN
    /// pattern its member publishes instead ([`fifo_capable_member`] says why).
    FifoDestination {
        /// The member the ARN arrived on (`Queue`).
        member: &'static str,
        /// Which destination kind it names, which is what the sentence states.
        destination: NotificationDestination,
        /// The FIFO resource's ARN, as the request spelled it.
        arn: String,
    },
    /// A configuration whose `Id` is longer than [`MAX_NOTIFICATION_ID_CHARS`]: that length is
    /// bounded by the published notification-configuration SCHEMA, so a document carrying a
    /// longer identifier is one that does not validate against that schema and S3 refuses it
    /// as the DOCUMENT it is — the same code, status and sentence a document S3 cannot read at
    /// all earns ([`Self::MalformedDocument`]), naming no argument, where a value the schema
    /// admits and the API cannot use is an `InvalidArgument` naming its member.
    IdTooLong {
        /// The identifier that is too long, as the request spelled it.
        id: String,
    },
    /// More configurations than [`MAX_NOTIFICATION_CONFIGURATIONS_PER_BUCKET`].
    ///
    /// Carries nothing of the request: the cap is fixed and non-adjustable, so the sentence
    /// S3 answers this with states that cap and nothing else — how many the request carried
    /// is no part of it.
    TooManyConfigurations,
}

impl std::fmt::Display for NotificationConfigurationRejection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MalformedDocument => f.write_str(MALFORMED_XML_MESSAGE),
            Self::UnsupportedEvent { .. } => f.write_str(UNSUPPORTED_EVENT_MESSAGE),
            Self::NoEvents { member } => write!(
                f,
                "A {member} configuration must specify at least one event"
            ),
            Self::InvalidFilterRuleName { .. } => f.write_str(INVALID_FILTER_RULE_NAME_MESSAGE),
            Self::DuplicateFilterRuleKind { kind, .. } => {
                write!(f, "Cannot specify more than one {kind} rule in a filter.")
            }
            Self::AmbiguousConfiguration => f.write_str(
                "Configuration is ambiguously defined. Cannot have overlapping suffixes in \
                 two rules if the prefixes are overlapping for the same event type.",
            ),
            Self::OverlappingEventTypes { .. } => f.write_str(
                "Configurations overlap. Configurations on the same bucket cannot share a \
                 common event type.",
            ),
            Self::DuplicateConfigurationId { .. } => f.write_str(DUPLICATE_CONFIGURATION_ID_MESSAGE),
            // The identifier's length is bounded by the published schema, so a document
            // carrying a longer one does not validate against it and states exactly what any
            // other such document states.
            Self::IdTooLong { .. } => f.write_str(MALFORMED_XML_MESSAGE),
            Self::InvalidDestinationArn { .. } => f.write_str(UNPARSEABLE_DESTINATION_MESSAGE),
            Self::DestinationArnPattern { pattern, .. } => {
                write!(f, "{UNSATISFIED_ARN_CONSTRAINT_MESSAGE}{pattern}")
            }
            Self::FifoDestination { destination, .. } => {
                f.write_str(fifo_destination_unsupported_message(*destination))
            }
            Self::TooManyConfigurations => write!(
                f,
                "Too many configurations submitted. The maximum number of configurations \
                 is {MAX_NOTIFICATION_CONFIGURATIONS_PER_BUCKET}"
            ),
        }
    }
}

impl NotificationConfigurationRejection {
    /// The wire error code S3 answers this refusal with.
    ///
    /// Two codes from S3's published "Error responses" list, both HTTP 400, told apart the
    /// way [`WebsiteConfigurationRejection::code`] tells them apart: a VALUE the container
    /// carries that the member it arrived on cannot accept — an unpublished event, a filter
    /// rule name that is no `FilterRuleName`, a destination reference that is no ARN of its
    /// service, two configurations that cannot hold beside each other — is
    /// [`INVALID_ARGUMENT_CODE`], and the refusal names that field in its `<ArgumentName>` /
    /// `<ArgumentValue>` pair ([`Self::argument`]). A document that does not validate against
    /// the PUBLISHED SCHEMA — one S3 cannot read at all, and one whose identifier is longer
    /// than that schema bounds — is [`MALFORMED_XML_CODE`]. A container whose every value is
    /// acceptable and which still asks for more than the service carries out — more
    /// configurations than the fixed, non-adjustable per-bucket cap
    /// [`MAX_NOTIFICATION_CONFIGURATIONS_PER_BUCKET`] — is [`INVALID_REQUEST_CODE`]: nothing
    /// is wrong with any one configuration in it, so no argument is named either.
    pub fn code(&self) -> &'static str {
        match self {
            Self::MalformedDocument | Self::IdTooLong { .. } => MALFORMED_XML_CODE,
            Self::TooManyConfigurations => INVALID_REQUEST_CODE,
            _ => INVALID_ARGUMENT_CODE,
        }
    }

    /// The HTTP status this refusal is rendered with: 400 for every one of [`Self::code`]'s
    /// codes, read from that code's own constant rather than repeated here.
    pub fn status(&self) -> u16 {
        match self.code() {
            MALFORMED_XML_CODE => MALFORMED_XML_STATUS,
            INVALID_REQUEST_CODE => INVALID_REQUEST_STATUS,
            _ => INVALID_ARGUMENT_STATUS,
        }
    }

    /// The request field this refusal is ABOUT, as S3 names it in the `<ArgumentName>` of
    /// its `InvalidArgument` document, beside the value that field carried — or `None` for a
    /// refusal whose document names no argument.
    ///
    /// S3's `InvalidArgument` document carries an `<ArgumentName>` / `<ArgumentValue>` pair
    /// beside its code and message (Amazon S3 API Reference, *Error responses*). Each class's
    /// sentence is the same for every document in it, so the pair is the whole of what says
    /// which part of the document to change, and the field it names is the one the class is
    /// ABOUT:
    ///
    /// * a document whose rules share an event type names the `Event`, carrying the
    ///   two values the pair overlaps in;
    /// * an `Events` entry outside the published set names the `Event` and echoes the value as
    ///   sent;
    /// * a document the key-name filter rules leave ambiguous names the `FilterRule` — the
    ///   rules being what the caller has to change — and no value, there being no single rule
    ///   the ambiguity is in;
    /// * a rule whose `Name` is no `FilterRuleName`, and a filter carrying two rules of one
    ///   kind, name that MEMBER by its dotted path, `FilterRule.Name` — the member at fault
    ///   rather than its container — the first echoing the name as sent, the second naming no
    ///   value, there being no one name the pair is wrong in;
    /// * a destination reference that is no ARN of its service names the MEMBER it arrived on
    ///   (`Topic`, `Queue`, `CloudFunction`) and echoes the value as sent;
    /// * an identifier two configurations share names the `Id` and echoes that identifier as
    ///   sent.
    ///
    /// Every other rejection answers `None`: the message is what states the rule each of them
    /// broke, and naming a field S3 is not known to name in those documents would invent one.
    #[must_use]
    pub fn argument(&self) -> Option<(&'static str, Option<&str>)> {
        match self {
            Self::OverlappingEventTypes { events } => {
                Some((EVENT_ARGUMENT, Some(events.as_str())))
            }
            Self::UnsupportedEvent { event, .. } => Some((EVENT_ARGUMENT, Some(event.as_str()))),
            Self::AmbiguousConfiguration => Some((FILTER_RULE_ARGUMENT, None)),
            Self::InvalidFilterRuleName { name } => {
                Some((FILTER_RULE_NAME_ARGUMENT, Some(name.as_str())))
            }
            Self::InvalidDestinationArn { member, arn, .. } => Some((member, Some(arn.as_str()))),
            Self::DestinationArnPattern { member, arn, .. } => {
                Some((member, Some(arn.as_str())))
            }
            Self::FifoDestination { member, arn, .. } => Some((member, Some(arn.as_str()))),
            Self::DuplicateFilterRuleKind { .. } => Some((FILTER_RULE_NAME_ARGUMENT, None)),
            Self::DuplicateConfigurationId { id } => {
                Some((CONFIGURATION_ID_ARGUMENT, Some(id.as_str())))
            }
            _ => None,
        }
    }
}
