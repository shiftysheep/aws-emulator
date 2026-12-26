// SPDX-License-Identifier: CC0-1.0

//! The CONTEXTUAL members S3's `<Error>` document carries beside `<Code>` and `<Message>` on
//! the refusals of a bucket CREATE, of a paged LISTING and of an object's ENCRYPTION UPDATE.
//!
//! Each sentence in these classes is FIXED text stating the rule the request broke and naming
//! none of the values it was judged against, so the members between `<Message>` and the
//! request-correlation elements are the only place the document says WHICH tag, argument,
//! object or key the caller has to fix. The rules under test:
//!
//! * **A refusal about one TAG of a tag set names that tag** — `<TagKey>`, and `<TagValue>`
//!   for a refusal about the value — with the pair copied from the request, on EVERY path a
//!   tag set arrives on: the `Tagging` document of a tagging write and the `Tags` a
//!   `CreateBucket` asks the bucket to come into being with
//!   (`CreateBucketConfiguration$Tags`) carry the same `Tag$Key`, so WHICH tag is refused is a
//!   property of the tag and not of the operation that carried it. An empty key — the one the
//!   model's own floor refuses (`Tag$Key` targets `ObjectKey`, `length {min 1}`) — is named as
//!   sent, which is the empty element.
//! * **A tagged create whose location constraint the endpoint cannot serve is refused for the
//!   CONSTRAINT**: the tag set is written where the bucket comes into being, so a create
//!   carrying `Tags` and naming another Region earns `InvalidLocationConstraint` with that
//!   combination's own sentence and the value in `<LocationConstraint>`, where the same
//!   constraint without tags earns the endpoint's own `IllegalLocationConstraintException`.
//! * **An `InvalidArgument` a paged listing answers a continuation token it did not issue
//!   names the parameter the token arrived on** — `continuation-token`, the query parameter
//!   every listing of this service binds its cursor from — because the sentence states the
//!   rule and nothing about the token.
//! * **`UpdateObjectEncryption` names an address it cannot resolve by its BUCKET-QUALIFIED
//!   path**: the `<Key>` of its `NoSuchKey` document is `<bucket>/<key>`, recorded behaviour of
//!   that operation, where every other object-scoped refusal of this service names the key
//!   alone.
//! * **The relay of a KMS not-found names the KEY ID a key ARN carries** when that id is no id
//!   KMS ever issued: the call fails inside KMS and S3 relays it under the exception's name
//!   qualified by the service that raised it, naming the identifier of the key rather than the
//!   ARN it was written in — while a well-formed id names a key this endpoint could have held
//!   and so is reported by the key ARN it would have had.
//!
//! Every assertion drives a real HTTP request through the router (the harness the
//! bucket-lifecycle, object and KMS suites in this crate already own), so what is pinned is
//! the wire document a client parses. Every key a row names is made with KMS's own operations
//! over the same engine: nothing here plants a key in a store.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{create_bucket, head_bucket, router, send_in_region, Answer};
use super::bucket_tagging::{put_bucket_tagging, tag};
use super::kms_key_references::{created_key, kms_arn, router_with_kms, REGION};
use super::list_buckets::list_buckets;
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};
use super::object_encryption_update::{payload, update_object_encryption};
use super::object_storage::list_objects_v2;

/// The XML namespace a client's S3 payload carries.
const XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The code S3 answers a tag that does not pass input validation with: "InvalidTag — the tag
/// provided was not a valid tag" (`PutBucketTagging`'s own list of special errors), HTTP 400.
///
/// Spelled out here rather than read from the crate's constants, so this suite pins the wire
/// contract a client branches on and not the implementation's spelling of it — as every code,
/// sentence and member name below is.
const INVALID_TAG: &str = "InvalidTag";

/// The sentence the tag-set paths state [`INVALID_TAG`] with for a KEY that is not valid:
/// which half of the tag it was, and nothing else.
const INVALID_TAG_KEY_MESSAGE: &str = "The TagKey you have provided is invalid";

/// The sentence they state it with for a VALUE that is not valid.
const INVALID_TAG_VALUE_MESSAGE: &str = "The TagValue you have provided is invalid";

/// The sentence the CREATE states it with for a key in the namespace AWS keeps for the tags it
/// generates itself.
const USER_DEFINED_RESERVED_KEY_MESSAGE: &str =
    "User-defined tag keys can't start with \"aws:\". This prefix is reserved for system tags. \
     Remove \"aws:\" from your tag keys and try again.";

