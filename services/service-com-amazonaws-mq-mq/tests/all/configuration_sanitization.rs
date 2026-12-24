// SPDX-License-Identifier: CC0-1.0

//! What an `UpdateConfiguration` sanitizes out of an ActiveMQ document, driven over the
//! wire.
//!
//! RULE: Amazon MQ sanitizes an ActiveMQ configuration document against the elements it
//! permits a broker to be configured with (`state::PERMITTED_ACTIVEMQ_ELEMENTS`): the
//! write is ACCEPTED, every element outside that set is removed from the revision the
//! service stores — with everything nested under it, which configures the element that
//! went — and each removal is reported once as a `SanitizationWarning` carrying the
//! element's local name and the `DISALLOWED_ELEMENT_REMOVED` reason. `Warnings` is "the
//! first 20 warnings about the configuration elements or attributes that were sanitized"
//! (`smithy_query(query="doc", shape="UpdateConfigurationResponse", member="Warnings")`),
//! so a document of permitted elements only draws none, and the permitted elements a
//! sanitized document carries beside a removed one are kept.
//!
//! The table spans what the rule generalises over: a document of permitted elements only,
//! a disallowed element written as a pair of tags and as an empty one, a disallowed
//! element carrying a subtree (permitted elements included), several disallowed elements
//! in one document, a disallowed element the issue did not cite, and a RabbitMQ document,
//! which has no element to sanitize.
//!
//! The permitted set is the service's published catalog, so a row names an element and
//! asks the catalog whether it is permitted rather than restating the list here.

use serde_json::Value;

use service_com_amazonaws_mq_mq::state::{
    is_permitted_activemq_element, ENGINE_TYPE_ACTIVEMQ, ENGINE_TYPE_RABBITMQ,
    FIRST_CONFIGURATION_REVISION,
};

use crate::broker_lifecycle::Mq;
use crate::configuration_document_syntax::configuration_of;
use crate::configuration_wire_form::base64_data;

/// One row: the document a write sends, the document the revision must then hold, and
/// the elements the answer must report as removed, in order.
struct Case {
    what: &'static str,
    engine_type: &'static str,
    submitted: &'static str,
    stored: &'static str,
    removed: &'static [&'static str],
}

const CASES: &[Case] = &[
    Case {
        what: "permitted elements only",
        engine_type: ENGINE_TYPE_ACTIVEMQ,
        submitted: "<broker xmlns=\"http://activemq.apache.org/schema/core\">\
                    <plugins><forcePersistencyModeBrokerPlugin persistenceFlag=\"true\"/>\
                    </plugins></broker>",
        stored: "<broker xmlns=\"http://activemq.apache.org/schema/core\">\
                 <plugins><forcePersistencyModeBrokerPlugin persistenceFlag=\"true\"/>\
                 </plugins></broker>",
        removed: &[],
    },
    Case {
        what: "a disallowed element written as a pair of tags, beside permitted ones",
        engine_type: ENGINE_TYPE_ACTIVEMQ,
        submitted: "<broker><plugins><forcePersistencyModeBrokerPlugin persistenceFlag=\"true\"/>\
                    </plugins><managementContext></managementContext></broker>",
        stored: "<broker><plugins><forcePersistencyModeBrokerPlugin persistenceFlag=\"true\"/>\
                 </plugins></broker>",
        removed: &["managementContext"],
    },
    Case {
        what: "a disallowed element written empty",
        engine_type: ENGINE_TYPE_ACTIVEMQ,
        submitted: "<broker><managementContext/><plugins/></broker>",
        stored: "<broker><plugins/></broker>",
        removed: &["managementContext"],
    },
    Case {
        what: "a disallowed element carrying a subtree, permitted elements included",
        engine_type: ENGINE_TYPE_ACTIVEMQ,
        submitted: "<broker><managementContext><managementContext createConnector=\"false\"/>\
                    <plugins/></managementContext><destinationPolicy><policyMap/>\
                    </destinationPolicy></broker>",
        stored: "<broker><destinationPolicy><policyMap/></destinationPolicy></broker>",
        removed: &["managementContext"],
    },
    Case {
        what: "several disallowed elements, one the issue did not cite",
        engine_type: ENGINE_TYPE_ACTIVEMQ,
        submitted: "<broker><transportConnectors><transportConnector name=\"openwire\"/>\
                    </transportConnectors><plugins/><persistenceAdapter><kahaDB/>\
                    </persistenceAdapter></broker>",
        stored: "<broker><plugins/></broker>",
        removed: &["transportConnectors", "persistenceAdapter"],
    },
    Case {
        what: "a RabbitMQ document, which carries no element to sanitize",
        engine_type: ENGINE_TYPE_RABBITMQ,
        submitted: "# resource limits\nconnection_max = 1000\n",
        stored: "# resource limits\nconnection_max = 1000\n",
        removed: &[],
    },
];

