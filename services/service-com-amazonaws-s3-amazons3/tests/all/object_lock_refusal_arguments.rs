// SPDX-License-Identifier: CC0-1.0

//! WHICH argument an Object Lock refusal names, and in which document class it answers.
//!
//! The rules under test, each asserted over a set of inputs rather than one request:
//!
//! 1. S3's `InvalidArgument` document names the request field it refused in `<ArgumentName>`
//!    and echoes the value that field carried in `<ArgumentValue>` (Amazon S3 API Reference,
//!    *Error responses*): the `<Message>` states the RULE a value broke and reads the same
//!    for every value that breaks it, so the pair is the only part of the refusal that says
//!    WHICH field the caller has to change. A field the request did not send carries no value
//!    to echo, so such a refusal names the field and writes no value for it.
//!    * A default retention period whose COUNT is not positive names the `Days` or the
//!      `Years` member the count arrived in and echoes that count (`DefaultRetention$Days` /
//!      `$Years`, which `EventHoldDuration` states its own duration in too).
//!    * A half-stated retention PAIR names the member of the pair that is ABSENT — the field
//!      the caller has to add.
//!    * A member only SSE-KMS has, sent without that encryption, names the
//!      `x-amz-server-side-encryption` header the caller has to add or to change.
//!    * `x-amz-bypass-governance-retention` on a bucket with no Object Lock names that
//!      header.
//! 2. WHICH refusal class a half-stated retention earns follows the form it arrived in: in a
//!    request DOCUMENT it is a document the published schema does not accept, which is
//!    `MalformedXML` under that code's own fixed published sentence, while the same pair
//!    carried in an object write's HEADERS is a bad argument, because a header is part of no
//!    schema.
//!
//! The rows differ along what the rules generalise over: which member carried the refused
//! count and in which container, which half of the retention pair the request left out, which
//! write carried the half-stated pair (`PutObject`, `CopyObject` and `CreateMultipartUpload`,
//! each of which binds the pair), and which call carried the governance bypass.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the
//! wire behaviour — status, code, message and the `<ArgumentName>` / `<ArgumentValue>` pair.

use service_com_amazonaws_s3_amazons3::state::{
    content_md5, BYPASS_GOVERNANCE_RETENTION_HEADER,
    BYPASS_GOVERNANCE_RETENTION_WITHOUT_LOCK_MESSAGE, COMPLIANCE_RETENTION_MODE,
    DEFAULT_RETENTION_PERIOD_NOT_POSITIVE_MESSAGE, GOVERNANCE_RETENTION_MODE,
    INVALID_ARGUMENT_CODE, INVALID_ARGUMENT_STATUS, INVALID_REQUEST_CODE,
    KMS_KEY_WITHOUT_ENCRYPTION_HEADER_MESSAGE, MALFORMED_XML_CODE, MALFORMED_XML_MESSAGE,
    MALFORMED_XML_STATUS, OBJECT_LOCK_CONFIGURATION_MISSING_MESSAGE, OBJECT_LOCK_ENABLED_STATUS,
    OBJECT_LOCK_MODE_HEADER, OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER, SERVER_SIDE_ENCRYPTION_HEADER,
};
use super::bucket_lifecycle::{router, send, Answer};
use super::bucket_object_lock_configuration::{
    configuration_payload, put_object_lock_configuration,
};
use super::kms_key_references::{copy_object, create_multipart_upload};
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};
use super::object_legal_hold::lock_enabled_bucket;
use super::object_retention::{now_seconds, put_object_retention, retention_payload, ONE_HOUR};

/// The bytes every write in this suite carries.
const PAYLOAD: &[u8] = b"argument-named-payload";

/// The XML namespace every request document of this service carries.
const XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// `seconds` spelled the way the wire carries a `date-time` — the format
/// `ObjectLockRetainUntilDate` is bound in.
fn iso8601(seconds: i64) -> String {
    ::aws_smithy_types::DateTime::from_secs(seconds)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .expect("the test's own instant must render as an ISO8601 date-time")
}

