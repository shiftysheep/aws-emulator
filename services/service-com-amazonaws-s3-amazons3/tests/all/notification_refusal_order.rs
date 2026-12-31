// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ORDER in which `PutBucketNotificationConfiguration` reports what is
//! wrong with a container, and for the two values whose judgement this suite is the first to
//! pin: the length of a configuration's `Id`, and a destination reference against the ARN form
//! its member publishes.
//!
//! The rules under test, each stated over the class rather than over one request:
//!
//! * A document that does not validate against the published schema is refused as that, whatever
//!   the configuration parsed out of it says — a key filter's `S3Key` that names no
//!   `FilterRule` is such a document.
//! * A container is judged ONE CONFIGURATION AT A TIME, in document order, and within one
//!   configuration in this order: the `Id`'s length, the destination reference, the `Events`,
//!   and then a key filter carrying two rules of one kind. What is about the container rather
//!   than about one configuration follows: one `Id` used twice, and last a rule `Name` that is
//!   no `FilterRuleName` in any case.
//! * A destination reference no ARN can be read out of is refused with the fixed
//!   "could not be parsed" sentence; one that IS written as an ARN and does not satisfy the form
//!   its member publishes is refused by QUOTING that form.
//! * An `Id` past the published limit on its length is refused as the argument it is, in a
//!   sentence stating that limit and with the `<ArgumentName>` / `<ArgumentValue>` pair naming
//!   the member and echoing the identifier as sent.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour a client sees: status, code, message and the error document's own members.

use service_com_amazonaws_s3_amazons3::state::{
    MALFORMED_XML_MESSAGE, MAX_NOTIFICATION_ID_CHARS, QUEUE_ARN_PATTERN,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{create_bucket, router, send, Answer};

/// The XML namespace a client's S3 payload carries.
const XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// A queue of this emulator's account, in the form the `Queue` member publishes.
const QUEUE_ARN: &str = "arn:aws:sqs:us-east-1:123456789012:object-events";

/// An event the published `Event` set does not carry, and one it does.
const UNPUBLISHED_EVENT: &str = "s3:ObjectCreated:Rename";
const PUBLISHED_EVENT: &str = "s3:ObjectCreated:Put";

/// `PUT /<bucket>?notification` — `PutBucketNotificationConfiguration`, with `document` as the
/// payload.
async fn put_notification(
    router: &MultiServiceRouter,
    bucket: &str,
    document: &str,
) -> Answer {
    send(
        router,
        "PUT",
        &format!("/{bucket}?notification"),
        &[],
        document,
    )
    .await
}

/// The `NotificationConfiguration` document carrying `configurations`.
fn document(configurations: &[String]) -> String {
    format!(
        "<NotificationConfiguration xmlns=\"{XMLNS}\">{}</NotificationConfiguration>",
        configurations.join("")
    )
}

/// One `QueueConfiguration`: an id (when `id` names one), the queue reference, every event in
/// `events`, and a key filter of every rule in `rules` (none at all when `rules` is empty).
fn queue_configuration(
    id: Option<&str>,
    arn: &str,
    events: &[&str],
    rules: &[(&str, &str)],
) -> String {
    let mut body = "<QueueConfiguration>".to_string();
    if let Some(id) = id {
        body.push_str(&format!("<Id>{id}</Id>"));
    }
    body.push_str(&format!("<Queue>{arn}</Queue>"));
    for event in events {
        body.push_str(&format!("<Event>{event}</Event>"));
    }
    if !rules.is_empty() {
        body.push_str("<Filter><S3Key>");
        for (name, value) in rules {
            body.push_str(&format!(
                "<FilterRule><Name>{name}</Name><Value>{value}</Value></FilterRule>"
            ));
        }
        body.push_str("</S3Key></Filter>");
    }
    body.push_str("</QueueConfiguration>");
    body
}

/// Assert that `answer` is HTTP 400 carrying `code`, `message` and the
/// `<ArgumentName>` / `<ArgumentValue>` pair (each `None` where the document carries none).
fn assert_refused(
    case: &str,
    answer: &Answer,
    code: &str,
    message: &str,
    argument: (Option<&str>, Option<&str>),
) {
    let body = String::from_utf8_lossy(&answer.body).into_owned();
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {} with body {body:?}",
        answer.status
    );
    assert_eq!(
        answer.error_code(),
        code,
        "case {case:?}: expected the code {code:?}, got {:?} in {body:?}",
        answer.error_code()
    );
    assert_eq!(
        answer.error_message(),
        message,
        "case {case:?}: expected the sentence {message:?}, got {:?}",
        answer.error_message()
    );
    assert_eq!(
        answer.element("ArgumentName").as_deref(),
        argument.0,
        "case {case:?}: expected the argument name {:?}, got {:?} in {body:?}",
        argument.0,
        answer.element("ArgumentName")
    );
    assert_eq!(
        answer.element("ArgumentValue").as_deref(),
        argument.1,
        "case {case:?}: expected the argument value {:?}, got {:?} in {body:?}",
        argument.1,
        answer.element("ArgumentValue")
    );
}