/// The sentence a set naming one key twice earns: a tag set is a key/value mapping, so a
/// repeated key states two values for one tag.
const DUPLICATE_TAG_KEY_MESSAGE: &str = "Cannot provide multiple Tags with the same key";

/// The published ceilings on the two halves of a tag, in Unicode characters (AWS *Tagging your
/// resources*, *Tag restrictions*, the list both S3 tagging operations point at).
const MAX_TAG_KEY_CHARS: usize = 128;
/// See [`MAX_TAG_KEY_CHARS`].
const MAX_TAG_VALUE_CHARS: usize = 256;

/// The code and sentence a create carrying `Tags` earns for a location constraint the endpoint
/// it reached cannot place a bucket in: the constraint is what such a create has to change.
const INVALID_LOCATION_CONSTRAINT: &str = "InvalidLocationConstraint";
/// See [`INVALID_LOCATION_CONSTRAINT`].
const CONSTRAINT_NOT_VALID_WITH_TAGGING_MESSAGE: &str =
    "The specified location-constraint is not valid with tagging in this region.";

/// The code a create that asks for NO tags earns for that same constraint — the refusal about
/// the ENDPOINT rather than about the value.
const ILLEGAL_LOCATION_CONSTRAINT: &str = "IllegalLocationConstraintException";

/// The code S3 answers a value it cannot use in a request field with, HTTP 400.
const INVALID_ARGUMENT: &str = "InvalidArgument";

/// The sentence every paged listing of this service states for a continuation token it did not
/// issue: fixed text naming no token, the cursor being "obfuscated and … not a real key"
/// (`ListObjectsV2Output$NextContinuationToken`).
const INVALID_CONTINUATION_TOKEN_MESSAGE: &str = "The continuation token provided is incorrect";

/// The query parameter every listing of this service binds its cursor from
/// (`smithy_query(query="operation",operation="ListBuckets,ListObjectsV2")` reports
/// `ContinuationToken: {httpQuery: "continuation-token"}` on each), which is how S3's
/// `InvalidArgument` document names the argument it rejected.
const CONTINUATION_TOKEN_ARGUMENT: &str = "continuation-token";

/// The not-found code and sentence an object-scoped call answers an address whose bucket this
/// emulator holds but whose object it does not.
const NO_SUCH_KEY: &str = "NoSuchKey";
/// See [`NO_SUCH_KEY`].
const NO_SUCH_KEY_MESSAGE: &str = "The specified key does not exist.";

/// The code S3 answers with when the KMS call behind a re-encryption fails inside KMS: the KMS
/// exception's name qualified by the service that raised it. Recorded behaviour — the s3 model
/// binds no error shape for the relay.
const KMS_NOT_FOUND_CODE: &str = "KMS.NotFoundException";

/// `PUT /<bucket>` carrying the `Tags` a create asks the bucket to come into being with, and
/// the location constraint (when the row names one), addressed to `region`'s own endpoint.
async fn create_with_tags(
    router: &MultiServiceRouter,
    region: &str,
    bucket: &str,
    constraint: Option<&str>,
    tags: &[(String, String)],
) -> Answer {
    let constraint = constraint
        .map(|named| format!("<LocationConstraint>{named}</LocationConstraint>"))
        .unwrap_or_default();
    let mut body = format!("<CreateBucketConfiguration xmlns=\"{XMLNS}\">{constraint}<Tags>");
    for (key, value) in tags {
        body.push_str(&format!("<Tag><Key>{key}</Key><Value>{value}</Value></Tag>"));
    }
    body.push_str("</Tags></CreateBucketConfiguration>");
    send_in_region(router, region, "PUT", &format!("/{bucket}"), &[], &body).await
}

/// `PUT /<bucket>` carrying a location constraint and NO tags, addressed to `region`'s own
/// endpoint — the contrast row of the constraint table.
async fn create_with_constraint(
    router: &MultiServiceRouter,
    region: &str,
    bucket: &str,
    constraint: &str,
) -> Answer {
    let body = format!(
        "<CreateBucketConfiguration xmlns=\"{XMLNS}\">\
         <LocationConstraint>{constraint}</LocationConstraint></CreateBucketConfiguration>"
    );
    send_in_region(router, region, "PUT", &format!("/{bucket}"), &[], &body).await
}