/// Assert that `answer` is the `InvalidArgument` naming `argument`, carrying `value` for it
/// (`None` for a field the request did not send) and `message` as its sentence.
fn assert_names_argument(
    answer: &Answer,
    case: &str,
    argument: &str,
    value: Option<&str>,
    message: &str,
) {
    assert_eq!(
        answer.status,
        INVALID_ARGUMENT_STATUS,
        "case {case:?}: expected HTTP {INVALID_ARGUMENT_STATUS}, got {} with body {:?}",
        answer.status,
        text(answer)
    );
    assert_eq!(
        answer.error_code(),
        INVALID_ARGUMENT_CODE,
        "case {case:?}: expected the code {INVALID_ARGUMENT_CODE:?}, got {:?}",
        answer.error_code()
    );
    assert_eq!(
        answer.element("ArgumentName").as_deref(),
        Some(argument),
        "case {case:?}: the refusal must name the argument {argument:?}, got {:?}",
        answer.element("ArgumentName")
    );
    assert_eq!(
        answer.element("ArgumentValue").as_deref(),
        value,
        "case {case:?}: expected the argument value {value:?}, got {:?}",
        answer.element("ArgumentValue")
    );
    assert_eq!(
        answer.error_message(),
        message,
        "case {case:?}: expected the sentence {message:?}, got {:?}",
        answer.error_message()
    );
}

/// The two elements a retention period is stated in, as restXml writes them — the names S3's
/// `InvalidArgument` document reports as the argument it rejected
/// (`smithy_query(query="shape",shape="DefaultRetention")` reports `Days` and `Years`, and
/// `EventHoldDuration` states its own duration in the same pair).
const DAYS_ELEMENT: &str = "Days";
/// See [`DAYS_ELEMENT`].
const YEARS_ELEMENT: &str = "Years";

/// The `Rule` a configuration carries for a default retention period of `count` in `unit`.
fn period_rule(mode: &str, unit: &str, count: i32) -> String {
    format!(
        "<Rule><DefaultRetention><Mode>{mode}</Mode><{unit}>{count}</{unit}>\
         </DefaultRetention></Rule>"
    )
}

/// The same for a default EVENT HOLD duration of `count` in `unit`, the other period that
/// container carries.
fn event_hold_rule(unit: &str, count: i32) -> String {
    format!(
        "<Rule><DefaultRetention><DefaultEventHold><{unit}>{count}</{unit}>\
         </DefaultEventHold></DefaultRetention></Rule>"
    )
}

/// RULE 1: a default retention period whose count is not positive names the member it arrived
/// in and echoes the count that member carried.
#[tokio::test]
async fn a_default_retention_period_refusal_names_the_member_the_count_arrived_in() {
    let router = router();
    let name = "default-retention-arguments";
    bucket(&router, name).await;

    // (case, the rule the put carries, the member the refusal names, the count it echoes)
    let rows: [(&str, String, &str, &str); 6] = [
        (
            "zero days",
            period_rule(GOVERNANCE_RETENTION_MODE, DAYS_ELEMENT, 0),
            DAYS_ELEMENT,
            "0",
        ),
        (
            "negative days",
            period_rule(GOVERNANCE_RETENTION_MODE, DAYS_ELEMENT, -1),
            DAYS_ELEMENT,
            "-1",
        ),
        (
            "zero years",
            period_rule(COMPLIANCE_RETENTION_MODE, YEARS_ELEMENT, 0),
            YEARS_ELEMENT,
            "0",
        ),
        (
            "negative years",
            period_rule(COMPLIANCE_RETENTION_MODE, YEARS_ELEMENT, -30),
            YEARS_ELEMENT,
            "-30",
        ),
        (
            "an event hold duration of zero days",
            event_hold_rule(DAYS_ELEMENT, 0),
            DAYS_ELEMENT,
            "0",
        ),
        (
            "an event hold duration of negative years",
            event_hold_rule(YEARS_ELEMENT, -2),
            YEARS_ELEMENT,
            "-2",
        ),
    ];
    for (case, rule, argument, value) in rows {
        let refused = put_object_lock_configuration(
            &router,
            name,
            &[],
            &configuration_payload(Some(OBJECT_LOCK_ENABLED_STATUS), Some(&rule)),
        )
        .await;
        assert_names_argument(
            &refused,
            case,
            argument,
            Some(value),
            DEFAULT_RETENTION_PERIOD_NOT_POSITIVE_MESSAGE,
        );
    }
}