/// The fixed sentences each class of refusal carries.
const UNSUPPORTED_EVENT: &str = "The event is not supported for notifications";
const DUPLICATE_ID: &str = "Same ID used for multiple configurations. IDs must be unique.";
const UNPARSEABLE_DESTINATION: &str = "The ARN could not be parsed";

/// The sentence a reference that does not satisfy the `Queue` member's own form is refused with:
/// the fixed text followed by that form, quoted whole.
fn quoted_queue_pattern() -> String {
    format!(
        "The ARN failed to satisfy constraint: Member must satisfy regular expression pattern: \
         {QUEUE_ARN_PATTERN}"
    )
}

/// The `Id` one character past the published limit, and the longest one that limit admits.
fn over_long_id() -> String {
    "i".repeat(MAX_NOTIFICATION_ID_CHARS + 1)
}
fn longest_id() -> String {
    "i".repeat(MAX_NOTIFICATION_ID_CHARS)
}

/// One row of the ORDER table: the case, the document it sends, and the refusal it must earn —
/// the code, the sentence and the `<ArgumentName>` / `<ArgumentValue>` pair (each `None` where
/// the document carries none).
struct OrderRow {
    case: &'static str,
    document: String,
    code: &'static str,
    message: String,
    argument: (Option<String>, Option<String>),
}

/// The argument pair of a refusal, from the two halves a row states.
fn pair(name: &str, value: Option<&str>) -> (Option<String>, Option<String>) {
    (Some(name.to_string()), value.map(str::to_string))
}

