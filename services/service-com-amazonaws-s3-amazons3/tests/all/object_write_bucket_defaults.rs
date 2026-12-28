// SPDX-License-Identifier: CC0-1.0

//! What a write STORES when the bucket it writes into carries a default the request did not
//! name — the two defaults an object write of this service resolves against the destination
//! bucket: its default storage class and its default encryption configuration.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour. Every KMS key a row names is made with KMS's own `CreateKey` over the same
//! engine: nothing here plants a key in a store.
//!
//! The rules under test, each asserted over a SET of inputs rather than one request:
//!
//! 1. A copy whose source and destination name the same object is refused `InvalidRequest`
//!    ("this copy request is illegal …") only while the write it would perform would APPLY
//!    nothing to the object: the request names none of the four attributes that sentence lists,
//!    the destination bucket carries no default of its own for the copy to apply — a default
//!    storage class, or a default encryption configuration naming an algorithm — and the values
//!    the copy would store are the ones the object already carries. A bucket that does carry such
//!    a default serves the same self-copy, and the object is then stored under what it applied;
//!    so does a bucket carrying none where the copy would write a class the object is not in.
//! 2. The S3 Bucket Key setting belongs to the bucket's default encryption configuration and a
//!    write's own header only OVERRIDES it, so an SSE-KMS write that states no
//!    `BucketKeyEnabled` of its own inherits the bucket's — whatever KMS key the request names —
//!    and every later read of the object reports it. A write that states the member itself keeps
//!    what it stated, and a write under any other encryption inherits nothing, because an S3
//!    Bucket Key belongs to SSE-KMS alone.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_encryption::{put_encryption, Rule};
use super::bucket_lifecycle::{send_bytes, Answer};
use super::kms_key_references::{created_key, router_with_kms};
use super::object_and_tagging_roundtrip::{bucket, put_object, text};
use super::object_encryption::head_object;

/// The bound headers an object's SSE-KMS encryption is reported in, on a write and on a read
/// (`smithy_query(query="operation",operation="HeadObject")` binds each of the three).
const ALGORITHM_HEADER: &str = "x-amz-server-side-encryption";
const KEY_ID_HEADER: &str = "x-amz-server-side-encryption-aws-kms-key-id";
const BUCKET_KEY_HEADER: &str = "x-amz-server-side-encryption-bucket-key-enabled";

/// The header a write names the class it wants in, and the one a read reports it back on.
const STORAGE_CLASS_HEADER: &str = "x-amz-storage-class";

/// The code and the sentence S3 refuses an illegal self-copy with — fixed text naming the four
/// attributes such a copy has to change, with nothing of the request in it.
const INVALID_REQUEST: &str = "InvalidRequest";
/// See [`INVALID_REQUEST`].
const SELF_COPY_MESSAGE: &str = "This copy request is illegal because it is trying to copy an \
                                 object to itself without changing the object's metadata, \
                                 storage class, website redirect location or encryption \
                                 attributes.";

/// The class every object of this suite starts in: the class a bucket writes while nothing has
/// configured another ("to revert the bucket to its original default, set the storage class to
/// STANDARD", `PutBucketDefaultStorageClass`'s own documentation).
const STANDARD: &str = "STANDARD";

/// The other value `BucketDefaultStorageClass` publishes — the only class a bucket default can
/// name beside [`STANDARD`] (the member's own documentation states the pair).
const INTELLIGENT_TIERING: &str = "INTELLIGENT_TIERING";

/// `PUT /<bucket>?default-storage-class` — `PutBucketDefaultStorageClass`, asserted accepted.
async fn given_default_class(router: &MultiServiceRouter, name: &str, class: &str) {
    let payload = format!(
        "<DefaultStorageClassConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
         <DefaultStorageClass>{class}</DefaultStorageClass>\
         </DefaultStorageClassConfiguration>"
    );
    let answer = send_bytes(
        router,
        "PUT",
        &format!("/{name}?default-storage-class"),
        &[("content-type", "application/xml")],
        payload.as_bytes(),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "the default class {class:?} must be recordable on {name:?}, got {} with body {:?}",
        answer.status,
        text(&answer)
    );
}

