// SPDX-License-Identifier: CC0-1.0

//! Which elements of a configuration document the service KEEPS, and what it removes.
//!
//! RULE: Amazon MQ does not store an ActiveMQ configuration document verbatim — it
//! sanitizes it against the set of elements it permits a broker to be configured with,
//! removes every element outside that set, and reports each removal to the caller. The
//! model states exactly that: `UpdateConfiguration`'s `Warnings` are "the first 20
//! warnings about the configuration elements or attributes that were sanitized"
//! (`smithy_query(query="doc", shape="UpdateConfigurationResponse", member="Warnings")`),
//! each a `SanitizationWarning` carrying the element's name and a `Reason` of
//! `SanitizationWarningReason` (`smithy_query(query="shape",
//! shape="SanitizationWarning,SanitizationWarningReason")`).
//!
//! WHICH elements are permitted is published rather than modelled — the Developer Guide's
//! permitted-elements list for ActiveMQ broker configurations — so
//! [`PERMITTED_ACTIVEMQ_ELEMENTS`] is that list, and anything a document carries beside
//! it is what a broker would not be configured with. An element outside the set takes the
//! elements nested under it with it: the subtree configures the element that was removed,
//! so it is one removal, reported once.
//!
//! A RabbitMQ Cuttlefish configuration has no element to sanitize: its settings are
//! assignments, judged by [`super::configuration_document_syntax_error`], and it is
//! stored as it was sent.
//!
//! The walk is the `quick-xml` crate's, one pass over the document the request already
//! carried, and its answer is no larger than that document: what a request can ask for
//! here is bounded by the bytes it sent and grows with nothing else. The canonical form
//! the revision is stored in is then the one [`super::canonical_xml_document`] decides,
//! so a sanitized document and an untouched one are stored the same way.

/// The `SanitizationWarningReason` an element this service removed is reported with — the
/// model's own value for that reason (`SANITIZATION_WARNING_REASON_VALUES`).
pub const DISALLOWED_ELEMENT_REMOVED: &str = "DISALLOWED_ELEMENT_REMOVED";

/// How many warnings an answer carries at most: `Warnings` is documented as "the FIRST 20
/// warnings", so a document that was sanitized further is reported up to that many and no
/// more.
pub const MAX_SANITIZATION_WARNINGS: usize = 20;

/// The elements Amazon MQ permits an ActiveMQ broker configuration to carry, as the
/// Developer Guide's permitted-elements list publishes them: the broker element itself,
/// the destination and policy elements a configuration shapes its destinations with, the
/// plugins it may enable, and the strategies, cursors and policies those entries are
/// configured with. Anything else — a broker's management, transport, persistence or
/// network-listener configuration, which Amazon MQ owns rather than the customer — is
/// removed from the document the service stores.
///
/// Sorted, so the list reads as the published one does and a lookup is a binary search.
pub const PERMITTED_ACTIVEMQ_ELEMENTS: &[&str] = &[
    "abortSlowAckConsumerStrategy",
    "abortSlowConsumerStrategy",
    "authorizationEntries",
    "authorizationEntry",
    "authorizationMap",
    "authorizationPlugin",
    "broker",
    "brokerName",
    "cachedMessageGroupMapFactory",
    "compositeQueue",
    "compositeTopic",
    "conditionalNetworkBridgeFilterFactory",
    "constantPendingMessageLimitStrategy",
    "deadLetterStrategy",
    "destinationPolicy",
    "destinations",
    "discarding",
    "discardingDeadLetterStrategy",
    "dispatchPolicy",
    "excludedDestinations",
    "fileCursor",
    "fileDurableSubscriberCursor",
    "fileQueueCursor",
    "filteredDestination",
    "fixedCountSubscriptionRecoveryPolicy",
    "fixedSizedSubscriptionRecoveryPolicy",
    "forcePersistencyModeBroker",
    "forcePersistencyModeBrokerPlugin",
    "forwardingBridge",
    "individualDeadLetterStrategy",
    "lastImageSubscriptionRecoveryPolicy",
    "messageEvictionStrategy",
    "messageGroupHashBucketFactory",
    "networkConnectionFilter",
    "networkConnector",
    "networkConnectors",
    "noSubscriptionRecoveryPolicy",
    "oldestMessageEvictionStrategy",
    "oldestMessageWithLowestPriorityEvictionStrategy",
    "pendingDurableSubscriberPolicy",
    "pendingMessageLimitStrategy",
    "pendingQueuePolicy",
    "pendingSubscriberPolicy",
    "plugins",
    "policyEntries",
    "policyEntry",
    "policyMap",
    "prefetchRatePendingMessageLimitStrategy",
    "priorityDispatchPolicy",
    "priorityNetworkDispatchPolicy",
    "queryBasedSubscriptionRecoveryPolicy",
    "queue",
    "redeliveryPlugin",
    "redeliveryPolicy",
    "redeliveryPolicyEntries",
    "redeliveryPolicyMap",
    "retainedMessageSubscriptionRecoveryPolicy",
    "roundRobinDispatchPolicy",
    "sharedDeadLetterStrategy",
    "simpleDispatchPolicy",
    "statisticsBrokerPlugin",
    "storeCursor",
    "storeDurableSubscriberCursor",
    "strictOrderDispatchPolicy",
    "subscriptionRecoveryPolicy",
    "tempDestinationAuthorizationEntry",
    "tempQueue",
    "tempTopic",
    "timeStampingBrokerPlugin",
    "timedSubscriptionRecoveryPolicy",
    "topic",
    "uniquePropertyMessageEvictionStrategy",
    "virtualDestinationInterceptor",
    "virtualTopic",
    "vmCursor",
    "vmDurableCursor",
    "vmQueueCursor",
];