#[tokio::test]
async fn a_container_breaking_two_rules_is_refused_for_the_one_s3_reports_first() {
    let router = router();
    let bucket = "notification-refusal-order";
    create_bucket(&router, bucket, None, None).await;

    // Every row breaks TWO of the published rules at once, so what it pins is WHICH of the two
    // S3 reports; the rows differ along which pair of rules is broken and along whether the two
    // faults sit in ONE configuration or in two.
    let long_id = over_long_id();
    let rows: Vec<OrderRow> = vec![
        OrderRow {
            case: "an over-long id beside an unpublished event",
            document: document(&[queue_configuration(
                Some(&long_id),
                QUEUE_ARN,
                &[UNPUBLISHED_EVENT],
                &[],
            )]),
            // The `Id`'s length is a rule about that VALUE, so an identifier past it is refused
            // as the argument it is: the sentence states the published limit and the pair names
            // the member and echoes the identifier as sent
            // ([`super::notification_id_length`] drives that rule over its class).
            code: "InvalidArgument",
            message: format!("ID length exceeded allowed limit of {MAX_NOTIFICATION_ID_CHARS}"),
            argument: pair("Id", Some(&long_id)),
        },
        OrderRow {
            case: "a reference outside the member's form beside an unpublished event",
            document: document(&[queue_configuration(
                Some("patterned"),
                "arn:aws:sqs:us-east-1:12345:object-events",
                &[UNPUBLISHED_EVENT],
                &[],
            )]),
            code: "InvalidArgument",
            message: quoted_queue_pattern(),
            argument: pair("Queue", Some("arn:aws:sqs:us-east-1:12345:object-events")),
        },
        OrderRow {
            case: "an unpublished event beside two prefix rules of one filter",
            document: document(&[queue_configuration(
                Some("one-configuration"),
                QUEUE_ARN,
                &[UNPUBLISHED_EVENT],
                &[("prefix", "one/"), ("prefix", "two/")],
            )]),
            code: "InvalidArgument",
            message: UNSUPPORTED_EVENT.to_string(),
            argument: pair("Event", Some(UNPUBLISHED_EVENT)),
        },
        OrderRow {
            // The same two faults in TWO configurations: the first configuration is judged
            // whole before the second is read, so its filter answers rather than the second's
            // event.
            case: "two prefix rules in the first configuration and an unpublished event in the \
                   second",
            document: document(&[
                queue_configuration(
                    Some("filtered"),
                    QUEUE_ARN,
                    &[PUBLISHED_EVENT],
                    &[("prefix", "one/"), ("prefix", "two/")],
                ),
                queue_configuration(
                    Some("evented"),
                    QUEUE_ARN,
                    &[UNPUBLISHED_EVENT],
                    &[("prefix", "three/")],
                ),
            ]),
            code: "InvalidArgument",
            message: "Cannot specify more than one prefix rule in a filter.".to_string(),
            argument: pair("FilterRule.Name", None),
        },
        OrderRow {
            case: "one id used twice beside a rule name that is no FilterRuleName",
            document: document(&[
                queue_configuration(Some("twice"), QUEUE_ARN, &[PUBLISHED_EVENT], &[]),
                queue_configuration(
                    Some("twice"),
                    QUEUE_ARN,
                    &["s3:ObjectRemoved:Delete"],
                    &[("extension", ".json")],
                ),
            ]),
            code: "InvalidArgument",
            message: DUPLICATE_ID.to_string(),
            argument: pair("Id", Some("twice")),
        },
        OrderRow {
            // The EVENT is judged inside each configuration, before the identifiers are
            // compared with each other.
            case: "one id used twice beside an unpublished event",
            document: document(&[
                queue_configuration(Some("shared"), QUEUE_ARN, &[PUBLISHED_EVENT], &[]),
                queue_configuration(Some("shared"), QUEUE_ARN, &[UNPUBLISHED_EVENT], &[]),
            ]),
            code: "InvalidArgument",
            message: UNSUPPORTED_EVENT.to_string(),
            argument: pair("Event", Some(UNPUBLISHED_EVENT)),
        },
        OrderRow {
            // A document the published schema does not admit is refused as that, whatever the
            // configuration parsed out of it says: this one would otherwise be a configuration
            // naming a destination and an event, both of them fine.
            case: "a key filter whose S3Key names no rule at all",
            document: document(&[format!(
                "<QueueConfiguration><Id>empty-filter</Id><Queue>{QUEUE_ARN}</Queue>\
                 <Event>{PUBLISHED_EVENT}</Event><Filter><S3Key></S3Key></Filter>\
                 </QueueConfiguration>"
            )]),
            code: "MalformedXML",
            message: MALFORMED_XML_MESSAGE.to_string(),
            argument: (None, None),
        },
        OrderRow {
            case: "a reference that is no ARN at all beside an unpublished event",
            document: document(&[queue_configuration(
                Some("bare"),
                "object-events",
                &[UNPUBLISHED_EVENT],
                &[],
            )]),
            code: "InvalidArgument",
            message: UNPARSEABLE_DESTINATION.to_string(),
            argument: pair("Queue", Some("object-events")),
        },
    ];

    for row in rows {
        let refused = put_notification(&router, bucket, &row.document).await;
        assert_refused(
            row.case,
            &refused,
            row.code,
            &row.message,
            (row.argument.0.as_deref(), row.argument.1.as_deref()),
        );
    }

    // Nothing above was recorded: the bucket still has no event notifications configured, which
    // a read reports as the empty container.
    let read = send(&router, "GET", &format!("/{bucket}?notification"), &[], "").await;
    let reported = String::from_utf8_lossy(&read.body).into_owned();
    assert!(
        !reported.contains("<QueueConfiguration>"),
        "every refusal must leave the bucket with no configuration, got {reported:?}"
    );
}

#[tokio::test]
async fn a_queue_reference_is_judged_against_the_form_its_member_publishes() {
    let router = router();

    // (case, the reference, the sentence the refusal carries — `None` for one the member
    // admits). The rows differ along HOW the value stands to the published form: a name at the
    // longest the form admits and one character past it, an account field that is not twelve
    // digits, a name carrying a character the form's alphabet does not, and a value no ARN can
    // be read out of at all.
    let at_the_bound = format!("arn:aws:sqs:us-east-1:123456789012:{}", "q".repeat(80));
    let past_the_bound = format!("arn:aws:sqs:us-east-1:123456789012:{}", "q".repeat(81));
    let quoted = quoted_queue_pattern();
    let rows: Vec<(&str, &str, Option<&str>)> = vec![
        ("a queue name of letters and hyphens", QUEUE_ARN, None),
        (
            "a queue name carrying an underscore",
            "arn:aws:sqs:us-east-1:123456789012:object_events",
            None,
        ),
        ("a queue name at the published length bound", &at_the_bound, None),
        (
            "a queue name one character past that bound",
            &past_the_bound,
            Some(&quoted),
        ),
        (
            "an account field that is not twelve digits",
            "arn:aws:sqs:us-east-1:12345:object-events",
            Some(&quoted),
        ),
        (
            "a queue name carrying a character the form does not admit",
            "arn:aws:sqs:us-east-1:123456789012:object.events",
            Some(&quoted),
        ),
        (
            "a reference with fewer fields than an ARN has",
            "arn:aws:sqs:object-events",
            Some(UNPARSEABLE_DESTINATION),
        ),
    ];

    for (index, (case, arn, refused)) in rows.into_iter().enumerate() {
        let bucket = format!("notification-queue-form-{index}");
        create_bucket(&router, &bucket, None, None).await;
        let body = document(&[queue_configuration(
            Some("formed"),
            arn,
            &[PUBLISHED_EVENT],
            &[("prefix", "incoming/")],
        )]);
        // The destinations themselves are resolved against the services that own them, which
        // this suite is not about: the puts it expects to succeed skip that resolution.
        let answer = send(
            &router,
            "PUT",
            &format!("/{bucket}?notification"),
            &[("x-amz-skip-destination-validation", "true")],
            &body,
        )
        .await;
        match refused {
            None => assert_eq!(
                answer.status,
                200,
                "case {case:?}: the reference must be admitted, got {} with body {:?}",
                answer.status,
                String::from_utf8_lossy(&answer.body)
            ),
            Some(message) => assert_refused(
                case,
                &answer,
                "InvalidArgument",
                message,
                (Some("Queue"), Some(arn)),
            ),
        }
    }
}

