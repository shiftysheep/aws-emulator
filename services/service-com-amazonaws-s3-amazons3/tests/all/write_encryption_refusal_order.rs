// SPDX-License-Identifier: CC0-1.0

//! WHICH of a write's server-side-encryption asks S3 answers for when the request gets more
//! than one of them wrong, and which member states nothing at all.
//!
//! The rule under test, asserted over a table rather than on one request: the encryption
//! members of an object write are judged in ONE order, and a request breaking several of their
//! rules earns exactly one refusal —
//!
//! 1. the CUSTOMER-PROVIDED key it supplied: the key itself, then the algorithm it has to name
//!    for that key to be for anything, then the integrity check the key's digest exists for,
//!    then whether that algorithm is one S3 serves;
//! 2. the encryption CONTEXT's own encoding — "a Base64-encoded string holding a UTF-8 encoded
//!    JSON of additional encryption context key-value pairs"
//!    (`PutObjectRequest$SSEKMSEncryptionContext`), so a value that is not one is answered for
//!    the VALUE before the combination it was sent in;
//! 3. a member naming a value only SSE-KMS has — the KMS key id or that context — stated
//!    without an SSE-KMS algorithm ("this parameter is allowed if and only if `SSEAlgorithm` is
//!    set to `aws:kms` or `aws:kms:dsse`",
//!    `ApplyServerSideEncryptionByDefault$KMSMasterKeyID`);
//! 4. and last the algorithm itself, where it names a method S3 does not implement.
//!
//! And the member that states NOTHING: a header sent with an empty value names no value at all,
//! so it is neither stored nor refused — a write naming an empty KMS key id, an empty context or
//! an empty algorithm is served under the encryption its bucket settles.
//!
//! The rows differ along what the rule generalises over: WHICH PAIR of asks the request gets
//! wrong (every adjacent pair of the order, and each ask alone as the control that the earlier
//! one answering is about the ORDER), which MEMBER carries the fault, and which OPERATION
//! states them — `PutObject`, `CopyObject` and `CreateMultipartUpload` all bind the same seven
//! members, so one order serves the three.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour: the status, the `<Code>`, the `<Message>` and the `<ArgumentName>` /
//! `<ArgumentValue>` pair that says which field the caller has to change.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, Answer};
use super::kms_key_references::{copy_object, create_multipart_upload};
use super::object_and_tagging_roundtrip::{get_object, put_object, text};
use super::object_customer_key_encryption::{bucket_permitting_customer_keys, customer_key};

/// The seven members one write states its encryption in, as the API names them on the wire
/// (`smithy_query(query="operation",operation="PutObject")` reports `ServerSideEncryption`,
/// `SSEKMSKeyId`, `SSEKMSEncryptionContext`, `BucketKeyEnabled`, `SSECustomerAlgorithm`,
/// `SSECustomerKey` and `SSECustomerKeyMD5` as `@httpHeader` members of its input).
const SSE_HEADER: &str = "x-amz-server-side-encryption";
const KMS_KEY_HEADER: &str = "x-amz-server-side-encryption-aws-kms-key-id";
const CONTEXT_HEADER: &str = "x-amz-server-side-encryption-context";
const CUSTOMER_ALGORITHM_HEADER: &str = "x-amz-server-side-encryption-customer-algorithm";
const CUSTOMER_KEY_HEADER: &str = "x-amz-server-side-encryption-customer-key";
const CUSTOMER_KEY_MD5_HEADER: &str = "x-amz-server-side-encryption-customer-key-MD5";

/// The code every one of these refusals carries (Amazon S3 API Reference, *Error responses*).
const INVALID_ARGUMENT: &str = "InvalidArgument";

/// The fixed sentences S3 words them in, spelled out here rather than read from the crate so
/// this suite pins the wording a client branches on.
const NEEDS_KEY: &str = "Requests specifying Server Side Encryption with Customer provided keys \
                         must provide an appropriate secret key.";
