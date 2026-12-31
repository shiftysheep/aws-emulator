// SPDX-License-Identifier: CC0-1.0

//! The VOCABULARY a notification document names, judged from the document itself.
//!
//! Two of the values a `NotificationConfiguration` carries are judged by Amazon S3 rather
//! than by the schema the request boundary validates against, and each is judged differently
//! from what that schema alone would say:
//!
//! * a key-name filter rule's `Name` is read CASE-INSENSITIVELY — `FilterRuleName`'s values
//!   are the lower-case wire tokens, a stored rule is reported under the capitalised spelling
//!   ([`super::canonical_filter_rule_name`]), and a client that reads a configuration back and
//!   puts it again is sending the capitalised one, which S3 accepts;
//! * a value that is NEITHER, and an `Events` entry outside the published `Event` set, are
//!   refused as the ARGUMENT they are — `InvalidArgument` with the sentence S3 publishes for
//!   that class and the `<ArgumentName>` / `<ArgumentValue>` pair naming the field and echoing
//!   the value as sent — rather than as a document that does not validate against the
//!   published schema.
//!
//! The boundary cannot answer either: it refuses any value outside a modelled enum, in a
//! document that carries a code and a sentence and no room for the pair. So a document this
//! module reports a rejection for is withheld from the codec in full
//! (`crate::service::wire`), leaving `PutBucketNotificationConfiguration` the one place such a
//! document's refusal is worded, and a rule name in another case is folded onto the published
//! spelling before the codec reads the document.
//!
//! Read from the DOCUMENT and not from the parsed input because that is the only place these
//! values survive: a request the boundary refused parses to nothing at all, and the stand-in
//! the codec is handed carries no configuration.

use super::*;

/// The element a bucket event is named in, as restXml writes the member
/// (`smithy_query(query="shape",shape="QueueConfiguration")` reports `Events` with
/// `xmlName: Event` and `xmlFlattened`, so each value is its own `<Event>` child).
const EVENT_ELEMENT: &[u8] = b"Event";

/// The element a key-name filter rule's name is carried in: the member's own declared name,
/// which restXml writes it under (`smithy_query(query="shape",shape="FilterRule")` reports no
/// `xmlName` on `Name`).
const FILTER_RULE_NAME_ELEMENT: &[u8] = b"Name";

/// The element a destination configuration's identifier is carried in: `Id`, the member's own
/// declared name (`smithy_query(query="shape",shape="QueueConfiguration")` reports no `xmlName`
/// on it).
const ID_ELEMENT: &[u8] = b"Id";

/// Each destination configuration's element, under the `xmlName` the model puts on
/// `NotificationConfiguration`'s members (`smithy_query(query="shape",
/// shape="NotificationConfiguration")` reports `TopicConfiguration`, `QueueConfiguration` and
/// `CloudFunctionConfiguration`), beside the destination it configures.
///
/// What it is for: a `<Name>` is a filter rule's name only INSIDE one of these, so a document
/// that spells that element anywhere else is not naming a filter rule at all.
const CONFIGURATION_ELEMENTS: &[(&[u8], NotificationDestination)] = &[
    (b"TopicConfiguration", NotificationDestination::Topic),
    (b"QueueConfiguration", NotificationDestination::Queue),
    (
        b"CloudFunctionConfiguration",
        NotificationDestination::LambdaFunction,
    ),
];

/// Whether `element` opens one destination configuration, and which.
fn configured_destination(element: &[u8]) -> Option<NotificationDestination> {
    CONFIGURATION_ELEMENTS
        .iter()
        .find(|(name, _)| *name == element)
        .map(|(_, destination)| *destination)
}

/// Whether `element` is the ARN member one of the destination configurations carries its
/// reference in (`Topic`, `Queue`, `CloudFunction`).
fn configured_arn_member(element: &str) -> bool {
    CONFIGURATION_ELEMENTS
        .iter()
        .any(|(_, destination)| destination.arn_member() == element)
}

/// The element each `Events` entry arrives in, as a required child of its configuration is
/// spelled ([`EVENT_ELEMENT`] is the same name, read as the bytes of an element).
const EVENT_CHILD: &str = "Event";

