// SPDX-License-Identifier: CC0-1.0

//! Which email header a CloudWatch dimension may be read from, end to end over HTTP.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with this service
//! registered — through the shared harness in [`crate::configuration_sets`], so routing, the
//! constraint walk, the handler, the store and serialization are all exercised.
//!
//! The rule these cases pin: a dimension whose `DimensionValueSource` is `EMAIL_HEADER`
//! reads the value of a header the SENDER puts on the message — the member documents that
//! value as "to use your own email headers"
//! (`smithy_query(query="doc",shape="CloudWatchDimensionConfiguration",member="DimensionValueSource")`)
//! — so a dimension naming a header Amazon SES writes itself names no value the sender ever
//! supplies and the destination is refused `BadRequestException` (HTTP 400) with nothing
//! written, on the create of a destination and on the update of one alike. The headers
//! Amazon SES writes itself are the ones a send may not state in its own header list either
//! (`Message$Headers` is refused for them, which
//! [`crate::send_reserved_message_headers`] pins): the originator and recipient fields a
//! `FromEmailAddress`, a `Destination`, `ReplyToAddresses` and a
//! `FeedbackForwardingEmailAddress` state, the subject a `Message$Subject` states, the MIME
//! fields an `Attachment`'s own members state, and the fields SES stamps on the document it
//! assembles.
//!
//! The tables below span what the rule generalises over: which header the dimension names
//! (an originator address field, a routing field, the subject, a field SES stamps, a MIME
//! field, and the sender's own `X-` headers), the case it is spelled in, which source the
//! dimension is read from (`EMAIL_HEADER` against the other two modelled values, which name
//! no header at all), where in `DimensionConfigurations` the offending entry sits, and which
//! operation carried the definition.

use serde_json::{json, Value};

use crate::configuration_set_event_destinations::{
    create_set, reported_destination, reported_names, EventDestinations,
};
use crate::configuration_sets::{Reply, Ses};

/// The update of an event destination, over the shared harness: the one call of this
/// surface the shared [`EventDestinations`] trait does not carry.
trait UpdateDestination {
    async fn update_destination(&self, set: &str, name: &str, definition: Value) -> Reply;
}

impl UpdateDestination for Ses {
    async fn update_destination(&self, set: &str, name: &str, definition: Value) -> Reply {
        self.call(
            "PUT",
            &format!("/v2/email/configuration-sets/{set}/event-destinations/{name}"),
            Some(json!({"EventDestination": definition})),
        )
        .await
    }
}

/// The configuration set every case attaches its destinations to.
const SET: &str = "events";

/// Header fields of the message Amazon SES writes itself, so none of them is a source a
/// dimension may be read from. Written in the spelling the standards use; a mail header name
/// is compared without regard to case (RFC 5322), which the spellings below also span.
///
/// Each one is a field a send already states through its OWN input member, or one SES stamps
/// on the document it assembles — the same catalog this service holds a send's own
/// `Message$Headers` list to.
const HEADERS_SES_WRITES: &[&str] = &[
    // The originator and recipient address fields.
    "From",
    "sender",
    "To",
    "Cc",
    "BCC",
    "Reply-To",
    "Return-Path",
    // The subject, which `Message$Subject` states.
    "Subject",
    // The fields SES stamps on the document it assembles.
    "Date",
    "Message-ID",
    "DKIM-Signature",
    "MIME-Version",
    "Received",
    // The MIME fields an attachment's own members state.
    "Content-Type",
    "Content-Disposition",
    "Content-ID",
    "Content-Transfer-Encoding",
    "Content-Description",
];

/// Headers the SENDER puts on the message, which a dimension may be read from.
const SENDERS_OWN_HEADERS: &[&str] = &[
    "X-Campaign-Id",
    "X-SES-MESSAGE-TAGS",
    "x-cohort",
    // A name that merely STARTS with one SES writes is the sender's own, because a header
    // name is a whole field name and not a prefix.
    "From-Campaign",
    "Subjective",
];

/// Every value `DimensionValueSource` binds
/// (`smithy_query(query="shape",shape="DimensionValueSource")`).
const DIMENSION_VALUE_SOURCES: [&str; 3] = ["MESSAGE_TAG", "EMAIL_HEADER", "LINK_TAG"];

/// One `CloudWatchDimensionConfiguration`: all three members, each of which the shape
/// requires (`smithy_query(query="shape",shape="CloudWatchDimensionConfiguration")`).
fn dimension(name: &str, source: &str) -> Value {
    json!({
        "DimensionName": name,
        "DimensionValueSource": source,
        "DefaultDimensionValue": "none",
    })
}

/// An `EventDestinationDefinition` publishing to CloudWatch under `declared`.
fn definition(declared: Vec<Value>) -> Value {
    json!({
        "Enabled": true,
        "MatchingEventTypes": ["SEND"],
        "CloudWatchDestination": {"DimensionConfigurations": declared},
    })
}

/// The one legal dimension the destination an update addresses was created with.
fn held_dimensions() -> Vec<Value> {
    vec![dimension("campaign", "MESSAGE_TAG")]
}

/// How this service words the refusal of a dimension read from a header Amazon SES writes
/// itself: fixed text carrying the header name as the request spelled it.
fn refusal(name: &str) -> String {
    format!("Email header <{name}> is not allowed to be used as a CloudWatch dimension source.")
}

/// The dimension configurations the set reports for the destination named `name`, or an
/// empty list when it reports no such destination.
async fn reported_dimensions(ses: &Ses, set: &str, name: &str) -> Vec<Value> {
    reported_destination(ses, set, name)
        .await
        .and_then(|destination| {
            destination
                .pointer("/CloudWatchDestination/DimensionConfigurations")
                .and_then(Value::as_array)
                .cloned()
        })
        .unwrap_or_default()
}

