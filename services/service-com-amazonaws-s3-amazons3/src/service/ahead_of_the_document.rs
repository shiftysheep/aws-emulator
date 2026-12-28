// SPDX-License-Identifier: CC0-1.0

//! What a call is refused for AHEAD of its request document, for the operations that publish
//! such a refusal.
//!
//! S3 does not let a schema refusal speak first. A request whose document does not validate
//! against the published schema and whose addressed resource is ALSO absent, or in a state the
//! operation requires it not to be in, is refused about the RESOURCE — and a value the request
//! itself supplies that can name nothing at all is refused as that value, ahead of the resource,
//! not as a shape the service cannot read. Each of those refusals carries its own code, its
//! own status and the contextual members its class names the resource by, which is what a
//! client branches on; the schema refusal carries one code, one 400 and one fixed sentence
//! about XML.
//!
//! A handler already answers these in this order: every operation of this crate judges the
//! identifiers its request supplies, then resolves the bucket and the object it addresses, and
//! judges the state it requires of them, before it reads the settings its payload asks for. What
//! a handler cannot do is answer at all for a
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
        "CompleteMultipartUpload" => Some(completable_upload(engine)),
        "PutBucketReplication" => Some(replication_precondition(engine)),
        "RestoreObject" => Some(restorable_object(engine)),
        "UpdateObjectEncryption" => Some(object_encryption_target(engine)),
        _ => None,
    }
}

/// What `CompleteMultipartUpload` is refused for ahead of its `CompletedMultipartUpload`
/// document: the bucket it addresses, and the UPLOAD the `uploadId` it names addresses in it.
///
/// "Completes a multipart upload by assembling previously uploaded parts" (this operation's own
/// documentation): the call is about ONE upload, named by the `uploadId` it carries and the key
/// it was initiated for, so an id naming no upload in progress bars the call whatever its
/// document lists — which is `NoSuchUpload` at its own 404, with the id the request addressed in
/// the member that error document carries it in. A schema refusal in its place is a 400 about
/// XML: a client that keys on the 404 to re-initiate the upload never fires for it.
///
/// The same judgement the handler makes, in the same place in the order
/// (`crate::ops::complete_multipart_upload`, which resolves the bucket and then the upload
/// before it reads the parts its document lists), kept for a request whose document never
/// reaches it.
pub fn completable_upload<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> AheadJudge {
    let engine = Arc::clone(engine);
    Box::new(move |req: &RtRequest| {
        let addressed = crate::state::addressed_bucket::addressed()?;
        let object = crate::state::addressed_bucket::addressed_object()?;
        // The upload the request addresses, read off the request's own query the way every
        // other reading of that parameter reads it: the codec built nothing, so the parsed
        // input carries none. A request naming no upload at all addresses none, which is a
        // refusal about the request's own parameters rather than about the upload.
        let upload_id = super::sigv4::query_parameter(
            super::wire::request_query(req.uri()),
            super::upload_without_a_key::UPLOAD_ID_PARAMETER,
        )?;
        let state = crate::state::service_state(&*engine)?;
        let store = state.lock();
        let Some(bucket) = store.bucket(&addressed) else {
            return Some(no_such_bucket(&addressed));
        };
        // "An upload is addressed by its id AND the key it was initiated for": an id named under
        // another key names no upload, exactly as the handler resolves it.
        if bucket
            .multipart_upload(&upload_id)
            .is_some_and(|upload| upload.key == object.key)
        {
            return None;
        }
        Some(no_such_upload(&addressed, &upload_id))
    })
}