/// Every element the published notification configuration schema declares, with the elements
/// each one may contain — the ROOT element first.
///
/// Source: the `NotificationConfiguration` shape closure
/// (`smithy_query(query="closure",operation="PutBucketNotificationConfiguration",
/// model_path="services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json")`).
/// The ROOT is the payload member's own `xmlName` (`NotificationConfiguration`), and each
/// structure's children are its members under the element name restXml spells them with: the
/// three configuration LISTS carry an `xmlName` and are `@xmlFlattened` (`TopicConfiguration`,
/// `QueueConfiguration` and `CloudFunctionConfiguration`), each configuration's ARN member is
/// spelled `Topic`, `Queue` and `CloudFunction`, its `Events` list `Event`, the filter's `Key`
/// `S3Key` and that filter's `FilterRules` list `FilterRule`. A member whose target is a string
/// or an enum is a LEAF, so it declares no child element; `EventBridgeConfiguration` has no
/// members at all (its presence IS the state), so it declares none either.
pub const NOTIFICATION_DOCUMENT_SCHEMA: &[(&str, &[&str])] = &[
    (
        "NotificationConfiguration",
        &[
            "TopicConfiguration",
            "QueueConfiguration",
            "CloudFunctionConfiguration",
            "EventBridgeConfiguration",
        ],
    ),
    ("TopicConfiguration", &["Id", "Topic", "Event", "Filter"]),
    ("QueueConfiguration", &["Id", "Queue", "Event", "Filter"]),
    (
        "CloudFunctionConfiguration",
        &["Id", "CloudFunction", "Event", "Filter"],
    ),
    ("Filter", &["S3Key"]),
    ("S3Key", &["FilterRule"]),
    ("FilterRule", &["Name", "Value"]),
];

/// The children each of [`NOTIFICATION_DOCUMENT_SCHEMA`]'s containers REQUIRES, one row per
/// child.
///
/// Source: the same shape closure, whose `required` members are each configuration's ARN
/// member and its `Events` list, plus the containers the published schema admits no empty form
/// of: a `Filter` states which keys the configuration is notified about, and it states that
/// with its `S3Key`, which states it with at least one `FilterRule`; a `FilterRule` is one such
/// statement, which is a `Name` and the `Value` that name is read against. A configuration
/// that names none of its ARN member or
/// none of its `Events` is left to the refusals S3 publishes for the VALUE it then carries —
/// see [`notification_document_rejection`].
pub const NOTIFICATION_DOCUMENT_REQUIRED_ELEMENTS: &[(&str, &str)] = &[
    ("TopicConfiguration", "Topic"),
    ("TopicConfiguration", "Event"),
    ("QueueConfiguration", "Queue"),
    ("QueueConfiguration", "Event"),
    ("CloudFunctionConfiguration", "CloudFunction"),
    ("CloudFunctionConfiguration", "Event"),
    ("Filter", "S3Key"),
    ("S3Key", "FilterRule"),
    ("FilterRule", "Name"),
    ("FilterRule", "Value"),
];

/// The children of [`NOTIFICATION_DOCUMENT_SCHEMA`] a container may name MORE THAN ONCE, one
/// row per child.
///
/// Source: the same shape closure's LIST members, which are exactly the members restXml writes
/// as several elements of one name: the three configuration lists of the container, each
/// configuration's `Events` (spelled `Event`), and the key filter's `FilterRules` (spelled
/// `FilterRule`). Every other declared child is a single member of the structure it arrives in,
/// so a document naming one of them twice states a child the published schema does not declare
/// there a second time.
pub const NOTIFICATION_DOCUMENT_REPEATABLE_ELEMENTS: &[(&str, &str)] = &[
    ("NotificationConfiguration", "TopicConfiguration"),
    ("NotificationConfiguration", "QueueConfiguration"),
    ("NotificationConfiguration", "CloudFunctionConfiguration"),
    ("TopicConfiguration", "Event"),
    ("QueueConfiguration", "Event"),
    ("CloudFunctionConfiguration", "Event"),
    ("S3Key", "FilterRule"),
];

/// The three tables above as the one schema a notification document is walked against.
const NOTIFICATION_DOCUMENT: DocumentSchema = DocumentSchema {
    elements: NOTIFICATION_DOCUMENT_SCHEMA,
    required: NOTIFICATION_DOCUMENT_REQUIRED_ELEMENTS,
    repeatable: NOTIFICATION_DOCUMENT_REPEATABLE_ELEMENTS,
    numeric: &[],
    repeats_that_agree: false,
};