/// Assert `refused` is the modelled refusal worded `message`.
fn assert_refused(case: &str, refused: &Reply, message: &str) {
    assert_eq!(
        refused.status, 400,
        "case {case:?}: expected HTTP 400, got {} {:?}",
        refused.status,
        refused.message()
    );
    assert_eq!(
        refused.error_code(),
        "BadRequestException",
        "case {case:?}: expected BadRequestException, got {:?}",
        refused.error_code()
    );
    assert_eq!(
        refused.message(),
        message,
        "case {case:?}: expected the refusal to be worded {message:?}, got {:?}",
        refused.message()
    );
}

#[tokio::test]
async fn a_dimension_read_from_a_header_ses_writes_itself_is_refused_and_stores_nothing() {
    for header in HEADERS_SES_WRITES {
        // The rows span where the offending entry sits and how many entries the declaration
        // carries, so the answer depends on neither.
        let placements: [(&str, Vec<Value>); 3] = [
            (
                "the only dimension",
                vec![dimension(header, "EMAIL_HEADER")],
            ),
            (
                "the first of several dimensions",
                vec![
                    dimension(header, "EMAIL_HEADER"),
                    dimension("cohort", "MESSAGE_TAG"),
                ],
            ),
            (
                "the last of several dimensions",
                vec![
                    dimension("X-Campaign-Id", "EMAIL_HEADER"),
                    dimension("cohort", "MESSAGE_TAG"),
                    dimension(header, "EMAIL_HEADER"),
                ],
            ),
        ];

        for (placement, declared) in placements {
            let case = format!("{header:?} as {placement}");
            let ses = Ses::new();
            create_set(&ses, SET).await;
            assert_eq!(
                ses.create_destination(SET, "held", definition(held_dimensions()))
                    .await
                    .status,
                200,
                "case {case:?}: the addressed destination must be created first"
            );

            let created = ses
                .create_destination(SET, "new", definition(declared.clone()))
                .await;
            let updated = ses
                .update_destination(SET, "held", definition(declared.clone()))
                .await;

            assert_refused(
                &format!("{case} on the create"),
                &created,
                &refusal(header),
            );
            assert_refused(
                &format!("{case} on the update"),
                &updated,
                &refusal(header),
            );
            // The refused create took no name, and the refused update left the destination
            // it addressed exactly as it was.
            assert_eq!(
                reported_names(&ses, SET).await,
                vec!["held".to_string()],
                "case {case:?}: a refused call must store no destination, got {:?}",
                reported_names(&ses, SET).await
            );
            assert_eq!(
                reported_dimensions(&ses, SET, "held").await,
                held_dimensions(),
                "case {case:?}: a refused update must leave the stored dimensions alone, got \
                 {:?}",
                reported_dimensions(&ses, SET, "held").await
            );
        }
    }
}

#[tokio::test]
async fn the_same_header_name_is_a_dimension_like_any_other_under_another_source() {
    // The rule is about where the dimension is READ from: a name SES writes as a header is
    // a message tag or a link tag like any other, because neither source names a header at
    // all.
    for source in DIMENSION_VALUE_SOURCES
        .into_iter()
        .filter(|source| *source != "EMAIL_HEADER")
    {
        for header in HEADERS_SES_WRITES {
            // One harness per row: a configuration set holds only so many destinations, and
            // what this row asserts is about one destination of its own.
            let ses = Ses::new();
            create_set(&ses, SET).await;
            let case = format!("{header:?} read from {source:?}");
            let declared = vec![dimension(header, source)];
            let created = ses
                .create_destination(SET, header, definition(declared.clone()))
                .await;
            assert_eq!(
                created.status, 200,
                "case {case:?}: expected HTTP 200, got {} {:?}",
                created.status,
                created.message()
            );
            assert_eq!(
                reported_dimensions(&ses, SET, header).await,
                declared,
                "case {case:?}: expected the declaration to be reported whole, got {:?}",
                reported_dimensions(&ses, SET, header).await
            );
        }
    }
}

#[tokio::test]
async fn a_dimension_read_from_the_senders_own_header_is_stored_and_read_back() {
    // The other side of the rule, on both operations: a header the sender puts on the
    // message is a source a dimension is read from, so the destination is created, the
    // update of one lands, and the read reports the declaration whole.
    let ses = Ses::new();
    create_set(&ses, SET).await;
    assert_eq!(
        ses.create_destination(SET, "held", definition(held_dimensions()))
            .await
            .status,
        200,
        "the destination the updates address must be created first"
    );

    for header in SENDERS_OWN_HEADERS {
        let declared = vec![dimension(header, "EMAIL_HEADER")];
        let created = ses
            .create_destination(SET, header, definition(declared.clone()))
            .await;
        assert_eq!(
            created.status, 200,
            "case {header:?} on the create: expected HTTP 200, got {} {:?}",
            created.status,
            created.message()
        );
        assert_eq!(
            reported_dimensions(&ses, SET, header).await,
            declared,
            "case {header:?} on the create: expected the declaration to be reported whole, got \
             {:?}",
            reported_dimensions(&ses, SET, header).await
        );

        let updated = ses
            .update_destination(SET, "held", definition(declared.clone()))
            .await;
        assert_eq!(
            updated.status, 200,
            "case {header:?} on the update: expected HTTP 200, got {} {:?}",
            updated.status,
            updated.message()
        );
        assert_eq!(
            reported_dimensions(&ses, SET, "held").await,
            declared,
            "case {header:?} on the update: expected the declaration to be reported whole, got \
             {:?}",
            reported_dimensions(&ses, SET, "held").await
        );
    }
}
