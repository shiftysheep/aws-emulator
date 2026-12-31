// SPDX-License-Identifier: CC0-1.0

//! WHEN each question about a read's SERVER-SIDE ENCRYPTION parameters is answered: against the
//! REQUEST, before the address it names is resolved, or against the VERSION that address holds.
//!
//! The rule under test:
//!
//! > Everything a read's encryption parameters say about the REQUEST — a header a read binds no
//! > member for, the FORM of the three SSE-C members, and the integrity check a STATED key digest
//! > asks for — is answered BEFORE the address is resolved, so the answer is the same whether
//! > that address holds an object, an object sealed under a key of its own, or nothing at all —
//! > and whether the BUCKET it names is there either. The METADATA read is the one exception,
//! > and it is an exception about the ADDRESS rather than about the parameters: that response
//! > carries no document at all, so a `HEAD` of an address holding nothing is the 404 it would
//! > be with no parameter at all, whatever the request carried (`HeadObject`'s own
//! > documentation: "if the object you request doesn't exist, the error that Amazon S3 returns"
//! > is the one about the OBJECT), which is what keeps a probe for existence readable.
//! > Everything they say against a STORED VERSION — whether they apply to it, whether it needs a
//! > digest, whether the key is the one it was sealed with — is answered only once that version
//! > has been read, so usable parameters against an address holding nothing are answered about
//! > the absent object. A METADATA read of a version those parameters do not DESCRIBE — one
//! > sealed under a key it presents none for, or one sealed under none that it presents a key
//! > for — is answered as a read of something that is not there, its response carrying no
//! > document to say which description was asked for.
//!
//! Sources: the three SSE-C members are `@httpHeader` members of `GetObject`, `HeadObject` and
//! `GetObjectAttributes` (`smithy_query(query="operation",operation="GetObject")` reports
//! `SSECustomerAlgorithm`, `SSECustomerKey` and `SSECustomerKeyMD5`, with no modelled
//! constraints), while none of those reads binds `x-amz-server-side-encryption` at all — a read
//! REPORTS that header rather than taking it. Every code and sentence below is recorded Amazon S3
//! behaviour, spelled out here rather than read from the crate.
//!
//! The three reads are driven through the harness the suite for a read's request headers owns
//! ([`super::object_read_request_headers`]), so this suite and that one cannot disagree about
//! which calls they are about; WHAT a METADATA read carries in each refusal — the status alone,
//! its response having no body — is pinned beside it by
//! [`super::customer_key_metadata_read`].
//!
//! Why it matters: a client probing whether an object is there branches on the STATUS. Refusing a
//! well-formed read for its headers hides a missing object from it, and answering a malformed one
//! about the object hides the header the caller has to fix.

use ::base64::Engine as _;

use super::bucket_lifecycle::{router, Answer};
use super::object_and_tagging_roundtrip::{put_object, text};
use super::object_customer_key_encryption::{
    borrowed, bucket_permitting_customer_keys, customer_key, key_digest, presenting,
};
use super::object_read_request_headers::{drive, Read, READS};

/// The three headers one customer-provided key travels in, and the one algorithm S3 serves such a
/// key under ("`AES256` is the only supported value", `GetObjectRequest$SSECustomerAlgorithm`).
const ALGORITHM_HEADER: &str = "x-amz-server-side-encryption-customer-algorithm";
const KEY_HEADER: &str = "x-amz-server-side-encryption-customer-key";
const KEY_MD5_HEADER: &str = "x-amz-server-side-encryption-customer-key-MD5";
const ALGORITHM: &str = "AES256";

/// The header every refusal about a request's server-side-encryption parameters names in its
/// `<ArgumentName>`: the family those parameters belong to, and the one header a WRITE names
/// S3's own encryption with — which no read binds a member for.
const SERVER_SIDE_ENCRYPTION_HEADER: &str = "x-amz-server-side-encryption";