/// What S3 refuses the notification document `document` for, read from the DOCUMENT rather
/// than from the configuration parsed out of it, or `None` for a document it refuses nothing
/// about.
///
/// The document's SHAPE is judged first, through the one reading of that question this service
/// has ([`document_fault`]): a codec reads an element it does not know by IGNORING it, so a
/// document that misspells, misnests or invents one parses to a configuration missing the
/// member that element was meant to carry, and S3 answers such a document that it did not
/// validate against the published schema rather than reporting what is left of it
/// ([`NotificationConfigurationRejection::MalformedDocument`]). A container that names none of
/// a child the schema REQUIRES is the exception: a configuration naming no destination carries
/// an empty reference and one naming no event asks for nothing to be published, which S3
/// reports against those members themselves, so those are left to the refusals the parsed
/// container earns.
/// Then the VALUES S3 judges rather than the schema, in the order S3 reports them: a
/// configuration's `Id` against the published limit on its length, a key filter carrying two
/// rules of one KIND, the destination REFERENCE against the ARN form its member requires, the
/// `Events`, one `Id` used by two configurations, and last a rule `Name` that is no
/// `FilterRuleName`. A document breaking two of these rules is refused for whichever comes
/// first in that order, whichever order the elements arrive in, which is why the walk collects
/// the values before judging them ([`judged_in_order`]).
///
/// The text of an element is read exactly as the document SPELLED it, whitespace and all: the
/// schema this API publishes declares these elements strings, whose whitespace is preserved
/// rather than collapsed, so a value padded with spaces or wrapped over lines is not the
/// published value it surrounds — a padded event name names no event S3 publishes, and S3
/// refuses it instead of storing a configuration that would match nothing.
#[must_use]
pub fn notification_document_rejection(
    document: &[u8],
) -> Option<NotificationConfigurationRejection> {
    if let Some(fault) = document_fault(&NOTIFICATION_DOCUMENT, document) {
        match fault {
            // Left to the member's own refusal: a CONFIGURATION that names no destination
            // carries an empty reference and one that names no event asks for nothing to be
            // published, which S3 reports against those members themselves. Every other
            // container the schema requires a child of — the key filter and one of its rules —
            // has no such refusal: what it left out is a child, so the document is the thing
            // that does not validate.
            DocumentFault::MissingRequiredChild { child, .. }
                if child == EVENT_CHILD || configured_arn_member(child) => {}
            _ => return Some(NotificationConfigurationRejection::MalformedDocument),
        }
    }
    judged_in_order(documented_configurations(document))
}

/// One destination configuration as the DOCUMENT states it: the values S3 judges itself, in the
/// order the document carried them.
#[derive(Debug)]
struct DocumentedConfiguration {
    /// Which destination it publishes to, from the element it arrived in.
    destination: NotificationDestination,
    /// The text of its `Id`, or `None` when it names none.
    id: Option<String>,
    /// The text of its destination reference — the `Topic`, `Queue` or `CloudFunction` its
    /// kind carries — or `None` when it names none.
    arn: Option<String>,
    /// The text of each of its key filter's `FilterRule` `Name` elements.
    filter_rule_names: Vec<String>,
    /// The text of each of its `Event` elements.
    events: Vec<String>,
}

impl DocumentedConfiguration {
    /// A configuration of `destination`'s kind that has named nothing yet.
    fn opened(destination: NotificationDestination) -> Self {
        Self {
            destination,
            id: None,
            arn: None,
            filter_rule_names: Vec::new(),
            events: Vec::new(),
        }
    }

    /// The destination reference it named, which is the EMPTY value for a configuration that
    /// named none — no ARN either way, and the refusal of one says so.
    fn reference(&self) -> &str {
        self.arn.as_deref().unwrap_or_default()
    }
}

/// One of the values of a destination configuration that S3 judges itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum JudgedValue {
    /// The configuration's `Id`.
    Id,
    /// Its destination reference, under the element its kind carries.
    Arn,
    /// One key-name filter rule's `Name`.
    FilterRuleName,
    /// One `Events` entry.
    Event,
}