const NEEDS_ALGORITHM: &str = "Requests specifying Server Side Encryption with Customer provided \
                               keys must provide a valid encryption algorithm.";
const NEEDS_DIGEST: &str = "Requests specifying Server Side Encryption with Customer provided \
                            keys must provide the client calculated MD5 of the secret key.";
const MALFORMED_CONTEXT: &str = "The header 'x-amz-server-side-encryption-context' shall be \
                                 Base64-encoded UTF-8 string holding JSON which represents a \
                                 string-string map";
const NEEDS_THE_KMS_HEADER: &str = "Server Side Encryption with AWS KMS managed key requires \
                                    HTTP header x-amz-server-side-encryption : aws:kms";
const UNSUPPORTED_METHOD: &str = "The encryption method specified is not supported";

/// A KMS key reference of the form a caller names one by ("you can specify the key ID, key
/// alias, or the Amazon Resource Name (ARN) of the KMS key", `PutObjectRequest$SSEKMSKeyId`).
const KMS_KEY: &str = "alias/aws/s3";

/// A value the `ServerSideEncryption` member does not publish
/// (`smithy_query(query="shape",shape="ServerSideEncryption")` reports
/// `[AES256, aws:backup, aws:fsx, aws:kms, aws:kms:dsse]`).
const UNPUBLISHED_METHOD: &str = "AES512";

/// A context value that is no encoded string-string map at all.
const UNREADABLE_CONTEXT: &str = "not base64 at all!";

/// The bytes every write in this suite carries, and the source object every copy row reads.
const BODY: &[u8] = b"the bytes a refused write would have stored";
const SOURCE_KEY: &str = "origin/source.txt";

/// Which write states the encryption asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Write {
    /// `PutObject`.
    Put,
    /// `CopyObject`, whose DESTINATION object is the one the asks are stated for.
    Copy,
    /// `CreateMultipartUpload`, which settles the encryption every part is stored under.
    Initiate,
}

/// The one bucket every row of this suite addresses: one that permits a write to supply its own
/// key, so no row is refused for the bucket rather than for the members it carries.
const BUCKET: &str = "write-encryption-order-bucket";

impl Write {
    /// Send this write against [`BUCKET`] at `key`, carrying `headers`.
    async fn send(self, router: &MultiServiceRouter, key: &str, headers: &[(&str, &str)]) -> Answer {
        match self {
            Self::Put => put_object(router, BUCKET, key, BODY, headers).await,
            Self::Copy => {
                copy_object(
                    router,
                    BUCKET,
                    key,
                    &format!("/{BUCKET}/{SOURCE_KEY}"),
                    headers,
                )
                .await
            }
            Self::Initiate => create_multipart_upload(router, BUCKET, key, headers).await,
        }
    }
}