/// `PUT /<bucket>/<key>` carrying `x-amz-copy-source` — `CopyObject`. The header is what
/// separates this route from `PutObject` on the same method and path.
async fn copy_object(
    router: &MultiServiceRouter,
    name: &str,
    key: &str,
    copy_source: &str,
    headers: &[(&str, &str)],
) -> Answer {
    let mut all: Vec<(&str, &str)> = vec![("x-amz-copy-source", copy_source)];
    all.extend_from_slice(headers);
    send_bytes(router, "PUT", &format!("/{name}/{key}"), &all, b"").await
}

/// The object at `key`, read back through `HeadObject`, asserted readable.
async fn stored(router: &MultiServiceRouter, name: &str, key: &str) -> Answer {
    let head = head_object(router, name, key).await;
    assert_eq!(
        head.status, 200,
        "the object {key:?} must be readable, got {} with body {:?}",
        head.status,
        text(&head)
    );
    head
}

/// What the destination bucket carries when a row's self-copy is driven — the dimension rule 1
/// generalises over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GivenDefault {
    /// Nothing has been configured on the bucket at all.
    None,
    /// A default storage class the object is NOT stored in.
    AnotherClass,
    /// A default storage class the object is already stored in.
    TheSameClass,
    /// A default encryption configuration naming an algorithm the object is not stored under.
    AnotherEncryption,
    /// A default encryption configuration naming the algorithm the object IS stored under.
    TheSameEncryption,
    /// An encryption configuration that names no algorithm at all — one carrying only a
    /// bucket-level setting, which states nothing for a write to be stored under.
    EncryptionWithoutAnAlgorithm,
}

/// One row of the self-copy table: the case, what the bucket is given, the storage class the
/// object itself is written under (`None` for a write that names none), and whether the self-copy
/// that names nothing is then served.
struct SelfCopyRow {
    case: &'static str,
    given: GivenDefault,
    written_under: Option<&'static str>,
    served: bool,
}