#[tokio::test]
async fn an_id_at_the_published_limit_is_stored_and_one_past_it_is_refused() {
    let router = router();
    let bucket = "notification-id-length";
    create_bucket(&router, bucket, None, None).await;

    // The longest identifier the limit admits is stored …
    let longest = longest_id();
    let accepted = put_notification(
        &router,
        bucket,
        &document(&[queue_configuration(
            Some(&longest),
            QUEUE_ARN,
            &[PUBLISHED_EVENT],
            &[("prefix", "incoming/")],
        )]),
    )
    .await;
    assert_eq!(
        accepted.status,
        200,
        "an id of exactly {MAX_NOTIFICATION_ID_CHARS} characters must be stored, got {} with \
         body {:?}",
        accepted.status,
        String::from_utf8_lossy(&accepted.body)
    );

    // … and every identifier past it is refused as the ARGUMENT it is, in a sentence stating
    // the published limit and with the pair naming the member and echoing the identifier as
    // sent. The rows differ along what the rule generalises over: how far past the limit the
    // identifier is, and whether its characters are one byte each or several — the limit is
    // stated in CHARACTERS, so a multi-byte identifier is judged by the same count.
    let widths: [(&str, String); 4] = [
        (
            "one character past the published limit",
            over_long_id(),
        ),
        (
            "far past the published limit",
            "i".repeat(MAX_NOTIFICATION_ID_CHARS * 2),
        ),
        (
            "one multi-byte character past the published limit",
            "é".repeat(MAX_NOTIFICATION_ID_CHARS + 1),
        ),
        (
            // The limit counts characters, so an identifier of the admitted COUNT whose
            // characters are several bytes each is still past no limit — this row is the one
            // that would pass were the count taken in bytes, and it is asserted as accepted
            // below rather than here.
            "the admitted count of multi-byte characters",
            "é".repeat(MAX_NOTIFICATION_ID_CHARS),
        ),
    ];
    for (case, id) in &widths {
        let refused = put_notification(
            &router,
            bucket,
            &document(&[queue_configuration(
                Some(id),
                QUEUE_ARN,
                &[PUBLISHED_EVENT],
                &[("prefix", "incoming/")],
            )]),
        )
        .await;
        match id.chars().count() > MAX_NOTIFICATION_ID_CHARS {
            true => assert_refused(
                case,
                &refused,
                "InvalidArgument",
                &format!("ID length exceeded allowed limit of {MAX_NOTIFICATION_ID_CHARS}"),
                (Some("Id"), Some(id)),
            ),
            false => assert_eq!(
                refused.status,
                200,
                "case {case:?}: an id of {} characters is within the published limit and must \
                 be stored, got {} with body {:?}",
                id.chars().count(),
                refused.status,
                String::from_utf8_lossy(&refused.body)
            ),
        }
    }

    // The refused puts changed nothing: the configuration the bucket carries is the one the
    // last accepted put recorded.
    let read = send(&router, "GET", &format!("/{bucket}?notification"), &[], "").await;
    let reported = String::from_utf8_lossy(&read.body).into_owned();
    let last_accepted = "é".repeat(MAX_NOTIFICATION_ID_CHARS);
    assert!(
        reported.contains(&format!("<Id>{last_accepted}</Id>")),
        "a refused put must leave the stored configuration as it was, got {reported:?}"
    );
}