/// Every destination configuration `document` names, in document order, with the values S3
/// judges itself.
///
/// A `<Name>` is a filter rule's name only INSIDE a destination configuration, so a document
/// that spells that element anywhere else is not naming a filter rule at all; the same holds of
/// the `<Id>`, the `<Event>` and the destination reference, which belong to a configuration
/// too. Bytes no XML reader can walk, and anything past the point one stops at, name no
/// configuration: such a document has already been refused for its shape above.
///
/// ONE pass over the document, holding the values it states and nothing more: what this grows
/// with is the payload the request carried, the way reading that payload at all does, and each
/// value is a span of that same text.
///
/// BOUNDED at [`MAX_NOTIFICATION_CONFIGURATIONS_PER_BUCKET`] configurations, the cap on what one
/// bucket may carry: a container naming more than that is refused FOR the count
/// ([`NotificationConfigurationRejection::TooManyConfigurations`]) whatever each configuration
/// in it says, so the walk stops where that refusal takes over rather than reading a document
/// that names configurations no bucket could hold.
fn documented_configurations(document: &[u8]) -> Vec<DocumentedConfiguration> {
    let mut reader = ::quick_xml::Reader::from_reader(document);
    let mut configurations: Vec<DocumentedConfiguration> = Vec::new();
    // Which value is being read, and the text its element has carried so far — an element that
    // opens and closes with nothing between carries the empty string, which is no published
    // value either.
    let mut inside: Option<JudgedValue> = None;
    let mut spelled = String::new();
    loop {
        match reader.read_event() {
            Ok(::quick_xml::events::Event::Start(start)) => {
                let element = start.name().as_ref().to_vec();
                if let Some(destination) = configured_destination(&element) {
                    if configurations.len() == MAX_NOTIFICATION_CONFIGURATIONS_PER_BUCKET {
                        return configurations;
                    }
                    configurations.push(DocumentedConfiguration::opened(destination));
                }
                inside = judged_value(&element, configurations.last());
                spelled.clear();
            }
            // A self-closing element carries no text at all, so it names the empty value.
            Ok(::quick_xml::events::Event::Empty(empty)) => {
                let element = empty.name().as_ref().to_vec();
                if let Some(destination) = configured_destination(&element) {
                    if configurations.len() == MAX_NOTIFICATION_CONFIGURATIONS_PER_BUCKET {
                        return configurations;
                    }
                    configurations.push(DocumentedConfiguration::opened(destination));
                }
                if let Some(value) = judged_value(&element, configurations.last()) {
                    note_value(&mut configurations, value, String::new());
                }
                inside = None;
            }
            // The three forms an element's value is spelled in, all of them character data
            // ([`character_data`]): plain text, a CDATA section, and a character or entity
            // reference, which this reader reports as events of their own.
            Ok(ref event @ (::quick_xml::events::Event::Text(_)
            | ::quick_xml::events::Event::CData(_)
            | ::quick_xml::events::Event::GeneralRef(_)))
                if inside.is_some() =>
            {
                spelled.push_str(&character_data(event));
            }
            Ok(::quick_xml::events::Event::End(_)) => {
                if let Some(value) = inside.take() {
                    note_value(&mut configurations, value, spelled.clone());
                }
                spelled.clear();
            }
            Ok(::quick_xml::events::Event::Eof) | Err(_) => return configurations,
            _ => {}
        }
    }
}

/// Which judged value `element` carries inside `configuration` — the configuration the walk is
/// reading — or `None` for every other element, and for one of these outside a configuration,
/// where it names no value of one.
fn judged_value(
    element: &[u8],
    configuration: Option<&DocumentedConfiguration>,
) -> Option<JudgedValue> {
    let configuration = configuration?;
    match element {
        EVENT_ELEMENT => Some(JudgedValue::Event),
        FILTER_RULE_NAME_ELEMENT => Some(JudgedValue::FilterRuleName),
        ID_ELEMENT => Some(JudgedValue::Id),
        // The destination reference arrives under the element its kind publishes, so which
        // element carries it depends on the configuration it is inside.
        _ => (element == configuration.destination.arn_member().as_bytes())
            .then_some(JudgedValue::Arn),
    }
}

/// Record `spelled` as the text of `value` on the configuration being read — the last one the
/// walk opened.
fn note_value(
    configurations: &mut [DocumentedConfiguration],
    value: JudgedValue,
    spelled: String,
) {
    let Some(configuration) = configurations.last_mut() else {
        return;
    };
    match value {
        JudgedValue::Event => configuration.events.push(spelled),
        JudgedValue::FilterRuleName => configuration.filter_rule_names.push(spelled),
        JudgedValue::Id => configuration.id = Some(spelled),
        JudgedValue::Arn => configuration.arn = Some(spelled),
    }
}

