// SPDX-License-Identifier: CC0-1.0

//! What a call is refused for AHEAD of its request document, for the operations that publish
//! such a refusal.
//!
//! S3 does not let a schema refusal speak first. A request whose document does not validate
//! against the published schema and whose addressed resource is ALSO absent, or in a state the
//! operation requires it not to be in, is refused about the RESOURCE — and a payload element
//! the published schema names that the operation does not support is refused as that element,
//! not as a shape the service cannot read. Each of those refusals carries its own code, its
//! own status and the contextual members its class names the resource by, which is what a
//! client branches on; the schema refusal carries one code, one 400 and one fixed sentence
//! about XML.
//!
//! A handler already answers these in this order: every operation of this crate resolves the
//! bucket and the object it addresses, and judges the state it requires of them, before it
//! reads anything its payload asks for. What a handler cannot do is answer at all for a
//! request whose document the codec could not BUILD its input from — the framework refuses
//! such a request before any handler runs. The judges here are those same refusals, read off
//! the request, consulted by [`super::readable_document::ReadableDocument`] exactly when the
//! document failed to read.
//!
//! Each judge reads the request through the notes the document read recorded — the bucket and
//! the object the request addresses (`crate::state::addressed_bucket`) and the document as it
//! arrived (`crate::service::wire::request_document`) — so the address it judges is the one
//! the operation behind it would have been handed, in either addressing style.

use std::sync::Arc;

use aws_smithy_runtime_api::http::Request as RtRequest;

use super::readable_document::{AheadJudge, AheadOfTheDocument};
use crate::scaffolded::ErrorDetail;

impl AheadOfTheDocument {
    /// A refusal carrying its code, its published status and its sentence, about no resource
    /// the error document has a member for.
    fn new(code: &'static str, status: u16, message: impl Into<String>) -> Self {
        Self {
            code,
            status,
            message: message.into(),
            detail: None,
        }
    }

    /// The same, naming the resource its class's error document carries.
    #[must_use]
    fn naming(mut self, detail: ErrorDetail) -> Self {
        self.detail = Some(detail);
        self
    }
}

/// The status S3's published error list carries for a resource that is not there: 404, the
/// status `NoSuchBucket` goes out at — and the one `NoSuchKey` carries too
/// ([`crate::state::NO_SUCH_KEY_STATUS`]).
const NOT_FOUND_STATUS: u16 = crate::state::NO_SUCH_KEY_STATUS;

/// The 404 every bucket-scoped call of this service answers an address this emulator holds no
/// bucket for, naming the bucket in the `<BucketName>` its document carries — worded through
/// the one place that chooses this code's sentence for the surface the name belongs to
/// ([`crate::state::no_such_bucket_message`]).
fn no_such_bucket(bucket: &str) -> AheadOfTheDocument {
    AheadOfTheDocument::new(
        crate::state::NO_SUCH_BUCKET_CODE,
        NOT_FOUND_STATUS,
        crate::state::no_such_bucket_message(bucket),
    )
    .naming(ErrorDetail::Bucket(bucket.to_string()))
}

/// The 404 an object-scoped call answers an address whose bucket this emulator holds but whose
/// object it does not, naming the key — and the version the request named — in the members
/// `NoSuchKey`'s document carries them in
/// (`crate::scaffolded::OBJECT_SCOPED_ERROR_CODES`).
fn no_such_key(key: &str, version_id: Option<&str>) -> AheadOfTheDocument {
    AheadOfTheDocument::new(
        crate::state::NO_SUCH_KEY_CODE,
        NOT_FOUND_STATUS,
        crate::state::NO_SUCH_KEY_MESSAGE,
    )
    .naming(ErrorDetail::Object {
        key: key.to_string(),
        version_id: version_id.map(str::to_string),
    })
}