/// RULE 2: a `Retention` DOCUMENT stating one half of the mode/date pair does not satisfy the
/// published schema, so it is `MalformedXML` under that code's own fixed sentence.
#[tokio::test]
async fn a_retention_document_that_states_no_period_does_not_validate() {
    let router = router();
    let name = "retention-document-halves";
    lock_enabled_bucket(&router, name).await;
    let written = put_object(&router, name, "half.bin", PAYLOAD, &[]).await;
    assert_eq!(
        written.status,
        200,
        "the version the retention is put on must be written first, got {} with body {:?}",
        written.status,
        text(&written)
    );

    // (case, the Retention container the put carries)
    let rows: [(&str, String); 3] = [
        (
            "a mode with no date to run to",
            retention_payload(Some(GOVERNANCE_RETENTION_MODE), None),
        ),
        (
            "a date with no mode to run in",
            retention_payload(None, Some(now_seconds() + ONE_HOUR)),
        ),
        (
            "a compliance mode with no date to run to",
            retention_payload(Some(COMPLIANCE_RETENTION_MODE), None),
        ),
    ];
    for (case, payload) in rows {
        let refused = put_object_retention(&router, name, "half.bin", "", &[], &payload).await;
        assert_eq!(
            refused.status,
            MALFORMED_XML_STATUS,
            "case {case:?}: expected HTTP {MALFORMED_XML_STATUS}, got {} with body {:?}",
            refused.status,
            text(&refused)
        );
        assert_eq!(
            refused.error_code(),
            MALFORMED_XML_CODE,
            "case {case:?}: expected the code {MALFORMED_XML_CODE:?}, got {:?}",
            refused.error_code()
        );
        assert_eq!(
            refused.error_message(),
            MALFORMED_XML_MESSAGE,
            "case {case:?}: expected the published sentence, got {:?}",
            refused.error_message()
        );
        // Nothing is written: the version carries no retention afterwards, which a read of
        // the object reports as no mode and no date at all.
        let read = get_object(&router, name, "half.bin", "", &[]).await;
        assert_eq!(
            (
                read.header(OBJECT_LOCK_MODE_HEADER),
                read.header(OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER)
            ),
            (None, None),
            "case {case:?}: a refused document must leave the version unlocked, got {:?}",
            read.header(OBJECT_LOCK_MODE_HEADER)
        );
    }
}

/// RULE 2 (the other side): a `Retention` container that states NO period at all names
/// nothing the published schema rejects — every member it carries is one the schema declares —
/// so it is SERVED and takes the version's retention away, where the HALF-stated container
/// above is refused for the document.
#[tokio::test]
async fn a_retention_container_stating_no_period_takes_the_retention_away() {
    let router = router();
    let name = "retention-no-document";
    lock_enabled_bucket(&router, name).await;
    let written = put_object(&router, name, "unlocked.bin", PAYLOAD, &[]).await;
    assert_eq!(
        written.status,
        200,
        "the version the retention is put on must be written first, got {} with body {:?}",
        written.status,
        text(&written)
    );
    // A retention IS in force first, so what the call below leaves behind can be read.
    let placed = put_object_retention(
        &router,
        name,
        "unlocked.bin",
        "",
        &[],
        &retention_payload(
            Some(GOVERNANCE_RETENTION_MODE),
            Some(now_seconds() + ONE_HOUR),
        ),
    )
    .await;
    assert_eq!(
        placed.status,
        200,
        "the retention must be placed first, got {} with body {:?}",
        placed.status,
        text(&placed)
    );

    let served = put_object_retention(
        &router,
        name,
        "unlocked.bin",
        "",
        // Taking a GOVERNANCE retention away leaves the version protected less than it is
        // now, which is the privileged override
        // (`PutObjectRetentionRequest$BypassGovernanceRetention`).
        &[("x-amz-bypass-governance-retention", "true")],
        &retention_payload(None, None),
    )
    .await;
    assert_eq!(
        served.status,
        200,
        "a container stating no period must be served, got {} with body {:?}",
        served.status,
        text(&served)
    );
    let read = get_object(&router, name, "unlocked.bin", "", &[]).await;
    assert_eq!(
        (
            read.header(OBJECT_LOCK_MODE_HEADER),
            read.header(OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER)
        ),
        (None, None),
        "the served call must leave the version with no retention, got {:?}",
        read.header(OBJECT_LOCK_MODE_HEADER)
    );
}