/// The 404 a multipart call answers an id that names no upload in progress of the bucket it
/// addressed, naming that id in the `<UploadId>` the class's error document carries it in
/// (`crate::scaffolded::UPLOAD_SCOPED_ERROR_CODES`) and worded by the one place that chooses
/// this code's sentence for the surface the bucket's name belongs to
/// ([`crate::state::no_such_upload_message`]).
fn no_such_upload(bucket: &str, upload_id: &str) -> AheadOfTheDocument {
    AheadOfTheDocument::new(
        crate::state::NO_SUCH_UPLOAD_CODE,
        crate::state::NO_SUCH_UPLOAD_STATUS,
        crate::state::no_such_upload_message(bucket),
    )
    .naming(ErrorDetail::Upload(upload_id.to_string()))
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

/// What `UpdateObjectEncryption` is refused for ahead of its payload: the IDENTIFIERS the call
/// supplies — the `versionId` it names and the KMS key its payload asks the object to be
/// re-encrypted onto — then the OBJECT it addresses, and then what that payload asks for: the
/// encryption type it states as the object's new one, and the S3 Bucket Key flag it states
/// beside it.
///
/// An identifier that cannot NAME anything is a statement about the request alone: whichever
/// object the address resolves to, no version is named by a token that is no version id and no
/// key is named by a value that is no key ARN, so both are judged before the address is
/// resolved — which is what keeps a client from being told its object is missing when what it
/// has to change is the identifier it supplied. The type and the flag are not identifiers: they
/// state what to do TO the object the call resolved, so they are read after that object, which
/// is the order the handler reads them in too.
///
/// Each is a refusal that operation's own handler makes for a payload the codec could read, so
/// this is the same order kept for a request whose payload the codec could not read at all. Its
/// payload is a UNION (`smithy_query(query="shape",shape="ObjectEncryption")`), and what the
/// document states as that union's member is what every reading below is about
/// ([`crate::state::document_union_member_element`]) — a document that states no member, and one
/// that does not validate against the published schema, state none of them and are left to the
/// schema refusal behind this judge.
pub fn object_encryption_target<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> AheadJudge {
    let engine = Arc::clone(engine);
    Box::new(move |_req: &RtRequest| {
        let addressed = crate::state::addressed_bucket::addressed()?;
        let object = crate::state::addressed_bucket::addressed_object()?;
        if let Some(refusal) = malformed_version_id(object.version_id.as_deref()) {
            return Some(refusal);
        }
        // The target KEY the payload asks the object to be re-encrypted onto, read as the
        // request SPELLED both of them — the member its container states and the text that
        // member's key element carried — because the codec built nothing from either. A
        // request that carried no document, and one whose container states no member, state no
        // target key: neither is a refusal, and neither stops the address below being resolved.
        let document = crate::service::wire::request_document();
        let stated_member = document
            .as_deref()
            .and_then(crate::state::document_union_member_element);
        let unusable = stated_member.as_deref().and_then(|stated_member| {
            unusable_target_kms_key(
                stated_member,
                crate::service::wire::spelled_in_request(KMS_KEY_ARN_ELEMENT).as_deref(),
            )
        });
        if let Some(refusal) = unusable {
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
            // Named by the BUCKET-QUALIFIED path this operation's own refusal names such an
            // address by ([`crate::ops::update_object_encryption::bucket_qualified_path`] holds
            // the form and why), so a document that never reached the handler is refused in the
            // envelope the handler would have refused it in.
            return Some(
                no_such_key(&object.key, version_id).naming(ErrorDetail::Object {
                    key: crate::ops::update_object_encryption::bucket_qualified_path(
                        &addressed,
                        &object.key,
                    ),
                    version_id: version_id.map(str::to_string),
                }),
            );
        }
        drop(store);
        // WHETHER THE DOCUMENT VALIDATES at all, before anything it states is read as a
        // statement: an element the published schema does not declare where it arrived leaves a
        // document S3 reads nothing out of, which is the schema refusal behind this judge
        // (`crate::state::object_encryption_document_is_malformed` is the one reading of that
        // question for this payload). Asked HERE, after the address, for the reason the whole
        // judge exists — a schema refusal says nothing about the object the call named.
        if document
            .as_deref()
            .is_some_and(crate::state::object_encryption_document_is_malformed)
        {
            return None;
        }
        // The TYPE the payload asks the object to be re-encrypted under, as the document spelled
        // it: a type the API publishes for this payload that this operation does not accept as a
        // target is refused as that type ([`unsupported_target_type`] holds which, and what a
        // document has to state for the refusal to be about a type at all).
        if let Some(refusal) = stated_member.as_deref().and_then(unsupported_target_type) {
            return Some(refusal);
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

/// The refusal the KMS key an encryption payload stating `member` asks an object to be
/// re-encrypted onto earns when `submitted` names no such key, or `None` for a payload that
/// names one — or states no target key at all.
///
/// The member publishes ONE form, the full KMS key ARN (`SSEKMSEncryption$KMSKeyArn`: "you must
/// specify the full Amazon Web Services KMS key ARN. The KMS key ID and KMS key alias aren't
/// supported", whose `@pattern` spells that form), so a value outside it names no key to
/// re-encrypt onto and is refused as the value it carried — worded by the one place that judges
/// such a value ([`crate::state::invalid_target_kms_key_arn_message`]), which is also what words
/// it for a payload whose document DID read (`crate::service::published_refusal`), so the two
/// readings cannot disagree about the same value.
///
/// Judged only for a container stating the member the union DECLARES ([`DECLARED_TARGET_TYPE`]):
/// a container stating anything else is a document the published schema reads no key out of, so
/// it states no target key to judge.
fn unusable_target_kms_key(member: &str, submitted: Option<&str>) -> Option<AheadOfTheDocument> {
    if member != DECLARED_TARGET_TYPE {
        return None;
    }
    let submitted = submitted?.trim();
    if crate::state::is_kms_key_arn(submitted) {
        return None;
    }
    let message = crate::state::invalid_target_kms_key_arn_message(submitted);
    Some(AheadOfTheDocument::new(
        crate::state::INVALID_REQUEST_CODE,
        crate::state::INVALID_REQUEST_STATUS,
        message,
    ))
}

/// How an encryption payload's container states the ONE member its union declares
/// (`ObjectEncryption$SSEKMS`): the `@xmlName` the model binds that member to on the wire, which
/// is the element the published schema declares it as
/// (`crate::state::OBJECT_ENCRYPTION_DOCUMENT_SCHEMA`) and the only spelling a document states it
/// with.
const DECLARED_TARGET_TYPE: &str = "SSE-KMS";

/// The refusal a target encryption type `member` earns, or `None` for the type this operation
/// accepts and for an element that is no target encryption type at all.
///
/// The published schema declares TWO target types for this payload ("Valid Values: `SSES3` |
/// `SSEKMS`", `smithy_query(query="shape",shape="ObjectEncryption")`,
/// `crate::state::OBJECT_ENCRYPTION_DOCUMENT_SCHEMA` being where they are declared as the
/// elements a document spells them with): the one member the union declares, which this operation
/// serves, and server-side encryption with S3 managed keys, which the operation states outright it
/// will not take ("you cannot specify SSE-S3 encryption as the requested new encryption type").
/// Recorded behaviour words that second one as a statement about the TYPE the request named, which
/// is the one variable part of the sentence ([`unsupported_target_type_message`]).
///
/// Everything else a container may state is left alone: the member the union declares is the
/// payload this operation serves, and an element outside the two is no type this payload publishes
/// at all — a document the published schema reads nothing out of, which the schema refusal behind
/// this judge answers (`crate::state::object_encryption_document_is_malformed`, which is also what
/// decides a container stating no member for this to be handed).
fn unsupported_target_type(member: &str) -> Option<AheadOfTheDocument> {
    if member != SSE_S3_TARGET_TYPE {
        return None;
    }
    Some(AheadOfTheDocument::new(
        crate::state::INVALID_REQUEST_CODE,
        crate::state::INVALID_REQUEST_STATUS,
        unsupported_target_type_message(member),
    ))
}

/// How a payload's container spells server-side encryption with Amazon S3 managed keys: the
/// hyphenated element S3's documents and clients write it as, which is the form the member the
/// union DOES declare carries too (`ObjectEncryption$SSEKMS`'s `@xmlName` is `SSE-KMS`).
const SSE_S3_TARGET_TYPE: &str = "SSE-S3";

/// The `<Message>` S3 answers a target encryption type it publishes but does not update to.
///
/// Recorded behaviour: FIXED text around the quoted type, which is the one variable part and
/// comes from the request's own document — the sentence states which type was asked for and
/// nothing else about the object, the bucket or the key.
fn unsupported_target_type_message(encryption_type: &str) -> String {
    format!("Target encryption type '{encryption_type}' is not supported.")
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

    /// RULE: the member a union payload states is the local name of the ONE child element of its
    /// container, whatever namespace prefix, attributes or layout the document wrote it with —
    /// and a container that states no child element, or more than one, states no member at all.
    #[test]
    fn the_stated_member_is_the_containers_one_child_element() {
        let rows: [(&str, &str, Option<&str>); 9] = [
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
            // TWO children: a union carries exactly one member, so a container stating a second
            // element states no union at all — however well-formed each element is on its own.
            (
                "a container naming a second element beside a type",
                "<ObjectEncryption><SSE-S3/><Bogus/></ObjectEncryption>",
                None,
            ),
            (
                "a container naming a second element before a type",
                "<ObjectEncryption><Bogus/><SSE-S3/></ObjectEncryption>",
                None,
            ),
            (
                "a container naming the declared member twice",
                "<ObjectEncryption><SSE-KMS><KMSKeyArn>arn</KMSKeyArn></SSE-KMS>\
                 <SSE-KMS><KMSKeyArn>arn</KMSKeyArn></SSE-KMS></ObjectEncryption>",
                None,
            ),
        ];
        for (case, document, expected) in rows {
            let stated = crate::state::document_union_member_element(document.as_bytes());
            assert_eq!(
                stated.as_deref(),
                expected,
                "case {case:?}: expected the stated member {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: a target KMS key stated outside the one form its member publishes names no key to
    /// re-encrypt onto, so it is refused as the value it carried — relaying what the ARN parse
    /// complained about for a value that is no ARN, and naming the form required of an ARN that
    /// names no full KMS key — and a container naming a type the union does not declare states
    /// no such member at all.
    #[test]
    fn a_target_key_outside_the_published_form_is_refused_as_that_value() {
        // The one usable form: `arn:<partition>:kms:<region>:<account-id>:key/<key-id>`
        // (`SSEKMSEncryption$KMSKeyArn`'s `@pattern`).
        let key_arn = "arn:aws:kms:us-east-1:000000000000:key/11111111-2222-3333-4444-555555555555";
        // The three sentences S3 words such a value with: the requirement with the ARN parse's
        // diagnosis appended — for a value that is no ARN, and for one whose resource addresses
        // nothing — and the one naming the form the member requires.
        let requirement =
            "Requests modifying object encryption configuration to SSE-KMS require a valid \
             target kms key arn: ";
        let form = "Invalid KMS Key ARN format. You must provide the full KMS Key ARN to make \
                    an UpdateObjectEncryption request";
        // The rows differ along WHAT the payload states as its target key — a full key ARN,
        // values that are no ARN at all in two ways, ARNs of another service and of another KMS
        // resource kind, and no key element at all — and along the MEMBER the container states it
        // under: the element the model binds the declared member to, the member's own name, and a
        // type the schema declares no key inside.
        let rows: [(&str, &str, Option<&str>, Option<String>); 9] = [
            ("a full key ARN", "SSE-KMS", Some(key_arn), None),
            (
                "the member's own name rather than the element it is bound to",
                "SSEKMS",
                Some(key_arn),
                None,
            ),
            (
                "a value that is no ARN at all",
                "SSE-KMS",
                Some("11111111-2222-3333-4444-555555555555"),
                Some(format!("{requirement}Malformed ARN - doesn't start with 'arn:'")),
            ),
            (
                "a value that stops before its partition",
                "SSE-KMS",
                Some("arn:"),
                Some(format!("{requirement}Malformed ARN - no AWS partition specified")),
            ),
            (
                "an ARN whose resource names the key kind and no key",
                "SSE-KMS",
                Some("arn:aws:kms:us-east-1:000000000000:key/"),
                Some(format!("{requirement}resource cannot be empty")),
            ),
            (
                "an ARN of another service's resource",
                "SSE-KMS",
                Some("arn:aws:s3:::a-bucket/an-object"),
                Some(form.to_string()),
            ),
            (
                "an ARN of a KMS alias rather than a key",
                "SSE-KMS",
                Some("arn:aws:kms:us-east-1:000000000000:alias/the-key"),
                Some(form.to_string()),
            ),
            (
                "a container stating the other type the schema declares",
                "SSE-S3",
                Some("11111111-2222-3333-4444-555555555555"),
                None,
            ),
            ("no target key element at all", "SSE-KMS", None, None),
        ];
        for (case, member, submitted, expected) in rows {
            let refusal = unusable_target_kms_key(member, submitted);
            let message = refusal.as_ref().map(|refusal| refusal.message.clone());
            assert_eq!(
                message, expected,
                "case {case:?}: expected the message {expected:?}, got {message:?}"
            );
            let Some(refusal) = refusal else {
                continue;
            };
            assert_eq!(
                refusal.code,
                crate::state::INVALID_REQUEST_CODE,
                "case {case:?}: expected the request refusal's own code, got {:?}",
                refusal.code
            );
            assert_eq!(
                refusal.status,
                crate::state::INVALID_REQUEST_STATUS,
                "case {case:?}: expected that code's published status, got {}",
                refusal.status
            );
        }
    }

    /// RULE: the target encryption type the published schema declares beside the member this
    /// operation serves is refused as a request S3 cannot carry out, naming the type the request
    /// asked for; the declared member and an element that is no target type are left to the
    /// layers behind.
    #[test]
    fn an_unsupported_target_type_is_refused_as_the_type_it_names() {
        // The rows differ along the member the container states: the type the schema declares
        // and this operation will not take, the member it declares and this operation serves
        // (under the name the codec binds and the name the API publishes as a value), and
        // elements that are no target type at all — among them the two the operation's own
        // documentation names as types it does not update to, which this payload's schema does
        // not declare, so a document stating one of them is answered as the document it is.
        let rows: [(&str, Option<&str>); 7] = [
            ("SSE-S3", Some("Target encryption type 'SSE-S3' is not supported.")),
            ("SSE-KMS", None),
            ("SSEKMS", None),
            ("SSES3", None),
            ("DSSE-KMS", None),
            ("SSE-C", None),
            ("NotAnEncryptionType", None),
        ];
        for (member, expected) in rows {
            let refusal = unsupported_target_type(member);
            let message = refusal.as_ref().map(|refusal| refusal.message.as_str());
            assert_eq!(
                message, expected,
                "case {member:?}: expected the message {expected:?}, got {message:?}"
            );
            let Some(refusal) = refusal else {
                continue;
            };
            assert_eq!(
                refusal.code,
                crate::state::INVALID_REQUEST_CODE,
                "case {member:?}: expected the request refusal's own code, got {:?}",
                refusal.code
            );
            assert_eq!(
                refusal.status,
                crate::state::INVALID_REQUEST_STATUS,
                "case {member:?}: expected that code's published status, got {}",
                refusal.status
            );
        }
    }

    /// RULE: a re-encryption payload validates when its container states ONE member the published
    /// schema declares and every element inside it is one the schema declares there — and does
    /// not when it states none, states two, invents an element, repeats one or is no XML at all.
    #[test]
    fn the_payload_validates_against_the_schema_published_for_it() {
        let key = "<KMSKeyArn>arn:aws:kms:us-east-1:000000000000:key/\
                   11111111-2222-3333-4444-555555555555</KMSKeyArn>";
        // The rows differ along WHAT the document states: the member this operation serves with
        // each of the elements the schema declares inside it, the other type the schema declares,
        // and then every way a container falls outside the schema.
        let rows: [(&str, String, bool); 10] = [
            (
                "the declared member with its key",
                format!("<ObjectEncryption><SSE-KMS>{key}</SSE-KMS></ObjectEncryption>"),
                false,
            ),
            (
                "the same with the bucket-key flag beside it",
                format!(
                    "<ObjectEncryption><SSE-KMS>{key}\
                     <BucketKeyEnabled>true</BucketKeyEnabled></SSE-KMS></ObjectEncryption>"
                ),
                false,
            ),
            (
                "the same under a container the document names otherwise",
                format!("<Encryption><SSE-KMS>{key}</SSE-KMS></Encryption>"),
                false,
            ),
            (
                "the other type the schema declares",
                "<ObjectEncryption><SSE-S3/></ObjectEncryption>".to_string(),
                false,
            ),
            (
                "a container stating no member",
                "<ObjectEncryption/>".to_string(),
                true,
            ),
            (
                "a container stating two members",
                format!("<ObjectEncryption><SSE-KMS>{key}</SSE-KMS><SSE-S3/></ObjectEncryption>"),
                true,
            ),
            (
                "a type the schema does not declare",
                "<ObjectEncryption><DSSE-KMS/></ObjectEncryption>".to_string(),
                true,
            ),
            (
                "an element the schema declares nowhere",
                "<ObjectEncryption><Bogus/></ObjectEncryption>".to_string(),
                true,
            ),
            (
                "an element the schema does not declare inside the member",
                format!("<ObjectEncryption><SSE-KMS>{key}<Unknown>x</Unknown></SSE-KMS></ObjectEncryption>"),
                true,
            ),
            (
                "a member repeating a child the schema declares once",
                format!("<ObjectEncryption><SSE-KMS>{key}{key}</SSE-KMS></ObjectEncryption>"),
                true,
            ),
        ];
        for (case, document, expected) in rows {
            let malformed =
                crate::state::object_encryption_document_is_malformed(document.as_bytes());
            assert_eq!(
                malformed, expected,
                "case {case:?}: expected malformed={expected}, got {malformed}"
            );
        }
    }
}