/// What `operation` is refused for ahead of its request document, or `None` for one that
/// publishes no such refusal — in which case a document the published schema cannot read is
/// answered by the schema refusal alone.
///
/// ONE catalog, so which operations judge their resource ahead of their document is stated in
/// a single place rather than at each row of the routing tables.
pub fn judge<Eng: Send + Sync + 'static>(operation: &str, engine: &Arc<Eng>) -> Option<AheadJudge> {
    match operation {
        "PutBucketReplication" => Some(replication_precondition(engine)),
        "RestoreObject" => Some(restorable_object(engine)),
        "UpdateObjectEncryption" => Some(object_encryption_target(engine)),
        _ => None,
    }
}

/// What `RestoreObject` is refused for ahead of its `RestoreRequest`: the `versionId` it names,
/// the OBJECT it addresses, and the storage class that object is in.
///
/// "Restores an archived copy of an object back into Amazon S3" (this operation's own
/// documentation): only an object that IS archived has a copy to restore, so a version in any
/// other storage class bars the call whatever the request asks for — the STATE the object is in
/// is what refuses it, which is `InvalidObjectState` at its own 403 with the class the version
/// is actually in named in the member that error document carries it in. A schema refusal in
/// its place is a 400 about XML: retry logic keyed on the object-state 403 never fires for it.
///
/// The same judgement the handler makes, in the same place in the order
/// (`crate::ops::restore_object`, which resolves the address and the class before it reads a
/// single member of the request's document), kept for a request whose document never reaches
/// it.
///
/// A version that is a DELETE MARKER is left alone: the bucket holds that version, and what an
/// object-level call on a marker earns carries headers of its own
/// (`crate::scaffolded::Scaffolded::delete_marker_method_not_allowed`), which the handler
/// answers.
pub fn restorable_object<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> AheadJudge {
    let engine = Arc::clone(engine);
    Box::new(move |_req: &RtRequest| {
        let addressed = crate::state::addressed_bucket::addressed()?;
        let object = crate::state::addressed_bucket::addressed_object()?;
        if let Some(refusal) = malformed_version_id(object.version_id.as_deref()) {
            return Some(refusal);
        }
        let state = crate::state::service_state(&*engine)?;
        let store = state.lock();
        let Some(bucket) = store.bucket(&addressed) else {
            return Some(no_such_bucket(&addressed));
        };
        let version_id = object.version_id.as_deref();
        if version_id
            .and_then(|named| bucket.delete_marker_version(&object.key, named))
            .is_some()
        {
            return None;
        }
        let Some(held) = bucket.addressed_object(&object.key, version_id) else {
            return Some(match version_id {
                Some(_) => no_such_version(&object.key, version_id),
                None => no_such_key(&object.key, version_id),
            });
        };
        if crate::state::ARCHIVED_STORAGE_CLASSES.contains(&held.storage_class.as_str()) {
            return None;
        }
        Some(
            AheadOfTheDocument::new(
                crate::state::INVALID_OBJECT_STATE_CODE,
                crate::state::INVALID_OBJECT_STATE_STATUS,
                crate::state::RESTORE_NOT_ALLOWED_MESSAGE,
            )
            .naming(ErrorDetail::StorageClass(held.storage_class.clone())),
        )
    })
}

/// The refusal a `versionId` that is not SHAPED like a version id earns ahead of the request's
/// document, or `None` for a request that named a well-formed one — or none at all.
///
/// A token that is not a version id names no version of anything
/// ([`crate::state::version_id_is_well_formed`] decides it), so it is a malformed ARGUMENT of
/// the request rather than anything about the resource it addressed: the same
/// `InvalidArgument` every handler of this service that takes a `versionId` answers one with
/// ([`crate::scaffolded::Scaffolded::invalid_version_id`]), naming the parameter and echoing
/// the token. Judged FIRST of everything a judge here judges, and so ahead of the document and
/// of every state the operation requires: the parameter's FORM is a statement about the
/// request alone, which is what keeps a client from being told its XML is malformed, or its
/// object missing, when what it has to change is the version id it supplied.
fn malformed_version_id(version_id: Option<&str>) -> Option<AheadOfTheDocument> {
    let rejected = version_id
        .filter(|version_id| !crate::state::version_id_is_well_formed(version_id))?;
    Some(
        AheadOfTheDocument::new(
            crate::state::INVALID_ARGUMENT_CODE,
            crate::state::INVALID_ARGUMENT_STATUS,
            crate::state::invalid_version_id_message(rejected),
        )
        .naming(ErrorDetail::Argument {
            name: crate::state::VERSION_ID_ARGUMENT.to_string(),
            value: Some(rejected.to_string()),
        }),
    )
}