/// RULE 2 (the order): a container stating one HALF of the pair is refused for the DOCUMENT
/// wherever it was sent — before the addressed bucket's own Object Lock configuration is
/// consulted — while a container stating neither member reaches that configuration's own
/// refusal (recorded order).
#[tokio::test]
async fn a_retention_document_is_judged_against_the_bucket_in_the_recorded_order() {
    let router = router();
    let name = "retention-document-no-lock";
    bucket(&router, name).await;
    let written = put_object(&router, name, "plain.bin", PAYLOAD, &[]).await;
    assert_eq!(
        written.status,
        200,
        "the version the retention is put on must be written first, got {} with body {:?}",
        written.status,
        text(&written)
    );

    // (case, the container the put carries, the code and sentence it earns)
    let rows: [(&str, String, &str, &str); 3] = [
        (
            "a mode with no date to run to",
            retention_payload(Some(GOVERNANCE_RETENTION_MODE), None),
            MALFORMED_XML_CODE,
            MALFORMED_XML_MESSAGE,
        ),
        (
            "a date with no mode to run in",
            retention_payload(None, Some(now_seconds() + ONE_HOUR)),
            MALFORMED_XML_CODE,
            MALFORMED_XML_MESSAGE,
        ),
        (
            "a container stating neither member of the period",
            retention_payload(None, None),
            INVALID_REQUEST_CODE,
            OBJECT_LOCK_CONFIGURATION_MISSING_MESSAGE,
        ),
    ];
    for (case, payload, code, message) in rows {
        let refused = put_object_retention(&router, name, "plain.bin", "", &[], &payload).await;
        assert_eq!(
            refused.status,
            MALFORMED_XML_STATUS,
            "case {case:?}: expected HTTP {MALFORMED_XML_STATUS}, got {} with body {:?}",
            refused.status,
            text(&refused)
        );
        assert_eq!(
            refused.error_code(),
            code,
            "case {case:?}: expected the code {code:?}, got {:?}",
            refused.error_code()
        );
        assert_eq!(
            refused.error_message(),
            message,
            "case {case:?}: expected the sentence {message:?}, got {:?}",
            refused.error_message()
        );
    }
}

/// RULE 1: the same half-stated pair carried in an object write's HEADERS is a bad argument,
/// named by the header that is ABSENT.
#[tokio::test]
async fn a_half_stated_retention_header_pair_names_the_header_that_is_absent() {
    let router = router();
    let name = "retention-header-halves";
    lock_enabled_bucket(&router, name).await;
    let source = put_object(&router, name, "source.bin", PAYLOAD, &[]).await;
    assert_eq!(
        source.status,
        200,
        "the copy source must be written first, got {} with body {:?}",
        source.status,
        text(&source)
    );
    let until = iso8601(now_seconds() + ONE_HOUR);
    let digest = content_md5(PAYLOAD);
    let message = service_com_amazonaws_s3_amazons3::state::retention_pair_required_message(
        OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER,
        OBJECT_LOCK_MODE_HEADER,
    );

    // (the half the write DOES send, the header the refusal names)
    let halves: [(Vec<(&str, &str)>, &str); 2] = [
        (
            vec![(OBJECT_LOCK_MODE_HEADER, GOVERNANCE_RETENTION_MODE)],
            OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER,
        ),
        (
            vec![(OBJECT_LOCK_RETAIN_UNTIL_DATE_HEADER, until.as_str())],
            OBJECT_LOCK_MODE_HEADER,
        ),
    ];
    for (sent, absent) in halves {
        let mut put_headers: Vec<(&str, &str)> = vec![("content-md5", digest.as_str())];
        put_headers.extend_from_slice(&sent);
        for (operation, answer) in [
            (
                "PutObject",
                put_object(&router, name, "written.bin", PAYLOAD, &put_headers).await,
            ),
            (
                "CopyObject",
                copy_object(
                    &router,
                    name,
                    "copied.bin",
                    &format!("/{name}/source.bin"),
                    &sent,
                )
                .await,
            ),
            (
                "CreateMultipartUpload",
                create_multipart_upload(&router, name, "assembled.bin", &sent).await,
            ),
        ] {
            assert_names_argument(
                &answer,
                &format!("{operation} sending only {:?}", sent[0].0),
                absent,
                None,
                &message,
            );
        }
    }
}

/// One row of the SSE-KMS table: the case, the headers the write sends, and the algorithm the
/// refusal echoes.
type EncryptionRow = (
    &'static str,
    Vec<(&'static str, &'static str)>,
    Option<&'static str>,
);