/// The warnings an answer reports, as `(ElementName, Reason)` pairs in order.
fn warnings_of(answer: &Value) -> Vec<(String, String)> {
    answer
        .pointer("/warnings")
        .and_then(Value::as_array)
        .map(|warnings| {
            warnings
                .iter()
                .map(|warning| {
                    (
                        warning
                            .pointer("/elementName")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        warning
                            .pointer("/reason")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Every element a row names as removed must be one the catalog does NOT permit, and
/// every element a row expects kept must be one it does — otherwise a row could pass
/// while disagreeing with the set the service sanitizes against.
#[test]
fn the_rows_agree_with_the_published_permitted_set() {
    for case in CASES {
        for element in case.removed {
            assert!(
                !is_permitted_activemq_element(element),
                "case {:?}: {element:?} is expected to be removed, so the published set must \
                 not permit it",
                case.what
            );
        }
        for element in ["broker", "plugins", "destinationPolicy", "policyMap"] {
            assert!(
                is_permitted_activemq_element(element),
                "case {:?}: {element:?} is expected to be kept, so the published set must \
                 permit it",
                case.what
            );
        }
    }
}

/// RULE: the write is accepted, the stored revision holds the sanitized document, and
/// the answer reports one warning per removed element — none for a document that needed
/// no sanitizing.
#[tokio::test]
async fn a_disallowed_element_is_removed_from_the_revision_and_reported_once() {
    let mq = Mq::new("us-east-1");

    for (index, case) in CASES.iter().enumerate() {
        let id = configuration_of(
            &mq,
            case.what,
            &format!("sanitized-{index}"),
            case.engine_type,
        )
        .await;

        let (status, code, updated) = mq
            .update_configuration(
                &id,
                &base64_data(case.submitted),
                Some("sanitize what the service does not permit"),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: the write must be accepted, got {status} {code:?} {updated:?}",
            case.what
        );
        let next = i64::from(FIRST_CONFIGURATION_REVISION) + 1;
        assert_eq!(
            updated
                .pointer("/latestRevision/revision")
                .and_then(Value::as_i64),
            Some(next),
            "case {:?}: the accepted write takes the next revision number, got {updated:?}",
            case.what
        );

        let expected: Vec<(String, String)> = case
            .removed
            .iter()
            .map(|element| {
                (
                    (*element).to_string(),
                    "DISALLOWED_ELEMENT_REMOVED".to_string(),
                )
            })
            .collect();
        assert_eq!(
            warnings_of(&updated),
            expected,
            "case {:?}: expected one warning per removed element, got {updated:?}",
            case.what
        );

        // The revision the write made holds the SANITIZED document: what the service
        // removed is gone from it, and the permitted elements beside it are kept.
        let (status, code, read) = mq
            .describe_configuration_revision(&id, &next.to_string())
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the revision to read back, got {status} {code:?} {read:?}",
            case.what
        );
        let stored = read
            .pointer("/data")
            .and_then(Value::as_str)
            .map(|data| {
                aws_smithy_types::base64::decode(data)
                    .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                    .unwrap_or_else(|error| {
                        panic!("case {:?}: data must be base64 ({error})", case.what)
                    })
            })
            .unwrap_or_else(|| panic!("case {:?}: the revision carries no document", case.what));
        assert_eq!(
            stored, case.stored,
            "case {:?}: expected the sanitized document to be stored, got {stored:?}",
            case.what
        );
    }
}