/// The 404 for an address naming a VERSION the bucket does not hold, which is the not-found
/// code S3 publishes for a version rather than for a key.
fn no_such_version(key: &str, version_id: Option<&str>) -> AheadOfTheDocument {
    AheadOfTheDocument::new(
        crate::state::NO_SUCH_VERSION_CODE,
        NOT_FOUND_STATUS,
        crate::state::NO_SUCH_VERSION_MESSAGE,
    )
    .naming(ErrorDetail::Object {
        key: key.to_string(),
        version_id: version_id.map(str::to_string),
    })
}

/// What `UpdateObjectEncryption` is refused for ahead of its payload: the `versionId` it names,
/// the OBJECT it addresses, and then what that payload asks for — the encryption type it names
/// as the object's new one, and the S3 Bucket Key flag it names beside it.
///
/// Each is a refusal that operation's own handler makes for a payload the codec could read —
/// the address is resolved before anything the request asks for is read, and the payload's
/// type and flag are what the request asks for — so this is the same order, kept for a request
/// whose payload the codec could not read at all. Its payload is a UNION of exactly one member
/// (`smithy_query(query="shape",shape="ObjectEncryption")`), so every document naming another
/// encryption type is one the codec builds nothing from, and the flag is a boolean, so text in
/// no spelling of that lexical space is another.
pub fn object_encryption_target<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> AheadJudge {
    let engine = Arc::clone(engine);
    Box::new(move |_req: &RtRequest| {
        let addressed = crate::state::addressed_bucket::addressed()?;
        let object = crate::state::addressed_bucket::addressed_object()?;
        if let Some(refusal) = malformed_version_id(object.version_id.as_deref()) {
            return Some(refusal);
        }
        let state = crate::state::service_state(&*engine)?;
        let store = state.lock();
        let Some(bucket) = store.bucket(&addressed) else {
            return Some(no_such_bucket(&addressed));
        };
        let version_id = object.version_id.as_deref();
        let held = match version_id {
            None => bucket.current_version(&object.key),
            Some(version_id) => bucket.stored_version(&object.key, version_id),
        };
        if held.is_none() {
            return Some(no_such_key(&object.key, version_id));
        }
        drop(store);
        // The TYPE the payload asks the object to be re-encrypted under, as the document
        // spelled it: a type the API publishes for this payload that this operation does not
        // accept as a target is refused as that type. A union's set member is the one child
        // element of its container, read through the crate's one reading of a document's
        // elements ([`crate::state::document_root_child_element`]).
        let document = crate::service::wire::request_document()?;
        let named = crate::state::document_root_child_element(&document)?;
        if let Some(refusal) = unsupported_target_type(&named) {
            return Some(refusal);
        }
        // And the target KEY that type names, which the member publishes in ONE form — the full
        // KMS key ARN (`SSEKMSEncryption$KMSKeyArn`: "you must specify the full Amazon Web
        // Services KMS key ARN. The KMS key ID and KMS key alias aren't supported") — so a value
        // outside it names no key to re-encrypt onto, worded by the one place that judges such a
        // value ([`crate::state::invalid_target_kms_key_arn_message`]). Before the flag below,
        // because a payload that names no usable key asks for nothing the flag could qualify.
        if let Some(submitted) = crate::service::wire::spelled_in_request(KMS_KEY_ARN_ELEMENT) {
            if !crate::state::is_kms_key_arn(submitted.trim()) {
                return Some(AheadOfTheDocument::new(
                    crate::state::INVALID_REQUEST_CODE,
                    crate::state::INVALID_REQUEST_STATUS,
                    crate::state::invalid_target_kms_key_arn_message(submitted.trim()),
                ));
            }
        }
        // And the S3 BUCKET KEY the payload asks that type to be applied with, whose published
        // values are two words and nothing else (`SSEKMSEncryption$BucketKeyEnabled`: "Valid
        // Values: `true` | `false`"), so text outside that pair asks for neither setting and is
        // refused as the value it carried rather than as a document the schema cannot read.
        unusable_bucket_key_flag().map(|message| {
            AheadOfTheDocument::new(
                crate::state::INVALID_REQUEST_CODE,
                crate::state::INVALID_REQUEST_STATUS,
                message,
            )
        })
    })
}