/// One row of the refused-tag table: what it sends, and the document it must earn.
struct TagRow {
    /// What the row sends, in words.
    case: &'static str,
    /// The tag set the create carries.
    tags: Vec<(String, String)>,
    /// The `<Message>` the refusal must carry.
    message: String,
    /// The `<TagKey>` the document must name.
    tag_key: String,
    /// The `<TagValue>` it must name, for a refusal about the value.
    tag_value: Option<String>,
}

/// RULE: a refusal about one tag of a tag set names that tag in the `<TagKey>` — and, for a
/// refusal about the value, the `<TagValue>` — of the same document, copied from the request,
/// whichever layer refused it and whichever path the tag set arrived on.
#[tokio::test]
async fn a_refused_tag_of_a_create_is_named_in_the_documents_own_members() {
    let router = router();

    // The rows differ along what the rule generalises over: WHICH published restriction the tag
    // broke (the floor on a key, the ceiling on a key, the ceiling on a value, the reserved
    // namespace, the set's own key uniqueness), which HALF of the tag is at fault, and so which
    // LAYER refuses it — the empty key is the model's own floor, refused at the request
    // boundary, and every other row is the handler's own validator.
    let past_the_key_ceiling = "k".repeat(MAX_TAG_KEY_CHARS + 1);
    let past_the_value_ceiling = "v".repeat(MAX_TAG_VALUE_CHARS + 1);
    let rows: Vec<TagRow> = vec![
        TagRow {
            case: "a key spelled empty, which the model's own floor refuses",
            tags: vec![tag("", "platform")],
            message: INVALID_TAG_KEY_MESSAGE.to_string(),
            tag_key: String::new(),
            tag_value: None,
        },
        TagRow {
            case: "a key one character past the published ceiling",
            tags: vec![tag(&past_the_key_ceiling, "platform")],
            message: INVALID_TAG_KEY_MESSAGE.to_string(),
            tag_key: past_the_key_ceiling.clone(),
            tag_value: None,
        },
        TagRow {
            case: "a second tag of the set carrying the empty key",
            tags: vec![tag("owner", "platform"), tag("", "7")],
            message: INVALID_TAG_KEY_MESSAGE.to_string(),
            tag_key: String::new(),
            tag_value: None,
        },
        TagRow {
            case: "a value one character past the published ceiling",
            tags: vec![tag("cost-centre", &past_the_value_ceiling)],
            message: INVALID_TAG_VALUE_MESSAGE.to_string(),
            tag_key: "cost-centre".to_string(),
            tag_value: Some(past_the_value_ceiling.clone()),
        },
        TagRow {
            case: "a key in the namespace AWS keeps for its own tags",
            tags: vec![tag("aws:costcentre", "platform")],
            message: USER_DEFINED_RESERVED_KEY_MESSAGE.to_string(),
            tag_key: "aws:costcentre".to_string(),
            tag_value: None,
        },
        TagRow {
            case: "one key stated twice, so the set is no mapping",
            tags: vec![tag("owner", "platform"), tag("owner", "analytics")],
            message: DUPLICATE_TAG_KEY_MESSAGE.to_string(),
            tag_key: "owner".to_string(),
            tag_value: None,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let TagRow {
            case,
            tags,
            message,
            tag_key,
            tag_value,
        } = row;
        let name = format!("refused-tag-create-{index}");
        let answer = create_with_tags(&router, REGION, &name, None, tags).await;
        assert_eq!(
            (answer.status, answer.error_code(), answer.error_message()),
            (400, INVALID_TAG.to_string(), message.clone()),
            "case {case:?}: expected the tag refusal, got {:?} with body {:?}",
            (answer.status, answer.error_code(), answer.error_message()),
            text(&answer)
        );
        assert_eq!(
            answer.element("TagKey").as_deref(),
            Some(tag_key.as_str()),
            "case {case:?}: the document must name the refused key as sent, got body {:?}",
            text(&answer)
        );
        assert_eq!(
            answer.element("TagValue"),
            *tag_value,
            "case {case:?}: expected the value member {tag_value:?}, got body {:?}",
            text(&answer)
        );
        let held = head_bucket(&router, &name).await;
        assert_eq!(
            held.status, 404,
            "case {case:?}: the refused create must leave no bucket behind, got {}",
            held.status
        );
    }
}

/// RULE: the same tag is named the same way on the tagging WRITE, which carries its set in a
/// `Tagging` document instead — one refusal is named one way whichever path it arrived on.
#[tokio::test]
async fn a_refused_tag_of_a_tagging_write_is_named_the_same_way() {
    let router = router();
    let name = "refused-tag-tagging-write";
    bucket(&router, name).await;

    let past_the_key_ceiling = "k".repeat(MAX_TAG_KEY_CHARS + 1);
    let rows: Vec<TagRow> = vec![
        TagRow {
            case: "a key spelled empty",
            tags: vec![tag("", "platform")],
            message: INVALID_TAG_KEY_MESSAGE.to_string(),
            tag_key: String::new(),
            tag_value: None,
        },
        TagRow {
            case: "a key one character past the published ceiling",
            tags: vec![tag(&past_the_key_ceiling, "platform")],
            message: INVALID_TAG_KEY_MESSAGE.to_string(),
            tag_key: past_the_key_ceiling.clone(),
            tag_value: None,
        },
        TagRow {
            case: "one key stated twice",
            tags: vec![tag("owner", "platform"), tag("owner", "analytics")],
            message: DUPLICATE_TAG_KEY_MESSAGE.to_string(),
            tag_key: "owner".to_string(),
            tag_value: None,
        },
    ];

    for row in &rows {
        let TagRow {
            case,
            tags,
            message,
            tag_key,
            tag_value: _,
        } = row;
        let answer = put_bucket_tagging(&router, name, tags).await;
        assert_eq!(
            (answer.status, answer.error_code(), answer.error_message()),
            (400, INVALID_TAG.to_string(), message.clone()),
            "case {case:?}: expected the tag refusal, got {:?} with body {:?}",
            (answer.status, answer.error_code(), answer.error_message()),
            text(&answer)
        );
        assert_eq!(
            answer.element("TagKey").as_deref(),
            Some(tag_key.as_str()),
            "case {case:?}: the document must name the refused key as sent, got body {:?}",
            text(&answer)
        );
    }
}

/// RULE: a create that carries `Tags` and names a location constraint the endpoint it reached
/// cannot place a bucket in is refused for the CONSTRAINT, naming the value it carried; the
/// same constraint without tags keeps the endpoint's own refusal, and a constraint naming the
/// endpoint's own Region is served either way.
#[tokio::test]
async fn a_tagged_create_naming_another_region_is_refused_for_its_constraint() {
    let router = router();
    let tags = vec![tag("owner", "platform")];

    // The rows differ along the Region the constraint names — two Regions this endpoint cannot
    // place a bucket in — and each is sent twice: once asking for tags and once asking for
    // none, which is what chooses between the two refusals.
    let rows: Vec<(&str, &str)> = vec![
        ("a constraint naming another Region", "eu-west-1"),
        ("a constraint naming a second other Region", "ap-southeast-2"),
    ];

    for (index, (case, constraint)) in rows.into_iter().enumerate() {
        let tagged = format!("tagged-constraint-{index}");
        let answer = create_with_tags(&router, REGION, &tagged, Some(constraint), &tags).await;
        assert_eq!(
            (answer.status, answer.error_code(), answer.error_message()),
            (
                400,
                INVALID_LOCATION_CONSTRAINT.to_string(),
                CONSTRAINT_NOT_VALID_WITH_TAGGING_MESSAGE.to_string()
            ),
            "case {case:?}: expected the tagged-create constraint refusal, got {:?} with body \
             {:?}",
            (answer.status, answer.error_code(), answer.error_message()),
            text(&answer)
        );
        assert_eq!(
            answer.element("LocationConstraint").as_deref(),
            Some(constraint),
            "case {case:?}: the document must name the constraint it refused, got body {:?}",
            text(&answer)
        );
        let held = head_bucket(&router, &tagged).await;
        assert_eq!(
            held.status, 404,
            "case {case:?}: the refused create must leave no bucket behind, got {}",
            held.status
        );

        // The same constraint on a create asking for NO tags is the other refusal: about the
        // ENDPOINT, which is what tells the two classes apart.
        let untagged = format!("untagged-constraint-{index}");
        let answer = create_with_constraint(&router, REGION, &untagged, constraint).await;
        assert_eq!(
            (answer.status, answer.error_code()),
            (400, ILLEGAL_LOCATION_CONSTRAINT.to_string()),
            "case {case:?} without tags: expected the endpoint refusal, got {:?} with body {:?}",
            (answer.status, answer.error_code()),
            text(&answer)
        );

        // And a tagged create sent to the endpoint of the Region its constraint names IS
        // served, so what the rule turns on is the pair and not the tags.
        let served_name = format!("tagged-constraint-served-{index}");
        let served =
            create_with_tags(&router, constraint, &served_name, Some(constraint), &tags).await;
        assert_eq!(
            served.status,
            200,
            "case {case:?} at its own endpoint: a tagged create must be served, got {} with \
             body {:?}",
            served.status,
            text(&served)
        );
    }
}

/// RULE: an `InvalidArgument` a paged listing answers a continuation token it did not issue
/// names the `continuation-token` parameter the token arrived on in the `<ArgumentName>` of the
/// same document — on every listing that binds one.
#[tokio::test]
async fn a_refused_continuation_token_names_the_parameter_it_arrived_on() {
    let router = router();
    let name = "refused-continuation-token";
    bucket(&router, name).await;
    let stored = put_object(&router, name, "held.bin", b"held", &[]).await;
    assert_eq!(
        stored.status,
        200,
        "the object the listing walks must be stored first, got {} with body {:?}",
        stored.status,
        text(&stored)
    );

    // The rows differ along the LISTING asked (the account's buckets and one bucket's objects)
    // and along the token's own spelling: text no codec of this service issued, text that
    // merely looks base64, and a token of the wrong listing's scope.
    let tokens = [
        "not-a-token-this-service-issued",
        "Zm9yZ2VkLWN1cnNvcg==",
        "0000",
    ];
    for token in tokens {
        for (listing, answer) in [
            (
                "ListBuckets",
                list_buckets(&router, &format!("&continuation-token={token}")).await,
            ),
            (
                "ListObjectsV2",
                list_objects_v2(&router, name, &format!("&continuation-token={token}")).await,
            ),
        ] {
            let case = format!("{listing} with the token {token:?}");
            assert_eq!(
                (answer.status, answer.error_code(), answer.error_message()),
                (
                    400,
                    INVALID_ARGUMENT.to_string(),
                    INVALID_CONTINUATION_TOKEN_MESSAGE.to_string()
                ),
                "case {case:?}: expected the token refusal, got {:?} with body {:?}",
                (answer.status, answer.error_code(), answer.error_message()),
                text(&answer)
            );
            assert_eq!(
                answer.element("ArgumentName").as_deref(),
                Some(CONTINUATION_TOKEN_ARGUMENT),
                "case {case:?}: the document must name the parameter the token arrived on, got \
                 body {:?}",
                text(&answer)
            );
        }
    }
}

/// RULE: `UpdateObjectEncryption` names an address it cannot resolve by its bucket-qualified
/// path — `<bucket>/<key>` — while every other object-scoped refusal of this service names the
/// key alone.
#[tokio::test]
async fn the_encryption_update_names_the_bucket_qualified_path_it_could_not_resolve() {
    let router = router_with_kms();
    let name = "encryption-update-absent-key";
    bucket(&router, name).await;
    let (_, target) = created_key(&router, "encryption-update-absent-key-target").await;

    // The rows differ along the shape of the key the request addressed: a bare name, a nested
    // path, one carrying a dot segment, and a name with no extension — and along whether the
    // request named a VERSION, which travels beside the key in the same document.
    let rows: Vec<(&str, &str, &str)> = vec![
        ("a bare key name", "missing.bin", ""),
        ("a nested key path", "reports/2026/missing.csv", ""),
        ("a key with a dot segment", "a.b/c.d", ""),
        ("a key addressed with a version", "versioned.bin", "&versionId=null"),
    ];

    for (case, key, query) in rows {
        let answer =
            update_object_encryption(&router, name, key, query, &payload(&target, None)).await;
        assert_eq!(
            (answer.status, answer.error_code(), answer.error_message()),
            (
                404,
                NO_SUCH_KEY.to_string(),
                NO_SUCH_KEY_MESSAGE.to_string()
            ),
            "case {case:?}: expected the not-found refusal, got {:?} with body {:?}",
            (answer.status, answer.error_code(), answer.error_message()),
            text(&answer)
        );
        assert_eq!(
            answer.element("Key"),
            Some(format!("{name}/{key}")),
            "case {case:?}: expected the bucket-qualified path, got body {:?}",
            text(&answer)
        );

        // The same absent address READ names the key alone, which is what makes the qualified
        // form this operation's own rather than this service's.
        let read = get_object(&router, name, key, "", &[]).await;
        assert_eq!(
            (read.status, read.error_code()),
            (404, NO_SUCH_KEY.to_string()),
            "case {case:?}: the read of the same address is the same not-found, got {:?} with \
             body {:?}",
            (read.status, read.error_code()),
            text(&read)
        );
        assert_eq!(
            read.element("Key").as_deref(),
            Some(key),
            "case {case:?}: the read must name the key alone, got body {:?}",
            text(&read)
        );
    }
}

/// RULE: the relay of a KMS not-found names the KEY ID a target key ARN carries when that id is
/// no id KMS ever issued, and the key ARN itself when the id IS one KMS could have issued.
#[tokio::test]
async fn a_target_key_arn_whose_key_id_is_no_key_id_names_that_key_id_alone() {
    let router = router_with_kms();
    let name = "encryption-update-key-id";
    bucket(&router, name).await;
    let object_key = "subject.bin";
    let stored = put_object(&router, name, object_key, b"held", &[]).await;
    assert_eq!(
        stored.status,
        200,
        "the object to re-encrypt must be stored first, got {} with body {:?}",
        stored.status,
        text(&stored)
    );

    // Every row is inside `SSEKMSEncryption$KMSKeyArn`'s published pattern and names this
    // account and Region, so neither the ARN-format refusal nor the ownership one is what is
    // under test. The rows differ along HOW the key id falls outside the two forms KMS issues
    // an id in — the hyphenated 8-4-4-4-12 hexadecimal text of a UUID, and `mrk-` before 32
    // hexadecimal characters — and the last row is one of those forms, which earns the other
    // sentence.
    let unminted = "4f5fb9d9-3e64-4ee1-a07a-0cf0bcfee9f9";
    let rows: Vec<(&str, &str, String)> = vec![
        (
            "a key id that is no identifier at all",
            "not-a-key-id",
            "Invalid keyId not-a-key-id".to_string(),
        ),
        (
            "a key id of the right shape with a group too short",
            "4f5fb9d9-3e64-4ee1-a07a-0cf0bcfee9f",
            "Invalid keyId 4f5fb9d9-3e64-4ee1-a07a-0cf0bcfee9f".to_string(),
        ),
        (
            "a key id carrying a character outside the hexadecimal class",
            "4f5fb9d9-3e64-4ee1-a07a-0cf0bcfee9fz",
            "Invalid keyId 4f5fb9d9-3e64-4ee1-a07a-0cf0bcfee9fz".to_string(),
        ),
        (
            "a multi-Region prefix before too few characters",
            "mrk-0f1e2d3c",
            "Invalid keyId mrk-0f1e2d3c".to_string(),
        ),
        (
            "a key id KMS could have issued that no key of this endpoint has",
            unminted,
            format!("Key '{}' does not exist", kms_arn(&format!("key/{unminted}"))),
        ),
    ];

    for (case, key_id, message) in rows {
        let target = kms_arn(&format!("key/{key_id}"));
        let answer =
            update_object_encryption(&router, name, object_key, "", &payload(&target, None)).await;
        assert_eq!(
            (answer.status, answer.error_code(), answer.error_message()),
            (400, KMS_NOT_FOUND_CODE.to_string(), message.clone()),
            "case {case:?}: expected the relayed KMS refusal, got {:?} with body {:?}",
            (answer.status, answer.error_code(), answer.error_message()),
            text(&answer)
        );
    }

    // And a key this endpoint really holds re-encrypts the object, so the rows above are about
    // the identifier and not about the call.
    let (_, held) = created_key(&router, "encryption-update-key-id-held").await;
    let served =
        update_object_encryption(&router, name, object_key, "", &payload(&held, None)).await;
    assert_eq!(
        served.status,
        200,
        "a target key this endpoint holds must be served, got {} with body {:?}",
        served.status,
        text(&served)
    );
}

/// RULE: a create that asks for no tags and names no constraint is served as before — the
/// tagged-create rule narrows nothing else about a create.
#[tokio::test]
async fn an_untagged_create_of_this_endpoints_region_is_unchanged() {
    let router = router();
    for (case, name) in [
        ("a create naming no constraint", "untouched-create-default"),
        ("a second such create", "untouched-create-second"),
    ] {
        let answer = create_bucket(&router, name, None, None).await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: expected the create to be served, got {} with body {:?}",
            answer.status,
            text(&answer)
        );
        let held = head_bucket(&router, name).await;
        assert_eq!(
            held.status, 200,
            "case {case:?}: the created bucket must be there, got {}",
            held.status
        );
    }
}
