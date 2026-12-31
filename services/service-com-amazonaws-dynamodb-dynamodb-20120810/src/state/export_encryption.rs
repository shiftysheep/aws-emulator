// SPDX-License-Identifier: CC0-1.0

//! The server-side encryption one table export's objects are STORED under.
//!
//! "Type of encryption used on the bucket where export data will be stored. Valid values for
//! S3SseAlgorithm are: AES256 - server-side encryption with Amazon S3 managed keys, KMS -
//! server-side encryption with KMS managed keys"
//! (`ExportTableToPointInTime$S3SseAlgorithm`), with "the ID of the KMS managed key used to
//! encrypt the S3 bucket where export data will be stored (if applicable)" beside it
//! (`$S3SseKmsKeyId`) — so an export's write ASKS the destination for an encryption, and the
//! objects it leaves behind are the ones the object store sealed under what it asked for.
//! That is what every reader of those objects then reports, `HeadObject` and `GetObject`
//! included. A request that asked for NO encryption leaves it to the destination bucket's own
//! default encryption configuration, like every other write into that bucket.
//!
//! The two services spell one encryption differently — this surface's `KMS` is the
//! `ServerSideEncryption` value `aws:kms` of the store the objects land in — so the value the
//! request asked for is translated ONCE, here, rather than echoed into another service's
//! record of an object.
//!
//! The KEY an SSE-KMS write is performed under is resolved against KMS exactly as a client's
//! own object write resolves it ([`write_key`]): the reference names one key whichever of its
//! spellings it took, so what the object records — and every reader of it reports — is that
//! key. A reference KMS mints no data key under is a write the export task cannot make at
//! all, so it fails the task ([`ExportFailure`]) rather than leaving objects recorded as
//! sealed under a key that does not exist.

use ::service_com_amazonaws_s3_amazons3::state::sse_kms::{write_key, WriteKey};
use ::service_com_amazonaws_s3_amazons3::state::{
    service_state as object_store, written_object_encryption, ObjectEncryption,
    DEFAULT_SSE_ALGORITHM, KMS_SSE_ALGORITHMS,
};

use super::*;

/// What `export` ASKED the destination to encrypt its objects with, in the object store's own
/// `ServerSideEncryption` values — `None` for an export that asked for no encryption at all,
/// whose objects are stored under the destination bucket's default encryption configuration.
///
/// Which of this surface's two values the data lands under is the record's own resolution
/// ([`Export::s3_sse_algorithm`]), so the encryption the objects carry and the one the export
/// readers report cannot drift apart: an export that named a KMS key and no algorithm landed
/// under KMS-managed encryption, and that is what both answer.
pub fn requested_export_encryption(export: &Export) -> Option<ObjectEncryption> {
    requested_destination_encryption(
        export.request.s3_sse_algorithm.as_deref(),
        export.request.s3_sse_kms_key_id.as_deref(),
    )
}

/// The `S3SseAlgorithm` a destination's objects really land under, for a request that stated
/// one, one that pointed only at a KMS key, and one that stated neither.
///
/// ONE rule for every surface of this service that writes objects into a bucket the request
/// names an encryption for — a table export ([`Export::s3_sse_algorithm`]) and a bulk
/// operation's output ([`super::write_bulk_operation_output`]) — so what the objects are
/// sealed with and what a reader reports cannot drift apart: the algorithm the request named,
/// else the KMS-managed encryption where it pointed at a KMS key
/// ([`S3_SSE_ALGORITHM_KMS`]), and otherwise the S3-managed encryption such a destination
/// carries by default ([`DEFAULT_S3_SSE_ALGORITHM`]).
pub fn resolved_destination_sse_algorithm<'a>(
    s3_sse_algorithm: Option<&'a str>,
    s3_sse_kms_key_id: Option<&str>,
) -> &'a str {
    match (s3_sse_algorithm, s3_sse_kms_key_id) {
        (Some(named), _) => named,
        (None, Some(_)) => S3_SSE_ALGORITHM_KMS,
        (None, None) => DEFAULT_S3_SSE_ALGORITHM,
    }
}