/// The element an encryption payload names the target KMS key in, as the model names it
/// (`SSEKMSEncryption$KMSKeyArn`, which carries no `@xmlName` of its own, so the member name IS
/// the element).
const KMS_KEY_ARN_ELEMENT: &str = "KMSKeyArn";

/// Why the S3 Bucket Key flag of an encryption payload cannot be used, or `None` for a payload
/// that states a value it can be — or names the flag at all.
///
/// The element publishes TWO values and nothing else
/// (`SSEKMSEncryption$BucketKeyEnabled`: "Valid Values: `true` | `false`"), so the numeric
/// spellings the boolean lexical space also admits ([`crate::state::DOCUMENT_BOOLEAN_SPELLINGS`])
/// are outside what this member takes and earn the same refusal as a word that is no boolean at
/// all — recorded behaviour for both. The CASE of either word is not part of what it states: S3
/// applies the setting a document spells `TRUE` (recorded behaviour, which is why that spelling
/// is folded onto the word before the codec reads it,
/// `crate::service::wire::XML_CASED_BOOLEAN_DOCUMENT_ELEMENTS`), so refusing it would refuse a
/// request AWS serves. The sentence is FIXED around the element it is about and
/// the text that element carried, which is read as the request SPELLED it
/// ([`crate::service::wire::spelled_in_request`]): the codec folds and parses the value, so what
/// the caller wrote survives only in the document.
///
/// `pub`: the refusal is the same whether the payload reached the operation or not, so the
/// handler that re-encrypts an object answers it from here rather than wording it a second way
/// (`crate::ops::update_object_encryption`).
#[must_use]
pub fn unusable_bucket_key_flag() -> Option<String> {
    let spelled = crate::service::wire::spelled_in_request(BUCKET_KEY_ENABLED_ELEMENT)?;
    let stated = spelled.trim();
    if stated.eq_ignore_ascii_case(crate::state::DOCUMENT_BOOLEAN_TRUE)
        || stated.eq_ignore_ascii_case(crate::state::DOCUMENT_BOOLEAN_FALSE)
    {
        return None;
    }
    Some(unusable_boolean_message(BUCKET_KEY_ENABLED_ELEMENT, &spelled))
}

/// The element an encryption payload names the S3 Bucket Key setting in, as the model names it
/// (`SSEKMSEncryption$BucketKeyEnabled`, which carries no `@xmlName` of its own, so the member
/// name IS the element).
const BUCKET_KEY_ENABLED_ELEMENT: &str = "BucketKeyEnabled";

/// The `<Message>` S3 answers a boolean element of a request document whose text states no
/// boolean: the element it is about, the two words that element publishes, and the text the
/// request spelled.
///
/// Recorded behaviour, and FIXED text around those two variable parts — the element a client
/// has to change and the value it sent, which is what tells it which element of its document is
/// at fault where the schema refusal names none.
fn unusable_boolean_message(element: &str, spelled: &str) -> String {
    format!(
        "{element} must be '{}' or '{}'. Invalid value: {spelled}",
        crate::state::DOCUMENT_BOOLEAN_TRUE,
        crate::state::DOCUMENT_BOOLEAN_FALSE,
    )
}

