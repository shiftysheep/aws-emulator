// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what S3's `MethodNotAllowed` document says about a request whose method
//! the addressed sub-resource serves no operation on, and for WHEN it says it.
//!
//! The code and the sentence of that document are fixed for the class, so the `<Method>` /
//! `<ResourceType>` pair is the whole of what tells a client which of the two to change. The
//! rules this suite pins:
//!
//! * the `<ResourceType>` is S3's own token for the addressed RESOURCE — its name in upper case
//!   with its words separated by `_`, whatever the query key that selects it spells the boundary
//!   between those words as, and S3's name for the resource where it is not the key's (`?logging`
//!   addresses the bucket's logging status, `?retention` an object's Object Lock retention);
//! * the method is judged AFTER the request's own parameters: a `versionId` stated at an address
//!   no operation reads one at — a method the sub-resource binds no call under — is refused
//!   `InvalidArgument` for that parameter rather than for the method.
//!
//! Every row drives a real HTTP request through the router (the harness, the bucket and the
//! object builder are the ones [`super::bucket_lifecycle`], [`super::bucket_replication`] and
//! [`super::object_and_tagging_roundtrip`] already own), and the expected token is written out
//! here rather than read from the crate, so what is pinned is the wire text a client branches on.

use super::bucket_lifecycle::{router, send};
use super::bucket_replication::versioned_bucket;
use super::object_and_tagging_roundtrip::{put_object, text};

/// The bucket every row is addressed under.
const BUCKET: &str = "method-not-allowed-resource-types";

/// The bucket the ordering rows are addressed under, so neither test depends on what the other
/// wrote.
const ORDER_BUCKET: &str = "method-not-allowed-refusal-order";

/// The key the object-addressed rows name.
const KEY: &str = "held/subject.bin";

/// The bytes the object is written with: no refusal of this class has anything to do with what
/// the object holds.
const BODY: &[u8] = b"refused";

/// What a method the addressed resource does not serve answers (Amazon S3 "Error responses":
/// `MethodNotAllowed`, HTTP 405).
const METHOD_NOT_ALLOWED: (u16, &str, &str) = (
    405,
    "MethodNotAllowed",
    "The specified method is not allowed against this resource.",
);

/// What a `versionId` stated at an address no operation reads one at answers instead.
const VERSION_ID_NOT_ACCEPTED: (u16, &str, &str) = (
    400,
    "InvalidArgument",
    "This operation does not accept a version-id.",
);

/// A token of the shape S3 issues version ids in, which the rows that state one carry: the
/// parameter is refused for being stated at all, not for the token it carries.
const VERSION_ID: &str = "3HL4kqtJlcpXroDTDmJ_RGrmHJ1PyFCY";

/// One row of the ordering table: the case name, the method and path the request carries, and
/// the status, code and message it must be refused with.
type OrderRow = (&'static str, &'static str, String, (u16, &'static str, &'static str));

#[tokio::test]
async fn a_refused_method_names_the_addressed_resource_by_its_own_name() {
    let router = router();
    versioned_bucket(&router, BUCKET).await;
    let stored = put_object(&router, BUCKET, KEY, BODY, &[]).await;
    assert_eq!(
        stored.status,
        200,
        "the object must be stored first, got {} with body {:?}",
        stored.status,
        text(&stored)
    );

    // The rows differ along what the rule generalises over: how the query key spells the boundary
    // between the resource's words (one word, a hump, a hyphen, none at all), whether the
    // resource's name is the key's own name, whether a bucket's or an object's resource is
    // addressed, and which method the request used.
    //
    // (case, method, path, the resource the refusal names)
    let rows: [(&str, &str, String, &str); 10] = [
        (
            "a bucket's request payment configuration",
            "DELETE",
            format!("/{BUCKET}?requestPayment"),
            "REQUEST_PAYMENT",
        ),
        (
            "an object's Object Lock retention",
            "DELETE",
            format!("/{BUCKET}/{KEY}?retention"),
            "OBJECT_LOCK_RETENTION",
        ),
        (
            "an object's Object Lock legal hold",
            "DELETE",
            format!("/{BUCKET}/{KEY}?legal-hold"),
            "OBJECT_LOCK_LEGALHOLD",
        ),
        (
            "a bucket's Object Lock configuration",
            "DELETE",
            format!("/{BUCKET}?object-lock"),
            "OBJECT_LOCK_CONFIGURATION",
        ),
        (
            "a bucket's logging status",
            "DELETE",
            format!("/{BUCKET}?logging"),
            "LOGGING_STATUS",
        ),
        (
            "a bucket's policy status, written",
            "PUT",
            format!("/{BUCKET}?policyStatus"),
            "POLICY_STATUS",
        ),
        (
            "a bucket's ownership controls, posted",
            "POST",
            format!("/{BUCKET}?ownershipControls"),
            "OWNERSHIP_CONTROLS",
        ),
        (
            "a bucket's access control list",
            "DELETE",
            format!("/{BUCKET}?acl"),
            "ACL",
        ),
        (
            "a bucket's location",
            "DELETE",
            format!("/{BUCKET}?location"),
            "LOCATION",
        ),
        (
            "an object's torrent",
            "DELETE",
            format!("/{BUCKET}/{KEY}?torrent"),
            "TORRENT",
        ),
    ];

    for (case, method, path, resource) in rows {
        let refused = send(&router, method, &path, &[], "").await;
        let (status, code, message) = METHOD_NOT_ALLOWED;
        assert_eq!(
            (
                refused.status,
                refused.error_code(),
                refused.error_message()
            ),
            (status, code.to_string(), message.to_string()),
            "case {case:?}: expected HTTP {status} {code:?} {message:?}, got {} with body {:?}",
            refused.status,
            text(&refused)
        );
        let expected = (Some(method.to_string()), Some(resource.to_string()));
        assert_eq!(
            (refused.element("Method"), refused.element("ResourceType")),
            expected,
            "case {case:?}: expected the pair {expected:?}, got {:?}/{:?} in {:?}",
            refused.element("Method"),
            refused.element("ResourceType"),
            text(&refused)
        );
    }
}