/// Why a destination's encryption members CANNOT both be served, where they cannot: "specify
/// this value when `S3SseAlgorithm` is `KMS`. Don't specify it when the algorithm is `AES256`"
/// (`OutputS3Configuration$S3SseKmsKeyId`, whose algorithm declares the two values `AES256` and
/// `KMS`).
///
/// A request naming a key beside the S3-managed algorithm has asked for two encryptions at
/// once: the objects cannot be sealed both with an Amazon S3 managed key and with the customer
/// key the request named, and resolving it either way would leave the caller believing its
/// output is sealed under something it is not. So such a request is REFUSED, with the
/// `ValidationException` this surface answers a request it cannot serve with and the documented
/// rule as its sentence: the request was not a valid one ([`INVALID_REQUEST_PREFIX`]) and then
/// the pair of members it cannot carry together — the member that may not be carried, the
/// member that rules it out and the value that does so, each member named by the whole path it
/// stands at (the configuration block it belongs to and the member inside it, as the model
/// spells both) and the algorithm quoted. It is FIXED text: the value is the one algorithm the
/// rule is about ([`DEFAULT_S3_SSE_ALGORITHM`]), never the key the request named, so nothing of
/// the request is echoed. It carries no counted envelope, because what is wrong is a pair of
/// members the request cannot carry together rather than one member's value failing a declared
/// bound — which is how this surface's other refusals read ([`INVALID_BULK_OPERATION_ARN`],
/// [`BULK_OPERATION_IDEMPOTENT_PARAMETER_MISMATCH_MESSAGE`]).
///
/// `None` for every pair that CAN be served: the algorithm alone, the key alone (an output
/// sealed under that key, which is the resolution [`resolved_destination_sse_algorithm`]
/// makes), the key beside `KMS`, and neither member at all.
pub fn output_encryption_defect(
    s3_sse_algorithm: Option<&str>,
    s3_sse_kms_key_id: Option<&str>,
) -> Option<RequestError> {
    let named_a_key = s3_sse_kms_key_id.is_some();
    (named_a_key && s3_sse_algorithm == Some(DEFAULT_S3_SSE_ALGORITHM)).then(|| {
        RequestError::Validation(format!(
            "{INVALID_REQUEST_PREFIX}Cannot provide \
             {OUTPUT_CONFIGURATION_MEMBER}.{S3_SSE_KMS_KEY_ID_MEMBER} when \
             {OUTPUT_CONFIGURATION_MEMBER}.{S3_SSE_ALGORITHM_MEMBER} is \
             '{DEFAULT_S3_SSE_ALGORITHM}'"
        ))
    })
}

/// The configuration block those two members stand in, and the members themselves, as the model
/// spells all three (`smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#OutputS3Configuration")` gives `S3SseAlgorithm` and
/// `S3SseKmsKeyId`, carried by `StartBulkPutItems$OutputS3Configuration`) — the sentence above
/// names each member by its whole path, so a caller is told which configuration block is at
/// fault rather than only which member name.
const OUTPUT_CONFIGURATION_MEMBER: &str = "OutputS3Configuration";
const S3_SSE_ALGORITHM_MEMBER: &str = "S3SseAlgorithm";
const S3_SSE_KMS_KEY_ID_MEMBER: &str = "S3SseKmsKeyId";

/// What a request that named an encryption for the objects it writes ASKED the destination
/// for, in the object store's own `ServerSideEncryption` values — `None` for a request that
/// named neither an algorithm nor a key, whose objects are stored under the destination
/// bucket's default encryption configuration.
pub fn requested_destination_encryption(
    s3_sse_algorithm: Option<&str>,
    s3_sse_kms_key_id: Option<&str>,
) -> Option<ObjectEncryption> {
    if s3_sse_algorithm.is_none() && s3_sse_kms_key_id.is_none() {
        return None;
    }
    if resolved_destination_sse_algorithm(s3_sse_algorithm, s3_sse_kms_key_id)
        == S3_SSE_ALGORITHM_KMS
    {
        return Some(ObjectEncryption {
            // The single-layer KMS value of the store the objects land in, named from that
            // service rather than spelled again here.
            sse_algorithm: Some(KMS_SSE_ALGORITHMS[0].to_string()),
            // "The ID of the KMS managed key used to encrypt the S3 bucket where export data
            // will be stored" (`$S3SseKmsKeyId`), as the request stated it — resolved to the
            // key itself by [`destination_object_encryption`]. A request that named none is
            // sealed under the managed key for the destination service, which is the same
            // resolution an object write naming no key makes.
            kms_key_id: s3_sse_kms_key_id.map(str::to_string),
            // Neither surface supplies an encryption context, an S3 Bucket Key or a
            // customer-provided key: the two members above are all they carry.
            ..ObjectEncryption::default()
        });
    }
    Some(ObjectEncryption {
        // "AES256 - server-side encryption with Amazon S3 managed keys" is the object store's
        // own value for that encryption, which is why it needs no translation.
        sse_algorithm: Some(DEFAULT_SSE_ALGORITHM.to_string()),
        ..ObjectEncryption::default()
    })
}