/// The codes these refusals carry (Amazon S3 API Reference, *Error responses*).
const INVALID_ARGUMENT: &str = "InvalidArgument";
const INVALID_REQUEST: &str = "InvalidRequest";
const INVALID_ENCRYPTION_ALGORITHM: &str = "InvalidEncryptionAlgorithmError";
const NO_SUCH_KEY: &str = "NoSuchKey";

/// The sentence each class is worded in — fixed text for the class, interpolating nothing of the
/// request except, for the unsupported header, the header name the caller has to drop.
const NO_SUCH_KEY_MESSAGE: &str = "The specified key does not exist.";
const NEEDS_KEY_MESSAGE: &str = "Requests specifying Server Side Encryption with Customer \
                                 provided keys must provide an appropriate secret key.";
const UNUSABLE_KEY_MESSAGE: &str = "The secret key was invalid for the specified algorithm.";
const DIGEST_MISMATCH_MESSAGE: &str =
    "The calculated MD5 hash of the key did not match the hash that was provided.";
const UNSUPPORTED_ALGORITHM_MESSAGE: &str =
    "The Encryption request you specified is not valid. Supported value: AES256.";
const KEY_NOT_APPLICABLE_MESSAGE: &str =
    "The encryption parameters are not applicable to this object.";
const KEY_REQUIRED_MESSAGE: &str = "The object was stored using a form of Server Side \
                                    Encryption. The correct parameters must be provided to \
                                    retrieve the object.";

/// The bytes every object in this suite holds.
const BODY: &[u8] = b"read-parameter-precedence payload";

/// The whole answer one refusal carries: its status, `<Code>`, `<Message>`, `<ArgumentName>` and
/// `<ArgumentValue>` (each element `None` where the document carries none).
struct Refused {
    status: u16,
    code: &'static str,
    message: String,
    argument: Option<&'static str>,
    value: Option<String>,
}

impl Refused {
    /// This refusal as `read` answers it at an address that HOLDS NOTHING (`absent`): the same
    /// answer, except that a METADATA read of such an address is the status that says so. That
    /// response carries no document, so the only thing it could state about the request's
    /// parameters is a status, and the one it states is the one S3 answers a `HEAD` of a target
    /// it will not describe with — which is what keeps a probe for existence readable
    /// (`HeadObject`'s own documentation).
    fn against(&self, read: Read, absent: bool) -> Self {
        Self {
            status: match matches!(read, Read::Metadata) && absent {
                true => 404,
                false => self.status,
            },
            code: self.code,
            message: self.message.clone(),
            argument: self.argument,
            value: self.value.clone(),
        }
    }
}

/// Assert `answer` is `expected`, as `read` words it.
///
/// A `HEAD` response carries NO BODY, so the metadata read's refusal states neither a `<Code>`
/// nor a `<Message>`: its status is the whole of what it says, and that status is all this
/// asserts for it.
fn assert_refused(case: &str, read: Read, answer: &Answer, expected: &Refused) {
    assert_eq!(
        answer.status, expected.status,
        "case {case:?} ({read:?}): expected HTTP {}, got {} with body {:?}",
        expected.status,
        answer.status,
        text(answer)
    );
    if matches!(read, Read::Metadata) {
        return;
    }
    assert_eq!(
        answer.error_code(),
        expected.code,
        "case {case:?} ({read:?}): expected the code {:?}, got {:?} with body {:?}",
        expected.code,
        answer.error_code(),
        text(answer)
    );
    assert_eq!(
        answer.error_message(),
        expected.message,
        "case {case:?} ({read:?}): expected the sentence {:?}, got {:?}",
        expected.message,
        answer.error_message()
    );
    assert_eq!(
        answer.element("ArgumentName").as_deref(),
        expected.argument,
        "case {case:?} ({read:?}): expected the refusal to name {:?}, got body {:?}",
        expected.argument,
        text(answer)
    );
    assert_eq!(
        answer.element("ArgumentValue"),
        expected.value,
        "case {case:?} ({read:?}): expected the value {:?}, got body {:?}",
        expected.value,
        text(answer)
    );
}