/// The rejection the configurations `document` named earn, in the ORDER S3 reports them.
///
/// Recorded behaviour decides the order, and it is not the order the document writes the
/// elements in: the length of an `Id`, then a key filter carrying two rules of one KIND, then
/// an `Events` entry outside the published set, then one `Id` used by two configurations, and
/// last a rule `Name` that is no `FilterRuleName` in any case. A container breaking two of
/// these rules is refused for whichever comes first here, which is why the walk collects the
/// values before judging them.
fn judged_in_order(
    configurations: Vec<DocumentedConfiguration>,
) -> Option<NotificationConfigurationRejection> {
    // One configuration at a time, in document order: everything S3 judges about a single
    // configuration is judged before the next one is read, so a container whose first
    // configuration is wrong is refused for that rather than for a later one.
    for configuration in &configurations {
        // The `Id`'s LENGTH is a rule about that VALUE ([`MAX_NOTIFICATION_ID_CHARS`]) rather
        // than about the document, so an identifier past it is refused as the ARGUMENT it is:
        // the sentence states the limit it broke and the `<ArgumentName>` / `<ArgumentValue>`
        // pair names `Id` and echoes the identifier as the document spelled it.
        if let Some(id) = configuration.id.as_deref() {
            if id.chars().count() > MAX_NOTIFICATION_ID_CHARS {
                return Some(NotificationConfigurationRejection::IdTooLong { id: id.to_string() });
            }
        }
        // The destination REFERENCE, against the ARN form the member it arrived on requires:
        // the one reading of that question this crate has ([`destination_arn_rejection`]), so
        // the document walk and the parsed container cannot judge one reference two ways.
        if let Some(rejection) =
            destination_arn_rejection(configuration.destination, configuration.reference())
        {
            return Some(rejection);
        }
        for event in &configuration.events {
            if !EVENT_VALUES.contains(&event.as_str()) {
                return Some(NotificationConfigurationRejection::UnsupportedEvent {
                    event: event.clone(),
                });
            }
        }
        // "Overlapping prefixes and suffixes are not supported" (`FilterRule$Name`): one
        // `Filter` carries at most ONE rule of each kind. A rule whose name is no kind at all
        // takes no part in this — it is refused for its name further down. The set is the
        // published vocabulary's own, so it holds at most as many entries as there are kinds.
        let mut kinds: BTreeSet<&str> = BTreeSet::new();
        for kind in configuration
            .filter_rule_names
            .iter()
            .filter_map(|name| published_filter_rule_name(name))
        {
            if !kinds.insert(kind) {
                return Some(NotificationConfigurationRejection::DuplicateFilterRuleKind {
                    kind,
                });
            }
        }
    }
    // Then the identifiers against EACH OTHER, which is about the container rather than about
    // one configuration: an `Id` is "an optional unique identifier for configurations in a
    // notification configuration" (`NotificationId`), so a container naming one twice is
    // refused for that. Read through a SET, the way the parsed container's own validator reads
    // it, so the walk costs one comparison per configuration rather than one per pair.
    let mut named: BTreeSet<&str> = BTreeSet::new();
    for configuration in &configurations {
        let Some(id) = configuration.id.as_deref() else {
            continue;
        };
        if !named.insert(id) {
            return Some(
                NotificationConfigurationRejection::DuplicateConfigurationId {
                    id: id.to_string(),
                },
            );
        }
    }
    for configuration in &configurations {
        for name in &configuration.filter_rule_names {
            if published_filter_rule_name(name).is_none() {
                return Some(NotificationConfigurationRejection::InvalidFilterRuleName {
                    name: name.clone(),
                });
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    //! The document walk, over documents that differ along what the rule generalises over:
    //! which element carries the value, which destination configuration it sits in, how the
    //! element is spelled out (text, empty element, self-closing), whether the value is
    //! published, published in another case, or published nowhere — and, where a document
    //! breaks TWO of the published rules at once, which of the two S3 reports.

    use super::*;

    /// One `<Name>` element, in a `QueueConfiguration`'s filter, carrying `name`.
    fn filtered(name: &str) -> String {
        format!(
            "<NotificationConfiguration><QueueConfiguration><Queue>arn:aws:sqs:us-east-1:\
             123456789012:q</Queue><Event>s3:ObjectCreated:*</Event><Filter><S3Key>\
             <FilterRule><Name>{name}</Name><Value>logs/</Value></FilterRule></S3Key>\
             </Filter></QueueConfiguration></NotificationConfiguration>"
        )
    }

    #[test]
    fn the_documents_vocabulary_is_judged_case_insensitively_for_a_filter_rule_name() {
        // (case, document, the rejection it earns — `None` for a document whose vocabulary
        // is published).
        let rows: Vec<(&str, String, Option<NotificationConfigurationRejection>)> = vec![
            (
                "a filter rule name as the enum spells it",
                filtered(FILTER_RULE_NAME_VALUES[0]),
                None,
            ),
            (
                "a filter rule name as a stored configuration reports it",
                filtered("Prefix"),
                None,
            ),
            (
                "a filter rule name in upper case",
                filtered("SUFFIX"),
                None,
            ),
            (
                "a filter rule name that is published nowhere",
                filtered("extension"),
                Some(NotificationConfigurationRejection::InvalidFilterRuleName {
                    name: "extension".to_string(),
                }),
            ),
            (
                "a filter rule naming nothing at all",
                filtered(""),
                Some(NotificationConfigurationRejection::InvalidFilterRuleName {
                    name: String::new(),
                }),
            ),
            (
                "an event outside the published catalog",
                "<NotificationConfiguration><TopicConfiguration><Topic>arn:aws:sns:\
                 us-east-1:123456789012:t</Topic><Event>s3:ObjectCreated:Rename</Event>\
                 </TopicConfiguration></NotificationConfiguration>"
                    .to_string(),
                Some(NotificationConfigurationRejection::UnsupportedEvent {
                    event: "s3:ObjectCreated:Rename".to_string(),
                }),
            ),
            (
                "a published event differing only in case",
                "<NotificationConfiguration><CloudFunctionConfiguration><CloudFunction>\
                 arn:aws:lambda:us-east-1:123456789012:function:f</CloudFunction>\
                 <Event>S3:ObjectCreated:Put</Event></CloudFunctionConfiguration>\
                 </NotificationConfiguration>"
                    .to_string(),
                Some(NotificationConfigurationRejection::UnsupportedEvent {
                    event: "S3:ObjectCreated:Put".to_string(),
                }),
            ),
            (
                "an empty event element",
                "<NotificationConfiguration><QueueConfiguration><Queue>arn:aws:sqs:\
                 us-east-1:123456789012:q</Queue><Event/></QueueConfiguration>\
                 </NotificationConfiguration>"
                    .to_string(),
                Some(NotificationConfigurationRejection::UnsupportedEvent {
                    event: String::new(),
                }),
            ),
            (
                "the last published event of the catalog",
                format!(
                    "<NotificationConfiguration><QueueConfiguration><Queue>arn:aws:sqs:\
                     us-east-1:123456789012:q</Queue><Event>{}</Event>\
                     </QueueConfiguration></NotificationConfiguration>",
                    EVENT_VALUES[EVENT_VALUES.len() - 1]
                ),
                None,
            ),
            (
                "the empty container, which turns notifications off",
                "<NotificationConfiguration></NotificationConfiguration>".to_string(),
                None,
            ),
            (
                // A `<Name>` outside a destination configuration names no filter rule — and
                // the published schema does not declare that element there at all, so the
                // document is refused for its SHAPE rather than for a rule name.
                "a Name element outside any configuration",
                "<NotificationConfiguration><Name>whatever</Name>\
                 </NotificationConfiguration>"
                    .to_string(),
                Some(NotificationConfigurationRejection::MalformedDocument),
            ),
            (
                // An element the published schema does not declare where it arrived: what the
                // codec would do with it is ignore it, so the document is refused for its
                // shape rather than for what is left of the configuration.
                "a key filter spelled outside the element that carries one",
                "<NotificationConfiguration><QueueConfiguration><Queue>arn:aws:sqs:\
                 us-east-1:123456789012:q</Queue><Event>s3:ObjectCreated:Put</Event>\
                 <S3Key><FilterRule><Name>prefix</Name><Value>logs/</Value></FilterRule>\
                 </S3Key></QueueConfiguration></NotificationConfiguration>"
                    .to_string(),
                Some(NotificationConfigurationRejection::MalformedDocument),
            ),
            (
                "a key filter whose S3Key names no rule at all",
                "<NotificationConfiguration><QueueConfiguration><Queue>arn:aws:sqs:\
                 us-east-1:123456789012:q</Queue><Event>s3:ObjectCreated:Put</Event>\
                 <Filter><S3Key></S3Key></Filter></QueueConfiguration>\
                 </NotificationConfiguration>"
                    .to_string(),
                Some(NotificationConfigurationRejection::MalformedDocument),
            ),
            (
                // The ORDER the values are judged in, over a document breaking two rules at
                // once: the `Id`'s length comes before the event it stands beside.
                "an over-long id beside an unpublished event",
                format!(
                    "<NotificationConfiguration><QueueConfiguration><Id>{id}</Id>\
                     <Queue>arn:aws:sqs:us-east-1:123456789012:q</Queue>\
                     <Event>s3:ObjectCreated:Rename</Event></QueueConfiguration>\
                     </NotificationConfiguration>",
                    id = "i".repeat(MAX_NOTIFICATION_ID_CHARS + 1)
                ),
                Some(NotificationConfigurationRejection::IdTooLong {
                    id: "i".repeat(MAX_NOTIFICATION_ID_CHARS + 1),
                }),
            ),
            (
                "an id of exactly the published length",
                format!(
                    "<NotificationConfiguration><QueueConfiguration><Id>{id}</Id>\
                     <Queue>arn:aws:sqs:us-east-1:123456789012:q</Queue>\
                     <Event>s3:ObjectCreated:Put</Event></QueueConfiguration>\
                     </NotificationConfiguration>",
                    id = "i".repeat(MAX_NOTIFICATION_ID_CHARS)
                ),
                None,
            ),
            (
                // One `Id` used twice is about the CONTAINER, so it answers only once every
                // configuration has been judged on its own: the event comes first.
                "one id used twice beside an unpublished event",
                "<NotificationConfiguration><QueueConfiguration><Id>twice</Id>\
                 <Queue>arn:aws:sqs:us-east-1:123456789012:q</Queue>\
                 <Event>s3:ObjectCreated:Put</Event></QueueConfiguration>\
                 <QueueConfiguration><Id>twice</Id>\
                 <Queue>arn:aws:sqs:us-east-1:123456789012:q</Queue>\
                 <Event>s3:ObjectCreated:Rename</Event></QueueConfiguration>\
                 </NotificationConfiguration>"
                    .to_string(),
                Some(NotificationConfigurationRejection::UnsupportedEvent {
                    event: "s3:ObjectCreated:Rename".to_string(),
                }),
            ),
            (
                "one id used twice beside a rule name that is no FilterRuleName",
                "<NotificationConfiguration><QueueConfiguration><Id>twice</Id>\
                 <Queue>arn:aws:sqs:us-east-1:123456789012:q</Queue>\
                 <Event>s3:ObjectCreated:Put</Event></QueueConfiguration>\
                 <QueueConfiguration><Id>twice</Id>\
                 <Queue>arn:aws:sqs:us-east-1:123456789012:q</Queue>\
                 <Event>s3:ObjectRemoved:Delete</Event><Filter><S3Key><FilterRule>\
                 <Name>extension</Name><Value>.json</Value></FilterRule></S3Key></Filter>\
                 </QueueConfiguration></NotificationConfiguration>"
                    .to_string(),
                Some(
                    NotificationConfigurationRejection::DuplicateConfigurationId {
                        id: "twice".to_string(),
                    },
                ),
            ),
            (
                // Two rules of one KIND are judged inside the configuration that carries them,
                // so they answer before an unpublished event in a LATER configuration.
                "two prefix rules in one filter beside a later unpublished event",
                "<NotificationConfiguration><QueueConfiguration><Id>filtered</Id>\
                 <Queue>arn:aws:sqs:us-east-1:123456789012:q</Queue>\
                 <Event>s3:ObjectCreated:Put</Event><Filter><S3Key><FilterRule>\
                 <Name>prefix</Name><Value>one/</Value></FilterRule><FilterRule>\
                 <Name>prefix</Name><Value>two/</Value></FilterRule></S3Key></Filter>\
                 </QueueConfiguration><QueueConfiguration><Id>evented</Id>\
                 <Queue>arn:aws:sqs:us-east-1:123456789012:q</Queue>\
                 <Event>s3:ObjectCreated:Rename</Event></QueueConfiguration>\
                 </NotificationConfiguration>"
                    .to_string(),
                Some(NotificationConfigurationRejection::DuplicateFilterRuleKind {
                    kind: FILTER_RULE_PREFIX,
                }),
            ),
        ];

        for (case, document, expected) in rows {
            let actual = notification_document_rejection(document.as_bytes());
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
