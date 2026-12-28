// SPDX-License-Identifier: CC0-1.0

//! WHAT an ACL write is refused for, and in which order, on a bucket whose Object Ownership
//! setting disables ACLs.
//!
//! Every assertion drives a real HTTP request through the router (the harness the
//! bucket-lifecycle and ACL suites in this crate own), so what is pinned is the wire behaviour
//! a client sees: the status, the `<Code>` and the `<Message>`.
//!
//! The rule under test: "if your bucket uses the bucket owner enforced setting for S3 Object
//! Ownership, ACLs are disabled … Requests to set ACLs or update ACLs fail and return the
//! AccessControlListNotSupported error code" (`PutBucketAcl`'s own documentation) — a
//! precondition of the BUCKET, so it is judged before anything about WHO the ACL the request
//! names grants to: the account a grantee names, the owner a policy claims.
//! What comes BEFORE it is what the request ITSELF states — its document does not validate
//! against the schema the API publishes for an access control policy, there is none where one
//! is required, it names one ACL in two forms at once, it carries a body beside an ACL its
//! headers already name, or its `x-amz-acl` carries a value outside the set the surface
//! accepts — each of which S3 answers as it reads the request, before it reads
//! anything about the bucket that request addressed.
//!
//! So one request can be refused three ways depending on the bucket it is sent to and on what
//! it states, and a client branching on the code must get the one that says what to change.
//!
//! The rows differ along what the rule generalises over: WHICH operation sets the ACL
//! (`PutBucketAcl` and `PutObjectAcl` bind the same forms), what the request states (a canned
//! value outside the set the surface accepts, a grantee naming no account, a policy whose
//! owner is another account, two header forms at once, a document that does not validate in
//! each of the ways one can fail to — a member the published schema requires left out, an
//! element it declares nowhere, a container it names none of, nothing in the container at all —
//! and no document at all), and whether the bucket's ownership setting disables ACLs or leaves
//! them in force.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_s3_amazons3::state::{
    canonical_user_id, ACL_NOT_SUPPORTED_CODE, ACL_NOT_SUPPORTED_MESSAGE, MALFORMED_ACL_CODE,
    MALFORMED_ACL_MESSAGE, MISSING_REQUEST_BODY_CODE, MISSING_REQUEST_BODY_MESSAGE,
};

use super::bucket_lifecycle::{create_bucket, router, send, Answer};
use super::bucket_ownership_controls::put_ownership_controls;
use super::object_and_tagging_roundtrip::{put_object, text};

/// The code and sentence S3 answers a request naming one ACL in BOTH header forms with.
const INVALID_REQUEST: &str = "InvalidRequest";
/// See [`INVALID_REQUEST`] — fixed text naming the two forms.
const BOTH_FORMS_MESSAGE: &str = "Specifying both Canned ACLs and Header Grants is not allowed";

/// The code S3 answers a value it cannot accept in a request field with.
const INVALID_ARGUMENT: &str = "InvalidArgument";

/// The key the object rows set the ACL of.
const KEY: &str = "acl-order/subject.bin";