/// RULE 1: a member only SSE-KMS has, sent with no SSE-KMS algorithm beside it, names the
/// `x-amz-server-side-encryption` header — the one the caller has to add or to change — on
/// every write that binds those members.
#[tokio::test]
async fn an_sse_kms_only_member_refusal_names_the_encryption_header() {
    let router = router();
    let name = "kms-only-member-arguments";
    bucket(&router, name).await;
    let source = put_object(&router, name, "source.bin", PAYLOAD, &[]).await;
    assert_eq!(
        source.status,
        200,
        "the copy source must be written first, got {} with body {:?}",
        source.status,
        text(&source)
    );

    // (case, the headers the write sends, the algorithm the refusal echoes) — a write naming
    // NO algorithm has none to echo, and one naming an algorithm that is not an SSE-KMS one
    // has the value the caller must change.
    let rows: [EncryptionRow; 3] = [
        (
            "a KMS key id with no encryption header",
            vec![(
                "x-amz-server-side-encryption-aws-kms-key-id",
                "alias/aws/s3",
            )],
            None,
        ),
        (
            "an encryption context with no encryption header",
            vec![("x-amz-server-side-encryption-context", "e30=")],
            None,
        ),
        (
            "an S3 Bucket Key beside an algorithm that is not an SSE-KMS one",
            vec![
                ("x-amz-server-side-encryption-bucket-key-enabled", "true"),
                (SERVER_SIDE_ENCRYPTION_HEADER, "AES256"),
            ],
            Some("AES256"),
        ),
    ];
    for (case, sent, echoed) in rows {
        for (operation, answer) in [
            (
                "PutObject",
                put_object(&router, name, "written.bin", PAYLOAD, &sent).await,
            ),
            (
                "CopyObject",
                copy_object(
                    &router,
                    name,
                    "copied.bin",
                    &format!("/{name}/source.bin"),
                    &sent,
                )
                .await,
            ),
            (
                "CreateMultipartUpload",
                create_multipart_upload(&router, name, "assembled.bin", &sent).await,
            ),
        ] {
            let case = format!("{operation} sending {case}");
            assert_names_argument(
                &answer,
                &case,
                SERVER_SIDE_ENCRYPTION_HEADER,
                echoed,
                KMS_KEY_WITHOUT_ENCRYPTION_HEADER_MESSAGE,
            );
        }
    }
}

/// RULE 1: `x-amz-bypass-governance-retention` asked of a bucket that has no Object Lock
/// names that header, and nothing is removed.
#[tokio::test]
async fn a_governance_bypass_without_object_lock_names_the_header_and_removes_nothing() {
    let router = router();
    let name = "bypass-without-lock";
    bucket(&router, name).await;
    let written = put_object(&router, name, "kept.bin", PAYLOAD, &[]).await;
    assert_eq!(
        written.status,
        200,
        "the object the delete addresses must be written first, got {} with body {:?}",
        written.status,
        text(&written)
    );

    // (case, the method, the request line, the document it carries) — the two calls of this
    // service that bind the field.
    let calls: [(&str, &str, String, String); 2] = [
        (
            "DeleteObject",
            "DELETE",
            format!("/{name}/kept.bin"),
            String::new(),
        ),
        (
            "DeleteObjects",
            "POST",
            format!("/{name}?delete"),
            format!("<Delete xmlns=\"{XMLNS}\"><Object><Key>kept.bin</Key></Object></Delete>"),
        ),
    ];
    for (case, method, uri, body) in calls {
        let refused = send(
            &router,
            method,
            &uri,
            &[(BYPASS_GOVERNANCE_RETENTION_HEADER, "true")],
            &body,
        )
        .await;
        assert_names_argument(
            &refused,
            case,
            BYPASS_GOVERNANCE_RETENTION_HEADER,
            None,
            BYPASS_GOVERNANCE_RETENTION_WITHOUT_LOCK_MESSAGE,
        );
        assert_eq!(
            refused.header("content-type").as_deref(),
            Some("application/xml"),
            "case {case:?}: the refusal document must describe itself as XML, got {:?}",
            refused.header("content-type")
        );
        let read = get_object(&router, name, "kept.bin", "", &[]).await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: a refused delete must remove nothing, got {} for the object with \
             body {:?}",
            read.status,
            text(&read)
        );
    }
}