/// The encryption this export's objects are STORED under, resolved against the destination
/// and against KMS — or why the write cannot be performed at all.
///
/// Three resolutions, in the order a write of the same objects by a client would make them:
///
/// * an export that asked for an encryption is stored under what it asked for
///   ([`requested_export_encryption`]);
/// * one that asked for none inherits the destination bucket's default encryption
///   configuration, which is the rule every writer into that store settles by
///   ([`written_object_encryption`]);
/// * and an SSE-KMS write's key reference is resolved to the key itself through KMS
///   ([`write_key`]), which is also where a key KMS mints no data key under refuses the write
///   — reported as the task's own failure, under the code and the sentence KMS raised.
///
/// Settled BEFORE the objects are rendered, because the entity tag the manifest reports for
/// the data file is the tag the object store records for an object sealed this way
/// ([`exported_objects`]).
///
/// LOCKING: the object store's guard is released before KMS is asked, so no request holds the
/// two in opposite orders.
pub fn export_object_encryption<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    export: &Export,
) -> Result<ObjectEncryption, ExportFailure> {
    destination_object_encryption(
        engine,
        region,
        &export.request.s3_bucket,
        export.request.s3_sse_algorithm.as_deref(),
        export.request.s3_sse_kms_key_id.as_deref(),
    )
}

/// The same resolution for ANY destination this service writes objects into: the encryption
/// the request named for `bucket`, resolved against that bucket and against KMS — or why the
/// write cannot be performed at all.
///
/// The one place the three resolutions above are made, so a bulk operation's output objects
/// and an export's snapshot are sealed by the same rule.
pub fn destination_object_encryption<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    bucket: &str,
    s3_sse_algorithm: Option<&str>,
    s3_sse_kms_key_id: Option<&str>,
) -> Result<ObjectEncryption, ExportFailure> {
    let asked = match requested_destination_encryption(s3_sse_algorithm, s3_sse_kms_key_id) {
        Some(asked) => asked,
        None => bucket_default_encryption(engine, bucket),
    };
    match write_key(engine, region, &asked) {
        WriteKey::Resolved(key) => Ok(ObjectEncryption {
            kms_key_id: Some(key),
            ..asked
        }),
        // Nothing was asked of KMS: the write is not SSE-KMS, or there is no KMS store on
        // this engine to resolve the reference against, so the objects are stored under what
        // the request asked for, unresolved.
        WriteKey::Unasked => Ok(asked),
        WriteKey::Refused(relay) => Err(ExportFailure {
            code: relay.code.to_string(),
            message: relay.message,
        }),
    }
}

/// The default encryption configuration of the bucket an export writes into, as the object
/// store holds it — and no encryption at all where that store holds no such bucket, which is
/// a destination the task fails against anyway ([`EXPORT_FAILURE_NO_SUCH_BUCKET`]).
///
/// The guard is taken and released here, so the caller asks KMS with no lock of either store
/// held.
fn bucket_default_encryption<Eng: Send + Sync + 'static>(
    engine: &Eng,
    bucket: &str,
) -> ObjectEncryption {
    let Some(state) = object_store(engine) else {
        return ObjectEncryption::default();
    };
    let store = state.lock();
    written_object_encryption(&store, bucket, None)
}