#[tokio::test]
async fn a_self_copy_is_served_only_where_it_would_apply_something_to_the_object() {
    let router = router_with_kms();
    // The key a KMS default names is one KMS really holds: a write stored under a KMS key
    // resolves its reference against KMS before anything is stored.
    let (_, key_arn) = created_key(&router, "the key a bucket default names").await;

    // The rows differ along what the copy would APPLY: nothing at all (the control, which is the
    // refusal this rule is about), a storage class the destination bucket's own default states,
    // an encryption configuration it states, a configuration that states neither, and a class
    // the OBJECT carries that the copy would write away even where the bucket states nothing.
    let rows: [SelfCopyRow; 7] = [
        SelfCopyRow {
            case: "nothing configured, the object in the class a write with no header takes",
            given: GivenDefault::None,
            written_under: None,
            served: false,
        },
        SelfCopyRow {
            case: "nothing configured, the object written under a class of its own",
            given: GivenDefault::None,
            // The copy names no class, so it would store the class a write with no header
            // takes — which is not the class this object carries, and that IS a change.
            written_under: Some("STANDARD_IA"),
            served: true,
        },
        SelfCopyRow {
            case: "a default class the object is not stored in",
            given: GivenDefault::AnotherClass,
            written_under: None,
            served: true,
        },
        SelfCopyRow {
            case: "a default class the object is already stored in",
            given: GivenDefault::TheSameClass,
            written_under: None,
            served: true,
        },
        SelfCopyRow {
            case: "a default encryption naming another algorithm",
            given: GivenDefault::AnotherEncryption,
            written_under: None,
            served: true,
        },
        SelfCopyRow {
            case: "a default encryption naming the algorithm the object carries",
            given: GivenDefault::TheSameEncryption,
            written_under: None,
            served: true,
        },
        SelfCopyRow {
            case: "an encryption configuration naming no algorithm at all",
            given: GivenDefault::EncryptionWithoutAnAlgorithm,
            written_under: None,
            served: false,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let name = format!("self-copy-defaults-{index}");
        bucket(&router, &name).await;
        let key = "ledger/zed.dat";
        let body = format!("the object row {index} writes\n").into_bytes();
        let headers: Vec<(&str, &str)> = row
            .written_under
            .map(|class| vec![(STORAGE_CLASS_HEADER, class)])
            .unwrap_or_default();
        let written = put_object(&router, &name, key, &body, &headers).await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: the object must be written first, got {} with body {:?}",
            written.status,
            text(&written)
        );

        match row.given {
            GivenDefault::None => {}
            GivenDefault::AnotherClass => {
                given_default_class(&router, &name, INTELLIGENT_TIERING).await;
            }
            GivenDefault::TheSameClass => given_default_class(&router, &name, STANDARD).await,
            GivenDefault::AnotherEncryption => {
                given_encryption(
                    &router,
                    &name,
                    case,
                    &Rule::by_default("aws:kms").with_key(&key_arn),
                )
                .await;
            }
            GivenDefault::TheSameEncryption => {
                // The algorithm the object is ALREADY stored under, read back from the object
                // rather than assumed, named as the bucket's own default.
                let algorithm = stored(&router, &name, key)
                    .await
                    .header(ALGORITHM_HEADER)
                    .expect("a stored object reports the encryption it is stored under");
                given_encryption(&router, &name, case, &Rule::by_default(&algorithm)).await;
            }
            GivenDefault::EncryptionWithoutAnAlgorithm => {
                given_encryption(&router, &name, case, &Rule::bucket_key_only(true)).await;
            }
        }

        let answer = copy_object(&router, &name, key, &format!("/{name}/{key}"), &[]).await;
        match row.served {
            false => {
                assert_eq!(
                    answer.status, 400,
                    "case {case:?}: a self-copy that would apply nothing is refused, got {} with \
                     body {:?}",
                    answer.status,
                    text(&answer)
                );
                assert_eq!(
                    answer.error_code(),
                    INVALID_REQUEST,
                    "case {case:?}: expected the code {INVALID_REQUEST:?}, got {:?}",
                    answer.error_code()
                );
                assert_eq!(
                    answer.error_message(),
                    SELF_COPY_MESSAGE,
                    "case {case:?}: expected the published sentence, got {:?}",
                    answer.error_message()
                );
            }
            true => assert_eq!(
                answer.status, 200,
                "case {case:?}: a self-copy that would apply the destination's own default is \
                 served, got {} with body {:?}",
                answer.status,
                text(&answer)
            ),
        }

        // Whichever way it went, the object now carries what the copy would have applied — the
        // effective class and encryption of the destination bucket for a served copy, and
        // exactly what it carried before for a refused one, which is the same pair: a refusal
        // writes nothing, and the copy that IS served writes the attributes it applied.
        let after = stored(&router, &name, key).await;
        let expected_class = match (row.served, row.given) {
            (_, GivenDefault::AnotherClass) => INTELLIGENT_TIERING,
            (true, _) => STANDARD,
            // A refused copy left the object in the class its own write stored it under.
            (false, _) => row.written_under.unwrap_or(STANDARD),
        };
        let stored_class = after
            .header(STORAGE_CLASS_HEADER)
            .unwrap_or_else(|| STANDARD.to_string());
        assert_eq!(
            stored_class, expected_class,
            "case {case:?}: expected the object to be stored in {expected_class:?}, got \
             {stored_class:?}"
        );
        let expected_algorithm = match row.given {
            GivenDefault::AnotherEncryption => "aws:kms",
            _ => "AES256",
        };
        assert_eq!(
            after.header(ALGORITHM_HEADER).as_deref(),
            Some(expected_algorithm),
            "case {case:?}: expected the object to be stored under {expected_algorithm:?}, got \
             {:?}",
            after.header(ALGORITHM_HEADER)
        );
        assert_eq!(
            after.header("content-length").as_deref(),
            Some(body.len().to_string().as_str()),
            "case {case:?}: the object keeps its {} bytes either way, got {:?}",
            body.len(),
            after.header("content-length")
        );
    }
}