/// Whether `element` is one of [`PERMITTED_ACTIVEMQ_ELEMENTS`]. The name is the
/// element's LOCAL name: a document that spells its elements under a namespace prefix
/// names the same elements.
#[must_use]
pub fn is_permitted_activemq_element(element: &str) -> bool {
    PERMITTED_ACTIVEMQ_ELEMENTS.binary_search(&element).is_ok()
}

/// What sanitizing a document did: the document the service keeps, and the local name of
/// each element it removed, in the order the document carried them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SanitizedDocument {
    pub document: String,
    pub removed_elements: Vec<String>,
}

/// The document Amazon MQ KEEPS for the one a request sent, with every element outside
/// the permitted set — and everything nested under it — removed.
///
/// `Err(offset)` when the text is not an XML document at all, carrying the byte offset
/// the walk stopped at, exactly as [`super::canonical_xml_document`] reports it; a
/// caller that has already judged the document's syntax never sees one.
pub fn sanitized_activemq_document(document: &str) -> Result<SanitizedDocument, usize> {
    use ::quick_xml::events::Event;

    let mut reader = ::quick_xml::Reader::from_str(document);
    reader.config_mut().check_end_names = true;
    let mut writer = ::quick_xml::Writer::new(Vec::new());
    let mut removed_elements: Vec<String> = Vec::new();
    // How deep inside a removed element the walk is: while it is inside one, every event
    // belongs to that element's own configuration and is dropped with it.
    let mut skipping = 0usize;

    loop {
        let position = usize::try_from(reader.buffer_position()).unwrap_or(usize::MAX);
        let event = reader.read_event().map_err(|_| position)?;
        match event {
            Event::Eof => break,
            Event::Start(start) => {
                if skipping > 0 {
                    skipping += 1;
                    continue;
                }
                if is_permitted(start.name().as_ref()) {
                    writer.write_event(Event::Start(start)).map_err(|_| position)?;
                } else {
                    removed_elements.push(local_name(start.name().as_ref()));
                    skipping = 1;
                }
            }
            Event::Empty(empty) => {
                if skipping > 0 {
                    continue;
                }
                if is_permitted(empty.name().as_ref()) {
                    writer.write_event(Event::Empty(empty)).map_err(|_| position)?;
                } else {
                    removed_elements.push(local_name(empty.name().as_ref()));
                }
            }
            Event::End(end) => {
                if skipping > 0 {
                    skipping -= 1;
                    continue;
                }
                writer.write_event(Event::End(end)).map_err(|_| position)?;
            }
            other => {
                if skipping > 0 {
                    continue;
                }
                writer.write_event(other).map_err(|_| position)?;
            }
        }
    }

    let document = String::from_utf8(writer.into_inner()).map_err(|_| document.len())?;
    Ok(SanitizedDocument {
        document,
        removed_elements,
    })
}