/// One row of the request-fault table: the case, the headers the read carried, and the answer
/// EVERY address earns for them.
struct RequestFault {
    case: &'static str,
    headers: Vec<(&'static str, String)>,
    refused: Refused,
}

/// Every way a read's encryption parameters are unusable on the REQUEST'S OWN TERMS.
///
/// The rows differ along WHICH statement about the request is wrong: a header the read binds no
/// member for, an algorithm outside the one value the member publishes, no key beside the members
/// that qualify one, a key that is no key of that algorithm's length, and a digest that is not
/// the digest of the key beside it.
fn request_faults() -> Vec<RequestFault> {
    let key = customer_key(11);
    let other_key = customer_key(12);
    // Sixteen bytes where the algorithm takes thirty-two: a key that IS there and is not one.
    let short_key = ::base64::engine::general_purpose::STANDARD.encode([7u8; 16]);
    let lowercase = ALGORITHM.to_lowercase();
    vec![
        RequestFault {
            case: "a write-only encryption header this read binds no member for",
            headers: vec![(SERVER_SIDE_ENCRYPTION_HEADER, ALGORITHM.to_string())],
            refused: Refused {
                status: 400,
                code: INVALID_ARGUMENT,
                message: format!(
                    "{SERVER_SIDE_ENCRYPTION_HEADER} header is not supported for this operation."
                ),
                argument: Some(SERVER_SIDE_ENCRYPTION_HEADER),
                value: Some(ALGORITHM.to_string()),
            },
        },
        RequestFault {
            case: "an algorithm outside the one value the member publishes",
            headers: vec![
                (ALGORITHM_HEADER, lowercase.clone()),
                (KEY_HEADER, key.clone()),
                (KEY_MD5_HEADER, key_digest(&key)),
            ],
            refused: Refused {
                status: 400,
                code: INVALID_ENCRYPTION_ALGORITHM,
                message: UNSUPPORTED_ALGORITHM_MESSAGE.to_string(),
                argument: Some(SERVER_SIDE_ENCRYPTION_HEADER),
                value: Some(lowercase),
            },
        },
        RequestFault {
            case: "the algorithm with no key beside it",
            headers: vec![(ALGORITHM_HEADER, ALGORITHM.to_string())],
            refused: Refused {
                status: 400,
                code: INVALID_ARGUMENT,
                message: NEEDS_KEY_MESSAGE.to_string(),
                argument: Some(SERVER_SIDE_ENCRYPTION_HEADER),
                value: None,
            },
        },
        RequestFault {
            case: "a key that is not of the length the algorithm takes",
            headers: vec![
                (ALGORITHM_HEADER, ALGORITHM.to_string()),
                (KEY_HEADER, short_key.clone()),
                (KEY_MD5_HEADER, key_digest(&short_key)),
            ],
            refused: Refused {
                status: 400,
                code: INVALID_ARGUMENT,
                message: UNUSABLE_KEY_MESSAGE.to_string(),
                argument: Some(SERVER_SIDE_ENCRYPTION_HEADER),
                value: None,
            },
        },
        RequestFault {
            case: "a digest that is not the digest of the key beside it",
            headers: vec![
                (ALGORITHM_HEADER, ALGORITHM.to_string()),
                (KEY_HEADER, key.clone()),
                (KEY_MD5_HEADER, key_digest(&other_key)),
            ],
            refused: Refused {
                status: 400,
                code: INVALID_ARGUMENT,
                message: DIGEST_MISMATCH_MESSAGE.to_string(),
                argument: Some(SERVER_SIDE_ENCRYPTION_HEADER),
                value: None,
            },
        },
    ]
}

/// RULE (the first half): what a read's encryption parameters say about the REQUEST is answered
/// before the address is resolved, so ONE refusal answers a key the bucket holds nothing at, an
/// object stored in the clear, and an object sealed under a key of its own alike.
///
/// Three addresses per row, over all three reads, which is what makes this an assertion about the
/// ORDER rather than about one request: an answer that depended on the version would differ
/// between them.
#[tokio::test]
async fn a_read_answers_its_own_encryption_parameters_before_the_address_it_names() {
    let router = router();
    let name = "read-parameter-precedence";
    bucket_permitting_customer_keys(&router, name).await;
    let sealing = presenting(&customer_key(21));
    let sealed = put_object(&router, name, "sealed.bin", BODY, &borrowed(&sealing)).await;
    assert_eq!(
        sealed.status, 200,
        "the sealed object must be stored first, got {} with body {:?}",
        sealed.status,
        text(&sealed)
    );
    let plain = put_object(&router, name, "clear.bin", BODY, &[]).await;
    assert_eq!(
        plain.status, 200,
        "the object stored in the clear must be stored first, got {} with body {:?}",
        plain.status,
        text(&plain)
    );

    for row in request_faults() {
        let headers = borrowed(&row.headers);
        // (the address the read names, whether it holds nothing)
        for (address, absent) in [
            ("never-written.bin", true),
            ("clear.bin", false),
            ("sealed.bin", false),
        ] {
            for read in READS {
                let case = format!("{}, addressing {address:?}", row.case);
                let answer = drive(&router, read, name, address, &headers).await;
                assert_refused(&case, read, &answer, &row.refused.against(read, absent));
            }
        }
    }
}

/// One row of the stored-version table: the case, the address it reads, the key it presents
/// (`None` for a read presenting none), the document the two reads that HAVE one carry, and the
/// status the metadata read answers — which is the document's own status except where the
/// parameters do not DESCRIBE the version the address holds, since a `HEAD` has no document to
/// say which description was asked for ([`super::customer_key_metadata_read`] and
/// [`super::access_checks_before_encryption_keys`] pin that rule over its own table).
struct AgainstTheVersion {
    case: &'static str,
    address: &'static str,
    presented: Option<u8>,
    document: Refused,
    metadata_status: u16,
}

/// RULE (the second half): parameters that are usable on the request's own terms are answered
/// AGAINST the version the address resolved to — so a read of an address holding nothing is
/// answered about the absent object, one whose parameters do not apply to the version is told so,
/// and one presenting no key for a sealed version is told the object was stored encrypted.
///
/// The rows differ along what the address holds and which key the read presents. The key the
/// object WAS sealed with opens it through all three reads, which is what proves the refusals are
/// about the parameters presented rather than about the reads themselves.
#[tokio::test]
async fn usable_encryption_parameters_are_answered_against_the_version_the_address_holds() {
    let router = router();
    let name = "read-parameter-version";
    bucket_permitting_customer_keys(&router, name).await;
    let sealing = presenting(&customer_key(31));
    let sealed = put_object(&router, name, "sealed.bin", BODY, &borrowed(&sealing)).await;
    assert_eq!(
        sealed.status, 200,
        "the sealed object must be stored first, got {} with body {:?}",
        sealed.status,
        text(&sealed)
    );
    let plain = put_object(&router, name, "clear.bin", BODY, &[]).await;
    assert_eq!(
        plain.status, 200,
        "the object stored in the clear must be stored first, got {} with body {:?}",
        plain.status,
        text(&plain)
    );

    let rows = [
        AgainstTheVersion {
            case: "a usable key for an address holding nothing",
            address: "never-written.bin",
            presented: Some(31),
            document: Refused {
                status: 404,
                code: NO_SUCH_KEY,
                message: NO_SUCH_KEY_MESSAGE.to_string(),
                argument: None,
                value: None,
            },
            metadata_status: 404,
        },
        AgainstTheVersion {
            case: "a usable key for a version sealed with none",
            address: "clear.bin",
            presented: Some(31),
            document: Refused {
                status: 400,
                code: INVALID_REQUEST,
                message: KEY_NOT_APPLICABLE_MESSAGE.to_string(),
                argument: None,
                value: None,
            },
            // Parameters that do not apply to the version describe no object this address
            // holds, and a metadata read says so with its status alone (recorded behaviour).
            metadata_status: 404,
        },
        AgainstTheVersion {
            case: "no key at all for a version sealed with one",
            address: "sealed.bin",
            presented: None,
            document: Refused {
                status: 400,
                code: INVALID_REQUEST,
                message: KEY_REQUIRED_MESSAGE.to_string(),
                argument: None,
                value: None,
            },
            // The plaintext of a sealed version comes of its key, so a read presenting none
            // describes nothing of it — the same status its PARTS are read with (recorded
            // behaviour).
            metadata_status: 404,
        },
    ];

    for row in rows {
        let presented = row.presented.map(|seed| presenting(&customer_key(seed)));
        let headers = presented.as_deref().map(borrowed).unwrap_or_default();
        for read in READS {
            let answer = drive(&router, read, name, row.address, &headers).await;
            let expected = Refused {
                status: match read {
                    Read::Metadata => row.metadata_status,
                    _ => row.document.status,
                },
                code: row.document.code,
                message: row.document.message.clone(),
                argument: row.document.argument,
                value: row.document.value.clone(),
            };
            assert_refused(row.case, read, &answer, &expected);
        }
    }

    // The key the object WAS sealed with opens it through every one of the three reads: its
    // bytes, its metadata, and the attributes computed off that same representation.
    let own = borrowed(&sealing);
    for read in READS {
        let served = drive(&router, read, name, "sealed.bin", &own).await;
        assert_eq!(
            served.status, 200,
            "case \"the key the object was sealed with\" ({read:?}): expected HTTP 200, got {} \
             with body {:?}",
            served.status,
            text(&served)
        );
    }
    let served = drive(&router, Read::Object, name, "sealed.bin", &own).await;
    assert_eq!(
        text(&served),
        String::from_utf8_lossy(BODY),
        "case \"the key the object was sealed with\" (Object): expected the stored bytes, got \
         {:?}",
        text(&served)
    );
    let reported = drive(&router, Read::Attributes, name, "sealed.bin", &own).await;
    assert_eq!(
        reported.element("ETag"),
        sealed
            .header("ETag")
            .map(|tag| tag.trim_matches('"').to_string()),
        "case \"the key the object was sealed with\" (Attributes): expected the entity tag the \
         write reported, got body {:?}",
        text(&reported)
    );
}

/// RULE, at the OTHER address a read can name nothing at: the BUCKET. The same split holds — a
/// read whose parameters are unusable on the request's own terms is answered about them whatever
/// bucket it named, and one whose parameters are usable is answered about the bucket that is not
/// there.
///
/// Pinned on its own because the bucket is resolved later than the request's own members and
/// earlier than the key: this is the precedence the two checks above have against the ABSENT
/// bucket, so a later reader knows it was chosen rather than incidental.
#[tokio::test]
async fn a_read_naming_a_bucket_that_is_not_there_is_answered_about_its_own_parameters_first() {
    let router = router();
    // One bucket exists, so what the reads below name is a bucket this emulator holds nothing
    // under rather than an empty store.
    bucket_permitting_customer_keys(&router, "read-parameter-elsewhere").await;
    let absent = "read-parameter-absent-bucket";

    // A set that is usable on the request's own terms: the answer is about the bucket.
    let usable = presenting(&customer_key(41));
    for read in READS {
        let answer = drive(&router, read, absent, "any.bin", &borrowed(&usable)).await;
        assert_refused(
            "a usable key against a bucket that is not there",
            read,
            &answer,
            &Refused {
                status: 404,
                code: "NoSuchBucket",
                message: "The specified bucket does not exist".to_string(),
                argument: None,
                value: None,
            },
        );
    }

    // And every set that is NOT: the answer is about the members, the same one the three
    // addresses of the first table earn — except for the metadata read, whose answer about an
    // address that is not there is the status that says so.
    for row in request_faults() {
        let headers = borrowed(&row.headers);
        for read in READS {
            let case = format!("{}, naming a bucket that is not there", row.case);
            let answer = drive(&router, read, absent, "any.bin", &headers).await;
            assert_refused(&case, read, &answer, &row.refused.against(read, true));
        }
    }
}