/// One row of the order table: the case, the headers the write states, and the refusal it earns
/// — the sentence, the `<ArgumentName>` and the `<ArgumentValue>` beside it (`None` for a
/// refusal that echoes no value).
struct Row {
    case: &'static str,
    headers: Vec<(&'static str, String)>,
    message: &'static str,
    argument: &'static str,
    value: Option<&'static str>,
}

/// Every pair of asks the order decides between, and each ask alone as its control.
fn rows() -> Vec<Row> {
    let key = customer_key(11);
    vec![
        // The customer-provided key comes before everything the S3-managed members say: a set
        // supplying no secret key is told so even beside a context that names SSE-KMS and no
        // SSE-KMS algorithm to use it with.
        Row {
            case: "a customer key with no secret key, beside an encryption context",
            headers: vec![
                (CUSTOMER_ALGORITHM_HEADER, "AES256".to_string()),
                (CUSTOMER_KEY_MD5_HEADER, "4QrcOUm6Wau+VuBX8g+IPg==".to_string()),
                (CONTEXT_HEADER, "eyJ0ZW5hbnQiOiJibHVlIn0=".to_string()),
            ],
            message: NEEDS_KEY,
            argument: SSE_HEADER,
            value: None,
        },
        Row {
            case: "a customer key with no secret key alone",
            headers: vec![
                (CUSTOMER_ALGORITHM_HEADER, "AES256".to_string()),
                (CUSTOMER_KEY_MD5_HEADER, "4QrcOUm6Wau+VuBX8g+IPg==".to_string()),
            ],
            message: NEEDS_KEY,
            argument: SSE_HEADER,
            value: None,
        },
        // Within that key: the algorithm has to be NAMED at all before the digest is asked
        // about, and an algorithm S3 does not serve is answered for only once the digest holds.
        Row {
            case: "a secret key with no algorithm and no digest",
            headers: vec![(CUSTOMER_KEY_HEADER, key.clone())],
            message: NEEDS_ALGORITHM,
            argument: SSE_HEADER,
            value: None,
        },
        Row {
            case: "a secret key with no digest, beside an algorithm S3 does not serve",
            headers: vec![
                (CUSTOMER_ALGORITHM_HEADER, "AES128".to_string()),
                (CUSTOMER_KEY_HEADER, key.clone()),
            ],
            message: NEEDS_DIGEST,
            argument: SSE_HEADER,
            value: None,
        },
        // The context's own ENCODING is answered for before the combination it was sent in: a
        // value that is no encoded map is refused for that value whether the algorithm beside it
        // is one SSE-KMS has or none at all.
        Row {
            case: "an encryption context that is no encoded map, beside a non-KMS algorithm",
            headers: vec![
                (SSE_HEADER, "AES256".to_string()),
                (CONTEXT_HEADER, UNREADABLE_CONTEXT.to_string()),
            ],
            message: MALFORMED_CONTEXT,
            argument: CONTEXT_HEADER,
            value: Some(UNREADABLE_CONTEXT),
        },
        Row {
            case: "an encryption context that is no encoded map alone",
            headers: vec![(CONTEXT_HEADER, UNREADABLE_CONTEXT.to_string())],
            message: MALFORMED_CONTEXT,
            argument: CONTEXT_HEADER,
            value: Some(UNREADABLE_CONTEXT),
        },
        // And the combination before the ALGORITHM's own value: a KMS key id beside a method S3
        // does not implement is told to make the header carry an SSE-KMS value, echoing the
        // value it did carry.
        Row {
            case: "a KMS key id beside a method S3 does not implement",
            headers: vec![
                (SSE_HEADER, UNPUBLISHED_METHOD.to_string()),
                (KMS_KEY_HEADER, KMS_KEY.to_string()),
            ],
            message: NEEDS_THE_KMS_HEADER,
            argument: SSE_HEADER,
            value: Some(UNPUBLISHED_METHOD),
        },
        Row {
            case: "a KMS key id beside a published non-KMS algorithm",
            headers: vec![
                (SSE_HEADER, "AES256".to_string()),
                (KMS_KEY_HEADER, KMS_KEY.to_string()),
            ],
            message: NEEDS_THE_KMS_HEADER,
            argument: SSE_HEADER,
            value: Some("AES256"),
        },
        Row {
            case: "a method S3 does not implement alone",
            headers: vec![(SSE_HEADER, UNPUBLISHED_METHOD.to_string())],
            message: UNSUPPORTED_METHOD,
            argument: SSE_HEADER,
            value: Some(UNPUBLISHED_METHOD),
        },
    ]
}

/// The bucket and the copy source every row needs.
async fn staged(router: &MultiServiceRouter) {
    bucket_permitting_customer_keys(router, BUCKET).await;
    let stored = put_object(router, BUCKET, SOURCE_KEY, BODY, &[]).await;
    assert_eq!(
        stored.status,
        200,
        "the copy source must be stored first, got {} with body {:?}",
        stored.status,
        text(&stored)
    );
}

/// RULE: a write stating two encryption asks S3 would each refuse is refused for the EARLIER one
/// in the order, with that refusal's own sentence and argument pair, on every write that states
/// them — and stores nothing.
#[tokio::test]
async fn a_write_stating_two_refused_encryption_asks_is_refused_for_the_earlier_one() {
    let router = router();
    staged(&router).await;

    for (index, row) in rows().iter().enumerate() {
        let headers: Vec<(&str, &str)> = row
            .headers
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        for write in [Write::Put, Write::Copy, Write::Initiate] {
            let case = format!("{:?} stating {:?}", write, row.case);
            let key = format!("refused/{index}-{write:?}.txt");
            let answer = write.send(&router, &key, &headers).await;
            assert_eq!(
                answer.status,
                400,
                "case {case:?}: expected HTTP 400, got {} with body {:?}",
                answer.status,
                text(&answer)
            );
            assert_eq!(
                answer.error_code(),
                INVALID_ARGUMENT,
                "case {case:?}: expected the code {INVALID_ARGUMENT:?}, got {:?} with body {:?}",
                answer.error_code(),
                text(&answer)
            );
            assert_eq!(
                answer.error_message(),
                row.message,
                "case {case:?}: expected the sentence {:?}, got {:?}",
                row.message,
                answer.error_message()
            );
            assert_eq!(
                answer.element("ArgumentName").as_deref(),
                Some(row.argument),
                "case {case:?}: expected the refusal to name {:?}, got {:?}",
                row.argument,
                answer.element("ArgumentName")
            );
            assert_eq!(
                answer.element("ArgumentValue").as_deref(),
                row.value,
                "case {case:?}: expected the refusal to echo {:?}, got {:?}",
                row.value,
                answer.element("ArgumentValue")
            );

            // Nothing a refused write asked for is there afterwards.
            if write != Write::Initiate {
                let read = get_object(&router, BUCKET, &key, "", &[]).await;
                assert_eq!(
                    read.status,
                    404,
                    "case {case:?}: a refused write must store nothing, got HTTP {} for the read",
                    read.status
                );
            }
        }
    }
}

/// RULE (the other half): a member sent with an EMPTY value states no value at all, so a write
/// carrying one is served under the encryption its bucket settles rather than refused for a
/// member it never asked for.
#[tokio::test]
async fn an_encryption_member_sent_with_no_value_states_nothing() {
    let router = router();
    staged(&router).await;

    // (case, the headers the write states) — each member that can carry a value, stated empty,
    // alone and beside an algorithm that would refuse it were the value there.
    let served: [(&str, Vec<(&str, &str)>); 4] = [
        ("an empty KMS key id and no algorithm", vec![(KMS_KEY_HEADER, "")]),
        (
            "an empty KMS key id beside a non-KMS algorithm",
            vec![(KMS_KEY_HEADER, ""), (SSE_HEADER, "AES256")],
        ),
        (
            "an empty encryption context beside a non-KMS algorithm",
            vec![(CONTEXT_HEADER, ""), (SSE_HEADER, "AES256")],
        ),
        ("an empty encryption method", vec![(SSE_HEADER, "")]),
    ];

    for (index, (case, headers)) in served.iter().enumerate() {
        for write in [Write::Put, Write::Copy, Write::Initiate] {
            let case = format!("{write:?} stating {case:?}");
            let key = format!("served/{index}-{write:?}.txt");
            let answer = write.send(&router, &key, headers).await;
            assert_eq!(
                answer.status,
                200,
                "case {case:?}: a member stating no value is served, got {} with body {:?}",
                answer.status,
                text(&answer)
            );
            // And the object is there, stored under the encryption the bucket settles rather
            // than under anything the empty member named.
            if write != Write::Initiate {
                let read = get_object(&router, BUCKET, &key, "", &[]).await;
                assert_eq!(
                    read.status,
                    200,
                    "case {case:?}: the served write must be readable back, got HTTP {} with \
                     body {:?}",
                    read.status,
                    text(&read)
                );
                assert_eq!(
                    read.header(KMS_KEY_HEADER),
                    None,
                    "case {case:?}: no KMS key is reported for a write that named none, got {:?}",
                    read.header(KMS_KEY_HEADER)
                );
            }
        }
    }
}