/// `PUT /<bucket>?encryption` — `PutBucketEncryption` of the one rule given, asserted accepted.
async fn given_encryption(router: &MultiServiceRouter, name: &str, case: &str, rule: &Rule) {
    let put = put_encryption(router, name, ::std::slice::from_ref(rule)).await;
    assert_eq!(
        put.status, 200,
        "case {case:?}: the default encryption must be recordable, got {} with body {:?}",
        put.status,
        text(&put)
    );
}

/// One row of the Bucket Key table: the case, the write that stores the object, the encryption
/// headers that write carries, and what a later read of the object must report for the S3 Bucket
/// Key — `None` for a member that must be absent.
struct BucketKeyRow {
    case: &'static str,
    write: Write,
    names_the_key: bool,
    names_the_bucket_key: Option<bool>,
    reported: Option<&'static str>,
}

/// WHICH write of this service stores the row's object — the three that resolve an object's
/// encryption against the destination bucket's default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Write {
    PutObject,
    CopyObject,
    MultipartUpload,
}

#[tokio::test]
async fn an_sse_kms_write_that_names_no_bucket_key_inherits_the_buckets() {
    let router = router_with_kms();
    let (_, default_key) = created_key(&router, "the key the bucket default names").await;
    let (_, named_key) = created_key(&router, "the key a write names for itself").await;
    let name = "bucket-key-inheritance";
    bucket(&router, name).await;
    // The bucket's default: SSE-KMS under its own key, with the S3 Bucket Key switched on —
    // which is the setting every row below either inherits or overrides.
    let rule = Rule::by_default("aws:kms")
        .with_key(&default_key)
        .with_bucket_key(true);
    let put = put_encryption(&router, name, ::std::slice::from_ref(&rule)).await;
    assert_eq!(
        put.status, 200,
        "the bucket must take its default encryption first, got {} with body {:?}",
        put.status,
        text(&put)
    );

    // The source every copy row reads from, written under the bucket's own default.
    let source = "sources/ledger.csv";
    let source_bytes = b"region,units\nnorth,1400\n".to_vec();
    let written = put_object(&router, name, source, &source_bytes, &[]).await;
    assert_eq!(
        written.status, 200,
        "the copy source must be written first, got {} with body {:?}",
        written.status,
        text(&written)
    );

    // The rows differ along WHICH write stores the object, whether that write names a KMS key of
    // its own, and whether it states the Bucket Key member itself.
    let rows: [BucketKeyRow; 7] = [
        BucketKeyRow {
            case: "a write naming nothing at all",
            write: Write::PutObject,
            names_the_key: false,
            names_the_bucket_key: None,
            reported: Some("true"),
        },
        BucketKeyRow {
            case: "a write naming a key of its own",
            write: Write::PutObject,
            names_the_key: true,
            names_the_bucket_key: None,
            reported: Some("true"),
        },
        BucketKeyRow {
            case: "a write naming a key and switching the Bucket Key off",
            write: Write::PutObject,
            names_the_key: true,
            names_the_bucket_key: Some(false),
            reported: None,
        },
        BucketKeyRow {
            case: "a write naming a key and asking for the Bucket Key itself",
            write: Write::PutObject,
            names_the_key: true,
            names_the_bucket_key: Some(true),
            reported: Some("true"),
        },
        BucketKeyRow {
            case: "a copy naming a key of its own",
            write: Write::CopyObject,
            names_the_key: true,
            names_the_bucket_key: None,
            reported: Some("true"),
        },
        BucketKeyRow {
            case: "a copy naming a key and switching the Bucket Key off",
            write: Write::CopyObject,
            names_the_key: true,
            names_the_bucket_key: Some(false),
            reported: None,
        },
        BucketKeyRow {
            case: "a multipart upload initiated naming a key of its own",
            write: Write::MultipartUpload,
            names_the_key: true,
            names_the_bucket_key: None,
            reported: Some("true"),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let key = format!("written/{index}.bin");
        let body = format!("the bytes row {index} stores\n").into_bytes();
        let mut headers: Vec<(&str, &str)> = Vec::new();
        // A key id or the member below can travel only beside the algorithm itself: "this
        // parameter is allowed if and only if SSEAlgorithm is set to aws:kms"
        // (`ApplyServerSideEncryptionByDefault$KMSMasterKeyID`), and the same holds of a write's
        // own members.
        if row.names_the_key || row.names_the_bucket_key.is_some() {
            headers.push((ALGORITHM_HEADER, "aws:kms"));
        }
        if row.names_the_key {
            headers.push((KEY_ID_HEADER, named_key.as_str()));
        }
        let stated = row.names_the_bucket_key.map(|on| match on {
            true => "true",
            false => "false",
        });
        if let Some(value) = stated {
            headers.push((BUCKET_KEY_HEADER, value));
        }

        match row.write {
            Write::PutObject => {
                let answer = put_object(&router, name, &key, &body, &headers).await;
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: the write must be served, got {} with body {:?}",
                    answer.status,
                    text(&answer)
                );
            }
            Write::CopyObject => {
                let answer = copy_object(
                    &router,
                    name,
                    &key,
                    &format!("/{name}/{source}"),
                    &headers,
                )
                .await;
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: the copy must be served, got {} with body {:?}",
                    answer.status,
                    text(&answer)
                );
            }
            Write::MultipartUpload => {
                let initiated = send_bytes(
                    &router,
                    "POST",
                    &format!("/{name}/{key}?uploads"),
                    &headers,
                    b"",
                )
                .await;
                assert_eq!(
                    initiated.status, 200,
                    "case {case:?}: the initiation must be served, got {} with body {:?}",
                    initiated.status,
                    text(&initiated)
                );
                let upload_id = initiated
                    .element("UploadId")
                    .expect("an initiation must report an UploadId");
                let uploaded = send_bytes(
                    &router,
                    "PUT",
                    &format!(
                        "/{name}/{key}?partNumber=1&uploadId={upload_id}&x-id=UploadPart"
                    ),
                    &[],
                    &body,
                )
                .await;
                assert_eq!(
                    uploaded.status, 200,
                    "case {case:?}: the part must be served, got {} with body {:?}",
                    uploaded.status,
                    text(&uploaded)
                );
                let etag = uploaded
                    .header("etag")
                    .expect("a part upload must report an ETag header");
                let completed = send_bytes(
                    &router,
                    "POST",
                    &format!("/{name}/{key}?uploadId={upload_id}"),
                    &[("content-type", "application/xml")],
                    format!(
                        "<CompleteMultipartUpload><Part><PartNumber>1</PartNumber>\
                         <ETag>{etag}</ETag></Part></CompleteMultipartUpload>"
                    )
                    .as_bytes(),
                )
                .await;
                assert_eq!(
                    completed.status, 200,
                    "case {case:?}: the completion must be served, got {} with body {:?}",
                    completed.status,
                    text(&completed)
                );
            }
        }

        // What the stored object reports — the round trip through the read every client makes.
        let head = stored(&router, name, &key).await;
        assert_eq!(
            head.header(BUCKET_KEY_HEADER).as_deref(),
            row.reported,
            "case {case:?}: expected {} to be {:?}, got {:?}",
            BUCKET_KEY_HEADER,
            row.reported,
            head.header(BUCKET_KEY_HEADER)
        );
        assert_eq!(
            head.header(ALGORITHM_HEADER).as_deref(),
            Some("aws:kms"),
            "case {case:?}: every row stores an SSE-KMS object, got {:?}",
            head.header(ALGORITHM_HEADER)
        );
        // The key the write named is still the key the object is stored under: inheriting the
        // bucket's Bucket Key setting does not drag the bucket's KEY along with it.
        let expected_key = match row.names_the_key {
            true => &named_key,
            false => &default_key,
        };
        assert_eq!(
            head.header(KEY_ID_HEADER).as_deref(),
            Some(expected_key.as_str()),
            "case {case:?}: expected the key {expected_key:?}, got {:?}",
            head.header(KEY_ID_HEADER)
        );
    }
}