/// The refusal a target encryption type `named` earns, or `None` for the one type this
/// operation accepts and for an element that names no encryption type at all.
///
/// Three published types are not targets this operation accepts, and the API says so in two
/// sentences:
///
/// * SSE-S3, which the payload's own documentation publishes beside the one member the union
///   declares ("Valid Values: `SSES3` | `SSEKMS`",
///   `smithy_query(query="shape",shape="ObjectEncryption")`) and which the operation states
///   outright it will not take ("you cannot specify SSE-S3 encryption as the requested new
///   encryption type"). Recorded behaviour words that one as a statement about the TYPE the
///   request named, which is the one variable part of the sentence
///   ([`unsupported_target_type_message`]);
/// * DSSE-KMS and SSE-C, the two the operation's own list of `InvalidRequest` messages names
///   as types it does not update to, under the sentence it publishes for them
///   ([`UNSUPPORTED_TARGET_FAMILY_MESSAGE`]).
///
/// An element naming none of them, and the member the union does declare, are left alone: the
/// first is a document the published schema cannot read at all and the second is the payload
/// this operation serves.
fn unsupported_target_type(named: &str) -> Option<AheadOfTheDocument> {
    if SSE_S3_TARGET_TYPES.contains(&named) {
        return Some(AheadOfTheDocument::new(
            crate::state::INVALID_REQUEST_CODE,
            crate::state::INVALID_REQUEST_STATUS,
            unsupported_target_type_message(named),
        ));
    }
    if UNSUPPORTED_TARGET_FAMILIES.contains(&named) {
        return Some(AheadOfTheDocument::new(
            crate::state::INVALID_REQUEST_CODE,
            crate::state::INVALID_REQUEST_STATUS,
            UNSUPPORTED_TARGET_FAMILY_MESSAGE,
        ));
    }
    None
}

/// How the payload names server-side encryption with Amazon S3 managed keys: the value the
/// union's own documentation publishes (`SSES3`) and the hyphenated spelling S3's documents
/// and clients write it in, which is the form the member the union DOES declare carries
/// (`ObjectEncryption$SSEKMS`'s `@xmlName` is `SSE-KMS`).
const SSE_S3_TARGET_TYPES: [&str; 2] = ["SSE-S3", "SSES3"];

/// And the two encryption types this operation's own list of `InvalidRequest` messages names
/// as targets it does not update to, each spelled as that list spells it.
const UNSUPPORTED_TARGET_FAMILIES: [&str; 2] = ["DSSE-KMS", "SSE-C"];

/// The `<Message>` S3 answers a target encryption type it publishes but does not update to.
///
/// Recorded behaviour: FIXED text around the quoted type, which is the one variable part and
/// comes from the request's own document — the sentence states which type was asked for and
/// nothing else about the object, the bucket or the key.
fn unsupported_target_type_message(encryption_type: &str) -> String {
    format!("Target encryption type '{encryption_type}' is not supported.")
}

/// The sentence this operation publishes for the other two: "the `UpdateObjectEncryption`
/// operation doesn't support updating the encryption type to DSSE-KMS or SSE-C. Modify the
/// request to specify SSE-KMS for the updated encryption type, and then try again."
/// (`smithy_query(query="doc",shape="UpdateObjectEncryption")`, its list of `InvalidRequest`
/// messages). FIXED text, naming both types and what to send instead.
const UNSUPPORTED_TARGET_FAMILY_MESSAGE: &str =
    "The UpdateObjectEncryption operation doesn't support updating the encryption type to \
     DSSE-KMS or SSE-C. Modify the request to specify SSE-KMS for the updated encryption \
     type, and then try again.";