#[tokio::test]
async fn a_version_id_no_call_of_the_address_reads_is_refused_before_the_method() {
    let router = router();
    versioned_bucket(&router, ORDER_BUCKET).await;
    let stored = put_object(&router, ORDER_BUCKET, KEY, BODY, &[]).await;
    assert_eq!(
        stored.status,
        200,
        "the object must be stored first, got {} with body {:?}",
        stored.status,
        text(&stored)
    );

    // The rows differ along what the rule generalises over: whether the sub-resource has ANY
    // version-addressed call (an object's Object Lock members and access control list do, a
    // torrent does not), whether the request's method is one of the methods it serves, and which
    // resource of the address is selected.
    //
    // (case, method, path, the refusal expected)
    let rows: [OrderRow; 5] = [
        (
            "a DELETE of an object's legal hold, which only GET and PUT serve",
            "DELETE",
            format!("/{ORDER_BUCKET}/{KEY}?legal-hold&versionId={VERSION_ID}"),
            VERSION_ID_NOT_ACCEPTED,
        ),
        (
            "a DELETE of an object's retention",
            "DELETE",
            format!("/{ORDER_BUCKET}/{KEY}?retention&versionId={VERSION_ID}"),
            VERSION_ID_NOT_ACCEPTED,
        ),
        (
            "a DELETE of an object's access control list",
            "DELETE",
            format!("/{ORDER_BUCKET}/{KEY}?acl&versionId={VERSION_ID}"),
            VERSION_ID_NOT_ACCEPTED,
        ),
        (
            "a GET of an object's torrent, which no call addresses by a version",
            "GET",
            format!("/{ORDER_BUCKET}/{KEY}?torrent&versionId={VERSION_ID}"),
            VERSION_ID_NOT_ACCEPTED,
        ),
        (
            "the same DELETE with no version id, which is about the method alone",
            "DELETE",
            format!("/{ORDER_BUCKET}/{KEY}?legal-hold"),
            METHOD_NOT_ALLOWED,
        ),
    ];

    for (case, method, path, (status, code, message)) in rows {
        let refused = send(&router, method, &path, &[], "").await;
        assert_eq!(
            (
                refused.status,
                refused.error_code(),
                refused.error_message()
            ),
            (status, code.to_string(), message.to_string()),
            "case {case:?}: expected HTTP {status} {code:?} {message:?}, got {} with body {:?}",
            refused.status,
            text(&refused)
        );
        if status == VERSION_ID_NOT_ACCEPTED.0 {
            // The sentence names no parameter, so the pair is what tells a client which one to
            // drop: the parameter's name and the token it carried.
            let expected = (
                Some("versionId".to_string()),
                Some(VERSION_ID.to_string()),
            );
            assert_eq!(
                (
                    refused.element("ArgumentName"),
                    refused.element("ArgumentValue")
                ),
                expected,
                "case {case:?}: expected the pair {expected:?}, got {:?}/{:?} in {:?}",
                refused.element("ArgumentName"),
                refused.element("ArgumentValue"),
                text(&refused)
            );
        }
    }
}