#[tokio::test]
async fn a_write_inherits_only_a_bucket_key_its_own_bucket_carries() {
    let router = router_with_kms();
    let (_, default_key) = created_key(&router, "the key these bucket defaults name").await;
    let (_, named_key) = created_key(&router, "the key each write names for itself").await;

    // The rows differ along what the BUCKET's default encryption carries: an SSE-KMS rule with
    // the Bucket Key switched off, one that names the member not at all, a rule under an
    // algorithm that has no Bucket Key at all ("for object encryption with server-side
    // encryption using Key Management Service (KMS) keys", `PutObjectRequest$BucketKeyEnabled`),
    // and a bucket that has never been configured. A write naming its own KMS key inherits from
    // each of them, and none of them has a Bucket Key to give.
    //
    // (case, the rule the bucket carries, what a read of the written object must report)
    let rows: [(&str, Option<Rule>, Option<&str>); 4] = [
        (
            "a KMS default with the Bucket Key switched off",
            Some(Rule::by_default("aws:kms").with_bucket_key(false)),
            None,
        ),
        (
            "a KMS default naming no Bucket Key at all",
            Some(Rule::by_default("aws:kms")),
            None,
        ),
        (
            "an SSE-S3 default, which has no Bucket Key",
            Some(Rule::by_default("AES256").with_bucket_key(true)),
            None,
        ),
        ("a bucket that was never configured", None, None),
    ];

    for (index, (case, rule, reported)) in rows.iter().enumerate() {
        let name = format!("bucket-key-absent-{index}");
        bucket(&router, &name).await;
        if let Some(rule) = rule {
            let rule = match rule.sse_algorithm.as_deref() == Some("aws:kms") {
                true => rule.clone().with_key(&default_key),
                false => rule.clone(),
            };
            let put = put_encryption(&router, &name, ::std::slice::from_ref(&rule)).await;
            assert_eq!(
                put.status, 200,
                "case {case:?}: the default must be recordable, got {} with body {:?}",
                put.status,
                text(&put)
            );
        }

        let key = "written/object.bin";
        let body = format!("the bytes row {index} stores\n").into_bytes();
        let answer = put_object(
            &router,
            &name,
            key,
            &body,
            &[
                (ALGORITHM_HEADER, "aws:kms"),
                (KEY_ID_HEADER, named_key.as_str()),
            ],
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: the write must be served, got {} with body {:?}",
            answer.status,
            text(&answer)
        );
        let head = stored(&router, &name, key).await;
        assert_eq!(
            head.header(BUCKET_KEY_HEADER).as_deref(),
            *reported,
            "case {case:?}: expected {} to be {reported:?}, got {:?}",
            BUCKET_KEY_HEADER,
            head.header(BUCKET_KEY_HEADER)
        );
        assert_eq!(
            head.header(KEY_ID_HEADER).as_deref(),
            Some(named_key.as_str()),
            "case {case:?}: expected the key the write named, got {:?}",
            head.header(KEY_ID_HEADER)
        );
    }
}
