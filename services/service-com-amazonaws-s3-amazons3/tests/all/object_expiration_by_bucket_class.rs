// SPDX-License-Identifier: CC0-1.0

//! What an operation that reports the lifecycle-expiration member answers for it, by the CLASS
//! of the bucket that holds the object.
//!
//! `Expiration` is bound to the `x-amz-expiration` response header on every read AND every write
//! of an object (`smithy_query(query="operation",operation="GetObject,HeadObject,PutObject,CopyObject")`
//! reports `Expiration: {httpHeader: "x-amz-expiration"}` on each), and what it carries is "the
//! expiry-date and rule-id key-value pairs providing object expiration information" of the rule in
//! force (`GetObjectOutput$Expiration`). A DIRECTORY bucket runs no such rule — "object expiration
//! information is not returned in directory buckets" (the same member) — and the service says so
//! with the fixed token it states a member it does not implement by, rather than by leaving the
//! header out: a lifecycle-aware client can then tell a bucket class that reports no expiry from an
//! object that no rule expires.
//!
//! RULE: an operation reporting the member for an object in a directory bucket reports that fixed
//! token, and for an object in a general purpose bucket reports what the bucket's own lifecycle
//! configuration dates — nothing at all while no rule in effect expires the object. The answer is
//! the bucket CLASS's, not the calling operation's, so the write that stores the object reports it
//! as the two reads do. What the general purpose side computes from a configuration is pinned over
//! a table of rules by [`super::bucket_lifecycle_configuration`]; what this suite pins is the
//! bucket CLASS the answer is read by, over the write and both reads of an object.
//!
//! The rows differ along what the rule generalises over: the class of the bucket, and — for a
//! directory bucket — which zone it is placed in, so the answer is the class's and not one
//! placement's.

use service_com_amazonaws_s3_amazons3::service::express_session::SESSION_TOKEN_HEADER;
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, Answer};
use super::directory_bucket_sessions_and_appends::directory_bucket;
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};
use super::object_conditional_reads::head_object;

/// The response header the member travels in.
const EXPIRATION_HEADER: &str = "x-amz-expiration";

/// The bytes every object in this suite holds.
const BODY: &[u8] = b"expiration-by-bucket-class";

/// WHICH class of bucket a row reads an object in.
#[derive(Debug, Clone, Copy)]
enum Kind {
    /// A directory bucket placed in the zone its name carries.
    Directory(&'static str),
    /// A general purpose bucket, the control the rule is not one class's.
    GeneralPurpose,
}

/// The session a client takes on a directory bucket, which its data-plane calls act under.
async fn session_token(router: &MultiServiceRouter, name: &str) -> String {
    let vended = send(router, "GET", &format!("/{name}?session"), &[], "").await;
    assert_eq!(
        vended.status,
        200,
        "the session on {name:?} must be vended, got {} with body {:?}",
        vended.status,
        text(&vended)
    );
    vended
        .element("SessionToken")
        .unwrap_or_else(|| panic!("the session on {name:?} must carry a SessionToken"))
}

/// The value `answer` reports for the member.
fn reported(answer: &Answer) -> Option<String> {
    answer.header(EXPIRATION_HEADER)
}

#[tokio::test]
async fn a_read_reports_the_expiration_its_buckets_class_states() {
    let router = router();

    // (the case, the class, the bucket's name, what an operation reporting the member for its
    // object must answer).
    let rows: [(&str, Kind, &str, Option<&str>); 4] = [
        (
            "a directory bucket in one Availability Zone",
            Kind::Directory("use1-az4"),
            "expiry-class-east--use1-az4--x-s3",
            Some(
                service_com_amazonaws_s3_amazons3::state::DIRECTORY_BUCKET_UNIMPLEMENTED_EXPIRATION,
            ),
        ),
        (
            "a directory bucket in another Availability Zone",
            Kind::Directory("use1-az5"),
            "expiry-class-west--use1-az5--x-s3",
            Some(
                service_com_amazonaws_s3_amazons3::state::DIRECTORY_BUCKET_UNIMPLEMENTED_EXPIRATION,
            ),
        ),
        (
            "a general purpose bucket with no lifecycle configuration",
            Kind::GeneralPurpose,
            "expiry-class-general-purpose",
            None,
        ),
        (
            "a second general purpose bucket, so the control is not one bucket's",
            Kind::GeneralPurpose,
            "expiry-class-general-purpose-2",
            None,
        ),
    ];

    for (case, kind, name, expected) in rows {
        let token = match kind {
            Kind::Directory(zone_id) => {
                directory_bucket(&router, name, zone_id).await;
                Some(session_token(&router, name).await)
            }
            Kind::GeneralPurpose => {
                bucket(&router, name).await;
                None
            }
        };
        let under_session: Vec<(&str, &str)> = token
            .iter()
            .map(|token| (SESSION_TOKEN_HEADER, token.as_str()))
            .collect();

        let key = "reports/quarter.bin";
        let written = put_object(&router, name, key, BODY, &under_session).await;
        assert_eq!(
            written.status,
            200,
            "case {case:?}: the object must be written, got {} with body {:?}",
            written.status,
            text(&written)
        );
        // The WRITE reports the same answer its bucket's class states: the member is about the
        // bucket that holds the object, not about the call that asked.
        assert_eq!(
            reported(&written).as_deref(),
            expected,
            "case {case:?}: a write must report {expected:?}, got {:?}",
            reported(&written)
        );

        // Both reads of the object report the one answer its bucket's class states.
        let read = get_object(&router, name, key, "", &under_session).await;
        let headed = head_object(&router, name, key, "", &under_session).await;
        for (reader, answer) in [("GetObject", &read), ("HeadObject", &headed)] {
            assert_eq!(
                answer.status,
                200,
                "case {case:?}/{reader}: the read must be served, got {} with body {:?}",
                answer.status,
                text(answer)
            );
            assert_eq!(
                reported(answer).as_deref(),
                expected,
                "case {case:?}/{reader}: expected {expected:?}, got {:?}",
                reported(answer)
            );
        }
    }
}