/// What `PutBucketReplication` is refused for ahead of its configuration document: the BUCKET
/// it addresses, and the versioning state a replication configuration requires of it.
///
/// "Replication requires versioning to be enabled on both the source and destination buckets"
/// (Amazon S3 User Guide, *Replication requirements*; this operation's own documentation points
/// at the same requirement), so a bucket without it can carry no replication configuration
/// whatever the document says — which is a request S3 cannot carry out rather than a payload it
/// cannot read. The same judgement the handler makes, in the same place in the order
/// (`crate::ops::put_bucket_replication`, which answers it before a single rule of the
/// configuration is read), kept for a request whose document never reaches it.
pub fn replication_precondition<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> AheadJudge {
    let engine = Arc::clone(engine);
    Box::new(move |_req: &RtRequest| {
        let addressed = crate::state::addressed_bucket::addressed()?;
        let state = crate::state::service_state(&*engine)?;
        let store = state.lock();
        let Some(bucket) = store.bucket(&addressed) else {
            return Some(no_such_bucket(&addressed));
        };
        if bucket.versioning_enabled() {
            return None;
        }
        Some(AheadOfTheDocument::new(
            crate::state::INVALID_REQUEST_CODE,
            crate::state::INVALID_REQUEST_STATUS,
            crate::state::replication_requires_versioning_message(),
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a `versionId` that is not shaped like a version id is refused as the malformed
    /// argument it is, ahead of anything about the document or the resource — and a well-formed
    /// one is no refusal at all.
    #[test]
    fn a_malformed_version_id_is_refused_as_the_argument_it_is() {
        // The rows differ along what makes the token no version id (a character outside the
        // alphabet an issued id is written in, a token too short, one too wide for the
        // published ceiling, the zero value, and the parameter stated empty), beside the two
        // forms that ARE version ids: an id of the published shape and the literal null
        // version.
        let rows: [(&str, Option<&str>, Option<&str>); 8] = [
            ("no version id at all", None, None),
            (
                "an id of the published shape",
                Some("3HL4kqtJlcpXroDTDmJrmSpXd3dIbrHY"),
                None,
            ),
            ("the null version", Some(crate::state::NULL_VERSION_ID), None),
            (
                "a token carrying a character outside the alphabet",
                Some("3HL4kqtJlcpXroDTDmJ.rmSpXd3dIbrHY"),
                Some(crate::state::INVALID_VERSION_ID_MESSAGE),
            ),
            (
                "a token shorter than any issued id",
                Some("short"),
                Some(crate::state::INVALID_VERSION_ID_MESSAGE),
            ),
            (
                "a token at the published width ceiling",
                Some(&"a".repeat(crate::state::VERSION_ID_WIDTH_CEILING)),
                Some(crate::state::INVALID_VERSION_ID_MESSAGE),
            ),
            (
                "the zero value",
                Some(&"A".repeat(crate::state::VERSION_ID_CHARS)),
                Some(crate::state::INVALID_VERSION_ID_MESSAGE),
            ),
            (
                "the parameter stated empty",
                Some(""),
                Some(crate::state::EMPTY_VERSION_ID_MESSAGE),
            ),
        ];
        for (case, version_id, expected) in rows {
            let refusal = malformed_version_id(version_id);
            let message = refusal.as_ref().map(|refusal| refusal.message.as_str());
            assert_eq!(
                message, expected,
                "case {case:?}: expected the message {expected:?}, got {message:?}"
            );
            let Some(refusal) = refusal else {
                continue;
            };
            assert_eq!(
                refusal.code,
                crate::state::INVALID_ARGUMENT_CODE,
                "case {case:?}: expected the refused argument's own code, got {:?}",
                refusal.code
            );
            assert_eq!(
                refusal.status,
                crate::state::INVALID_ARGUMENT_STATUS,
                "case {case:?}: expected that code's published status, got {}",
                refusal.status
            );
            let named = match &refusal.detail {
                Some(ErrorDetail::Argument { name, value }) => {
                    (name.clone(), value.clone())
                }
                other => panic!("case {case:?}: expected the argument pair, got {other:?}"),
            };
            assert_eq!(
                named,
                (
                    crate::state::VERSION_ID_ARGUMENT.to_string(),
                    version_id.map(str::to_string)
                ),
                "case {case:?}: expected the parameter named and the token echoed, got {named:?}"
            );
        }
    }

    /// RULE: the type a target-encryption payload names is the local name of the one child
    /// element of its container, whatever namespace prefix, attributes or layout the document
    /// wrote it with — and a container that names no child element names no type.
    #[test]
    fn the_named_target_type_is_the_containers_one_child_element() {
        let rows: [(&str, &str, Option<&str>); 6] = [
            (
                "the member the union declares",
                "<ObjectEncryption><SSE-KMS><KMSKeyArn>arn</KMSKeyArn></SSE-KMS></ObjectEncryption>",
                Some("SSE-KMS"),
            ),
            (
                "a type the union does not declare",
                "<ObjectEncryption><SSE-S3></SSE-S3></ObjectEncryption>",
                Some("SSE-S3"),
            ),
            (
                "the same, written self-closing",
                "<ObjectEncryption><SSE-S3/></ObjectEncryption>",
                Some("SSE-S3"),
            ),
            (
                "the same, under a namespace prefix",
                "<s3:ObjectEncryption xmlns:s3=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
                 <s3:SSE-S3/></s3:ObjectEncryption>",
                Some("SSE-S3"),
            ),
            (
                "a container naming nothing",
                "<ObjectEncryption></ObjectEncryption>",
                None,
            ),
            (
                "a container naming nothing, written self-closing",
                "<ObjectEncryption/>",
                None,
            ),
        ];
        for (case, document, expected) in rows {
            let named = crate::state::document_root_child_element(document.as_bytes());
            assert_eq!(
                named.as_deref(),
                expected,
                "case {case:?}: expected the named type {expected:?}, got {named:?}"
            );
        }
    }

    /// RULE: every target encryption type the API publishes for this payload other than the
    /// one member its union declares is refused as a request S3 cannot carry out, naming the
    /// type the request asked for; the declared member and an element that is no published
    /// type are left to the layers behind.
    #[test]
    fn an_unsupported_target_type_is_refused_as_the_type_it_names() {
        let rows: [(&str, Option<&str>); 7] = [
            ("SSE-S3", Some("Target encryption type 'SSE-S3' is not supported.")),
            ("SSES3", Some("Target encryption type 'SSES3' is not supported.")),
            ("DSSE-KMS", Some(UNSUPPORTED_TARGET_FAMILY_MESSAGE)),
            ("SSE-C", Some(UNSUPPORTED_TARGET_FAMILY_MESSAGE)),
            // The one member the union declares, under both the name the codec binds and the
            // name the API publishes.
            ("SSE-KMS", None),
            ("SSEKMS", None),
            // An element that names no encryption type at all.
            ("NotAnEncryptionType", None),
        ];
        for (named, expected) in rows {
            let refusal = unsupported_target_type(named);
            let message = refusal.as_ref().map(|refusal| refusal.message.as_str());
            assert_eq!(
                message, expected,
                "case {named:?}: expected the message {expected:?}, got {message:?}"
            );
            if let Some(refusal) = refusal {
                assert_eq!(
                    refusal.code,
                    crate::state::INVALID_REQUEST_CODE,
                    "case {named:?}: expected the request refusal's own code, got {:?}",
                    refusal.code
                );
                assert_eq!(
                    refusal.status,
                    crate::state::INVALID_REQUEST_STATUS,
                    "case {named:?}: expected that code's published status, got {}",
                    refusal.status
                );
            }
        }
    }
}