/// Whether the element a start tag names is permitted, read from its raw name so a
/// namespace prefix is not mistaken for part of the element's own name.
fn is_permitted(name: &[u8]) -> bool {
    is_permitted_activemq_element(&local_name(name))
}

/// An element's local name: what stands after a namespace prefix, as text.
fn local_name(name: &[u8]) -> String {
    let name = String::from_utf8_lossy(name);
    name.rsplit(':').next().unwrap_or_default().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The published list must stay a list a lookup can read: sorted and free of
    /// duplicates, which is what [`is_permitted_activemq_element`]'s search needs.
    #[test]
    fn the_permitted_list_is_sorted_and_unique() {
        for pair in PERMITTED_ACTIVEMQ_ELEMENTS.windows(2) {
            assert!(
                pair[0] < pair[1],
                "case {pair:?}: the permitted list must be sorted and carry each element \
                 once, got {:?} before {:?}",
                pair[0],
                pair[1]
            );
        }
    }

    /// RULE: an element outside the permitted set is removed with everything nested
    /// under it and reported once; a document of permitted elements only is kept whole.
    #[test]
    fn an_element_outside_the_permitted_set_is_removed_with_its_subtree() {
        // Rows span what the rule generalises over: a document of permitted elements
        // only, a disallowed element written as a pair of tags and as an empty one, a
        // disallowed element carrying a subtree (including permitted elements), several
        // disallowed elements, a disallowed root, and a namespace-prefixed element.
        let rows: &[(&str, &str, &str, &[&str])] = &[
            (
                "permitted elements only",
                "<broker><plugins><statisticsBrokerPlugin/></plugins></broker>",
                "<broker><plugins><statisticsBrokerPlugin/></plugins></broker>",
                &[],
            ),
            (
                "a disallowed element written as a pair of tags",
                "<broker><managementContext></managementContext></broker>",
                "<broker></broker>",
                &["managementContext"],
            ),
            (
                "a disallowed element written empty",
                "<broker><managementContext/><plugins/></broker>",
                "<broker><plugins/></broker>",
                &["managementContext"],
            ),
            (
                "a disallowed element carrying a subtree",
                "<broker><managementContext><managementContext createConnector=\"false\"/>\
                 <plugins/></managementContext><plugins/></broker>",
                "<broker><plugins/></broker>",
                &["managementContext"],
            ),
            (
                "several disallowed elements",
                "<broker><transportConnectors/><plugins/><persistenceAdapter/></broker>",
                "<broker><plugins/></broker>",
                &["transportConnectors", "persistenceAdapter"],
            ),
            (
                "a namespace-prefixed permitted element",
                "<amq:broker xmlns:amq=\"http://activemq.apache.org/schema/core\">\
                 <amq:plugins/></amq:broker>",
                "<amq:broker xmlns:amq=\"http://activemq.apache.org/schema/core\">\
                 <amq:plugins/></amq:broker>",
                &[],
            ),
            (
                "a disallowed root element",
                "<beans><broker/></beans>",
                "",
                &["beans"],
            ),
        ];

        for (case, submitted, kept, removed) in rows {
            let got = sanitized_activemq_document(submitted)
                .unwrap_or_else(|offset| panic!("case {case:?}: the document must parse ({offset})"));
            assert_eq!(
                got.document, *kept,
                "case {case:?}: expected the sanitized document {kept:?}, got {:?}",
                got.document
            );
            assert_eq!(
                got.removed_elements, *removed,
                "case {case:?}: expected the removals {removed:?}, got {:?}",
                got.removed_elements
            );
        }
    }
}