/// One row: what the request states, the code it earns on a bucket that TAKES ACLs, and the
/// code it earns on a bucket whose ownership setting disables them.
struct Row {
    case: &'static str,
    /// The `x-amz-acl` the request carries, when any.
    canned: Option<&'static str>,
    /// The explicit grant headers it carries, when any.
    grants: Vec<(&'static str, String)>,
    /// The body it carries.
    body: String,
    /// The code and sentence on a bucket whose ACLs are in force.
    enabled: (&'static str, String),
    /// The code and sentence on a bucket whose ACLs are disabled.
    disabled: (&'static str, String),
}

/// The ACL document naming `owner` as the policy's owner and granting `READ` to `grantee`.
fn policy(owner: &str, grantee: &str) -> String {
    format!(
        "<AccessControlPolicy><Owner><ID>{owner}</ID></Owner><AccessControlList><Grant>\
         <Grantee xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
         xsi:type=\"CanonicalUser\"><ID>{grantee}</ID></Grantee><Permission>READ</Permission>\
         </Grant></AccessControlList></AccessControlPolicy>"
    )
}

/// The rows every operation below is driven over.
fn rows() -> Vec<Row> {
    let owner = canonical_user_id();
    let acl_not_supported = (
        ACL_NOT_SUPPORTED_CODE,
        ACL_NOT_SUPPORTED_MESSAGE.to_string(),
    );
    vec![
        // What the REQUEST states: answered before the bucket's posture, so both columns are
        // the same refusal.
        Row {
            case: "an ACL named in both header forms",
            canned: Some("private"),
            grants: vec![(
                "x-amz-grant-read",
                format!("id={}", canonical_user_id()),
            )],
            body: String::new(),
            enabled: (INVALID_REQUEST, BOTH_FORMS_MESSAGE.to_string()),
            disabled: (INVALID_REQUEST, BOTH_FORMS_MESSAGE.to_string()),
        },
        Row {
            case: "a document that does not validate against the published schema",
            canned: None,
            grants: Vec::new(),
            // A `Grant` naming a permission and no grantee: the schema requires both.
            body: format!(
                "<AccessControlPolicy><Owner><ID>{owner}</ID></Owner><AccessControlList>\
                 <Grant><Permission>READ</Permission></Grant></AccessControlList>\
                 </AccessControlPolicy>"
            ),
            enabled: (MALFORMED_ACL_CODE, MALFORMED_ACL_MESSAGE.to_string()),
            disabled: (MALFORMED_ACL_CODE, MALFORMED_ACL_MESSAGE.to_string()),
        },
        Row {
            // A `Grantee` whose kind nothing states: the model makes `Grantee$Type` required
            // and an `@xmlAttribute`, so a document leaving the attribute out is one the
            // published schema cannot read at all — and S3 answers an ACL document it cannot
            // read with the ACL refusal, not with the generic schema one.
            case: "a grantee whose xsi:type the document leaves out",
            canned: None,
            grants: Vec::new(),
            body: format!(
                "<AccessControlPolicy><Owner><ID>{owner}</ID></Owner><AccessControlList>\
                 <Grant><Grantee><ID>{owner}</ID></Grantee><Permission>READ</Permission>\
                 </Grant></AccessControlList></AccessControlPolicy>"
            ),
            enabled: (MALFORMED_ACL_CODE, MALFORMED_ACL_MESSAGE.to_string()),
            disabled: (MALFORMED_ACL_CODE, MALFORMED_ACL_MESSAGE.to_string()),
        },
        Row {
            // An element the published schema declares nowhere: a codec reads it by ignoring
            // it, so the ACL stored would be missing whatever it was meant to carry.
            case: "a document naming an element the published schema does not declare",
            canned: None,
            grants: Vec::new(),
            body: format!(
                "<AccessControlPolicy><Owner><ID>{owner}</ID></Owner><AccessControlList>\
                 <Grant><Grantee xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
                 xsi:type=\"CanonicalUser\"><ID>{owner}</ID></Grantee>\
                 <Permission>READ</Permission><Invented>x</Invented></Grant>\
                 </AccessControlList></AccessControlPolicy>"
            ),
            enabled: (MALFORMED_ACL_CODE, MALFORMED_ACL_MESSAGE.to_string()),
            disabled: (MALFORMED_ACL_CODE, MALFORMED_ACL_MESSAGE.to_string()),
        },
        Row {
            // The two containers the published ACL carries, one of them left out.
            case: "a document naming no access control list at all",
            canned: None,
            grants: Vec::new(),
            body: format!("<AccessControlPolicy><Owner><ID>{owner}</ID></Owner></AccessControlPolicy>"),
            enabled: (MALFORMED_ACL_CODE, MALFORMED_ACL_MESSAGE.to_string()),
            disabled: (MALFORMED_ACL_CODE, MALFORMED_ACL_MESSAGE.to_string()),
        },
        Row {
            case: "a container with neither of them",
            canned: None,
            grants: Vec::new(),
            body: "<AccessControlPolicy></AccessControlPolicy>".to_string(),
            enabled: (MALFORMED_ACL_CODE, MALFORMED_ACL_MESSAGE.to_string()),
            disabled: (MALFORMED_ACL_CODE, MALFORMED_ACL_MESSAGE.to_string()),
        },
        Row {
            // An ACL grants permissions; it does not transfer the resource, so a document
            // naming ANOTHER account as the owner is no access control list for this one —
            // the same refusal, and answered before the bucket's posture like every other
            // statement about the document itself.
            case: "a document whose Owner is another account",
            canned: None,
            grants: Vec::new(),
            body: policy(
                "0000000000000000000000000000000000000000000000000000000000000000",
                &owner,
            ),
            enabled: (MALFORMED_ACL_CODE, MALFORMED_ACL_MESSAGE.to_string()),
            disabled: (MALFORMED_ACL_CODE, MALFORMED_ACL_MESSAGE.to_string()),
        },
        Row {
            case: "no ACL at all",
            canned: None,
            grants: Vec::new(),
            body: String::new(),
            enabled: (
                MISSING_REQUEST_BODY_CODE,
                MISSING_REQUEST_BODY_MESSAGE.to_string(),
            ),
            disabled: (
                MISSING_REQUEST_BODY_CODE,
                MISSING_REQUEST_BODY_MESSAGE.to_string(),
            ),
        },
        Row {
            case: "a canned value the surface does not accept",
            canned: Some("everyone-read"),
            grants: Vec::new(),
            body: String::new(),
            // The VALUE the `x-amz-acl` header carries is a statement the request itself
            // makes, so it is answered as the request is read — before the bucket's posture,
            // which is why both columns are the same refusal.
            enabled: (INVALID_ARGUMENT, String::new()),
            disabled: (INVALID_ARGUMENT, String::new()),
        },
        Row {
            case: "a canned value published in another case",
            // The accepted set is spelled exactly, so a value differing from a published one
            // in its case alone is outside it.
            canned: Some("Private"),
            grants: Vec::new(),
            body: String::new(),
            enabled: (INVALID_ARGUMENT, String::new()),
            disabled: (INVALID_ARGUMENT, String::new()),
        },
        // What the ACL NAMES: a bucket that takes no ACL at all has nothing to say about it,
        // so the posture is what refuses the call there.
        Row {
            case: "a grantee whose id is no canonical user id",
            canned: None,
            grants: Vec::new(),
            body: policy(&owner, "not-a-canonical-user-id"),
            enabled: (INVALID_ARGUMENT, "Invalid id".to_string()),
            disabled: acl_not_supported.clone(),
        },
        Row {
            case: "a grantee naming a group URI of no predefined group",
            canned: None,
            grants: vec![(
                "x-amz-grant-read",
                "uri=http://acs.amazonaws.com/groups/global/NoSuchGroup".to_string(),
            )],
            body: String::new(),
            enabled: (INVALID_ARGUMENT, "Invalid group uri".to_string()),
            disabled: acl_not_supported.clone(),
        },
    ]
}

/// Which call the row is driven through.
#[derive(Clone, Copy)]
enum Write {
    Bucket,
    Object,
}

impl Write {
    fn operation(self) -> &'static str {
        match self {
            Self::Bucket => "PutBucketAcl",
            Self::Object => "PutObjectAcl",
        }
    }
}

/// Send `row` as `write` against `bucket`.
async fn put_acl(router: &MultiServiceRouter, write: Write, bucket: &str, row: &Row) -> Answer {
    let mut headers: Vec<(&str, &str)> = Vec::new();
    if let Some(canned) = row.canned {
        headers.push(("x-amz-acl", canned));
    }
    for (name, value) in &row.grants {
        headers.push((name, value.as_str()));
    }
    let uri = match write {
        Write::Bucket => format!("/{bucket}?acl"),
        Write::Object => format!("/{bucket}/{KEY}?acl"),
    };
    send(router, "PUT", &uri, &headers, &row.body).await
}

/// A bucket whose ownership setting is `ownership`, holding the object the object rows
/// address.
async fn bucket_with(router: &MultiServiceRouter, name: &str, ownership: Option<&str>) {
    let created = create_bucket(router, name, None, None).await;
    assert_eq!(
        created.status, 200,
        "the bucket {name:?} must be created first, got {} with body {:?}",
        created.status,
        text(&created)
    );
    if let Some(ownership) = ownership {
        let set = put_ownership_controls(router, name, &[ownership]).await;
        assert_eq!(
            set.status, 200,
            "the bucket {name:?} must take the ownership setting {ownership:?}, got {} with \
             body {:?}",
            set.status,
            text(&set)
        );
    }
    let written = put_object(router, name, KEY, b"the object whose ACL is set", &[]).await;
    assert_eq!(
        written.status, 200,
        "the bucket {name:?} must hold the object the rows address, got {} with body {:?}",
        written.status,
        text(&written)
    );
}

/// RULE, read along the one member the canned-ACL refusal carries: the refusal of a value
/// outside the accepted set names the request FIELD it was carried in and echoes the value as
/// the request spelled it, whatever the bucket's ownership setting is — so a client is told
/// which header to correct rather than that the bucket takes no ACLs.
///
/// The rows differ along what the rule generalises over: which operation set the ACL, the
/// bucket's ownership posture, and HOW the value fails to be one of the set — a word no row of
/// the published table names, a published value spelled in another case, and one carrying
/// surrounding space.
#[tokio::test]
async fn a_refused_canned_acl_names_the_header_and_echoes_the_value_whatever_the_posture() {
    let router = router();
    bucket_with(&router, "acl-argument-disabled", None).await;
    bucket_with(&router, "acl-argument-enabled", Some("ObjectWriter")).await;

    for write in [Write::Bucket, Write::Object] {
        for bucket in ["acl-argument-disabled", "acl-argument-enabled"] {
            for value in ["everyone-read", "Private", "PUBLIC-READ", " private"] {
                let case = format!("{} on {bucket}: {value:?}", write.operation());
                let answer = put_acl(
                    &router,
                    write,
                    bucket,
                    &Row {
                        case: "a canned value outside the accepted set",
                        canned: Some(value),
                        grants: Vec::new(),
                        body: String::new(),
                        enabled: ("", String::new()),
                        disabled: ("", String::new()),
                    },
                )
                .await;
                assert_eq!(
                    (answer.status, answer.error_code()),
                    (400, INVALID_ARGUMENT.to_string()),
                    "case {case:?}: expected 400 {INVALID_ARGUMENT}, got {} with body {:?}",
                    answer.status,
                    text(&answer)
                );
                let body = text(&answer);
                assert!(
                    body.contains("<ArgumentName>x-amz-acl</ArgumentName>"),
                    "case {case:?}: expected the refused field named, got {body:?}"
                );
                assert!(
                    body.contains(&format!("<ArgumentValue>{value}</ArgumentValue>")),
                    "case {case:?}: expected the value echoed as sent, got {body:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_bucket_that_takes_no_acls_answers_for_that_before_the_acl_the_request_names() {
    let router = router();
    // The two postures: a bucket created with no ownership header at all, which is the
    // enforced default ("by default, `ObjectOwnership` is set to `BucketOwnerEnforced` and
    // ACLs are disabled", `ObjectOwnership`'s own documentation), and one whose ownership
    // setting leaves ACLs in force.
    bucket_with(&router, "acl-order-disabled", None).await;
    bucket_with(&router, "acl-order-enabled", Some("ObjectWriter")).await;

    for write in [Write::Bucket, Write::Object] {
        for row in rows() {
            for (posture, bucket, (code, message)) in [
                (
                    "a bucket whose ACLs are disabled",
                    "acl-order-disabled",
                    &row.disabled,
                ),
                (
                    "a bucket whose ACLs are in force",
                    "acl-order-enabled",
                    &row.enabled,
                ),
            ] {
                let case = format!("{} on {posture}: {}", write.operation(), row.case);
                let answer = put_acl(&router, write, bucket, &row).await;
                assert_eq!(
                    answer.status, 400,
                    "case {case:?}: expected HTTP 400, got {} with body {:?}",
                    answer.status,
                    text(&answer)
                );
                assert_eq!(
                    answer.error_code(),
                    *code,
                    "case {case:?}: expected the {code:?} code, got {:?} with body {:?}",
                    answer.error_code(),
                    text(&answer)
                );
                assert_eq!(
                    &answer.error_message(),
                    message,
                    "case {case:?}: expected the sentence {message:?}, got {:?}",
                    answer.error_message()
                );
            }
        }
    }

    // And an ACL the bucket CAN carry is served where ACLs are in force and refused for the
    // posture where they are not, so the rows above are about the order and not about the
    // call failing either way.
    for (posture, bucket, status, code) in [
        ("a bucket whose ACLs are in force", "acl-order-enabled", 200, ""),
        (
            "a bucket whose ACLs are disabled",
            "acl-order-disabled",
            400,
            ACL_NOT_SUPPORTED_CODE,
        ),
    ] {
        for write in [Write::Bucket, Write::Object] {
            let case = format!("{} on {posture}: the private canned ACL", write.operation());
            let answer = put_acl(
                &router,
                write,
                bucket,
                &Row {
                    case: "the private canned ACL",
                    canned: Some("private"),
                    grants: Vec::new(),
                    body: String::new(),
                    enabled: ("", String::new()),
                    disabled: ("", String::new()),
                },
            )
            .await;
            assert_eq!(
                answer.status, status,
                "case {case:?}: expected HTTP {status}, got {} with body {:?}",
                answer.status,
                text(&answer)
            );
            if !code.is_empty() {
                assert_eq!(
                    answer.error_code(),
                    code,
                    "case {case:?}: expected the {code:?} code, got {:?}",
                    answer.error_code()
                );
            }
        }
    }
}
