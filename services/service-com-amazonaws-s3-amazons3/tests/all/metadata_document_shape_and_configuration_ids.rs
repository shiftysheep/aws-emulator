// SPDX-License-Identifier: CC0-1.0

//! WHAT an S3 Metadata configuration call is judged by BEFORE the resource it addresses, and what
//! a DELETE of an id-addressed bucket configuration is judged by before the configuration it
//! names.
//!
//! Two rules, both about ORDER and both read off the request alone:
//!
//! 1. **Everything a metadata-configuration request can be judged by from the request alone is
//!    judged before the bucket's metadata configuration is resolved** — the document's shape, the
//!    values it carries, the pairs of members one of which rules the other out, and who may make
//!    the call — so a request S3 cannot carry out is answered `InvalidRequest` (HTTP 400) or
//!    `AccessDenied` (403) and never as the configuration being absent; only a rule that needs the
//!    CONFIGURATION itself is answered after it, and a request whose document breaks no rule is
//!    what `MetadataConfigurationNotFound` (404) is left for. A 404 tells a client to create the
//!    resource it already has a bad request for.
//! 2. **An element the published schema does not define where it stands makes the document one S3
//!    cannot read**: the codec would drop it and act on whatever remained, so the call is refused
//!    as a request that cannot be carried out as given rather than answered about the remainder.
//! 3. **A DELETE naming an id that is no bucket-configuration id is refused against the ID**,
//!    before the configuration is looked up: `InvalidConfigurationId` (400) for a call that states
//!    none and for one longer than the published bound — neither can name a configuration any put
//!    could have recorded — where an id INSIDE that bound is looked up like any other, however it
//!    is spelled, and answered `NoSuchConfiguration` (404) when the bucket carries none under it.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour — status, `<Code>` and `<Message>` — and never a handler's internals.
//!
//! The rows differ along what each rule generalises over: WHICH call carries the document (the
//! three table updates), WHICH element is the one the schema does not define there (a misspelled
//! member, a member of another document of the family, a member of this one nested in the wrong
//! container), WHICH configuration family the delete names (metrics, S3 Intelligent-Tiering and
//! analytics, three of the four addressed by an id) and WHICH half of the id rule the value breaks
//! (no id at all, the published length bound and one character past it, and a spelling inside the
//! bound).

use service_com_amazonaws_s3_amazons3::state::MAX_CONFIGURATION_ID_CHARS;

use super::bucket_lifecycle::{create_bucket, router, send, Answer};
use super::bucket_metadata_configuration::XMLNS;
use super::object_and_tagging_roundtrip::text;

/// The code the S3 Metadata configuration APIs answer a request they cannot carry out as given
/// with, and the status it is rendered at. Spelled out here rather than read from the service's
/// own constants, so this suite pins the wire contract a client branches on.
const INVALID_REQUEST_CODE: &str = "InvalidRequest";
/// See [`INVALID_REQUEST_CODE`].
const INVALID_REQUEST_STATUS: u16 = 400;
/// The TERSE sentence that code carries where the refusal states nothing but that the request, as
/// given, is not one S3 can carry out — fixed text with no variable part.
const TERSE_INVALID_REQUEST_MESSAGE: &str = "Request invalid";

/// The code, sentence and status a call addressing the metadata configuration of a bucket that
/// carries none earns.
const NOT_FOUND_CODE: &str = "MetadataConfigurationNotFound";
/// See [`NOT_FOUND_CODE`] — a resource that is not there, not a request that is malformed.
const NOT_FOUND_STATUS: u16 = 404;

/// The code S3 answers a call on a bucket configuration that states no id it could identify one
/// by, that code's own fixed sentence, and the status it is rendered at.
const INVALID_CONFIGURATION_ID_CODE: &str = "InvalidConfigurationId";
/// See [`INVALID_CONFIGURATION_ID_CODE`].
const INVALID_CONFIGURATION_ID_MESSAGE: &str = "The specified configuration id is invalid.";
/// See [`INVALID_CONFIGURATION_ID_CODE`] — a fault of the request, not a resource that is absent.
const INVALID_CONFIGURATION_ID_STATUS: u16 = 400;

/// The code S3 answers a call naming a configuration the bucket carries none of under that id
/// with, its fixed sentence, and the status it is rendered at.
const NO_SUCH_CONFIGURATION_CODE: &str = "NoSuchConfiguration";
/// See [`NO_SUCH_CONFIGURATION_CODE`].
const NO_SUCH_CONFIGURATION_MESSAGE: &str = "The specified configuration does not exist.";
/// See [`NO_SUCH_CONFIGURATION_CODE`].
const NO_SUCH_CONFIGURATION_STATUS: u16 = 404;

/// An `AnnotationTableConfigurationUpdates` document carrying `members` verbatim.
fn annotation_document(members: &str) -> String {
    format!("<AnnotationTableConfiguration xmlns=\"{XMLNS}\">{members}</AnnotationTableConfiguration>")
}

/// An `InventoryTableConfigurationUpdates` document carrying `members` verbatim.
fn inventory_document(members: &str) -> String {
    format!("<InventoryTableConfiguration xmlns=\"{XMLNS}\">{members}</InventoryTableConfiguration>")
}

/// A `JournalTableConfigurationUpdates` document carrying `members` verbatim.
fn journal_document(members: &str) -> String {
    format!("<JournalTableConfiguration xmlns=\"{XMLNS}\">{members}</JournalTableConfiguration>")
}

/// Create `bucket`, failing the case loudly when the create did not take.
async fn given_a_bucket(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    bucket: &str,
) {
    let created = create_bucket(router, bucket, None, None).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: the bucket {bucket:?} must be created first, got {} with body {:?}",
        created.status,
        text(&created)
    );
}

/// Assert `answer` is this family's terse refusal of a request it cannot carry out as given.
fn assert_terse_refusal(answer: &Answer, case: &str) {
    assert_eq!(
        (
            answer.status,
            answer.error_code(),
            answer.error_message()
        ),
        (
            INVALID_REQUEST_STATUS,
            INVALID_REQUEST_CODE.to_string(),
            TERSE_INVALID_REQUEST_MESSAGE.to_string()
        ),
        "case {case:?}: expected HTTP {INVALID_REQUEST_STATUS} \
         {INVALID_REQUEST_CODE}/{TERSE_INVALID_REQUEST_MESSAGE:?}, got {:?} with body {:?}",
        (
            answer.status,
            answer.error_code(),
            answer.error_message()
        ),
        text(answer)
    );
}

/// RULE: a table-update document carrying an element the published schema does not define where it
/// stands is refused as a request S3 cannot carry out as given — before the bucket's metadata
/// configuration is resolved, so a bucket carrying none is never answered about that instead.
///
/// The rows span the three updates and the forms such an element takes: a misspelled member, a
/// member of another document of this family, a member of this one nested in the wrong container,
/// and an element of no document at all.
#[tokio::test]
async fn an_element_the_schema_does_not_define_is_refused_before_the_configuration() {
    let router = router();
    let rows: Vec<(&str, &str, String)> = vec![
        (
            "the annotation table, a misspelled member",
            "metadataAnnotationTable",
            annotation_document(
                "<ConfigurationState>DISABLED</ConfigurationState><Roles>arn</Roles>",
            ),
        ),
        (
            "the annotation table, a member of the journal document",
            "metadataAnnotationTable",
            annotation_document(
                "<ConfigurationState>DISABLED</ConfigurationState>\
                 <RecordExpiration><Expiration>DISABLED</Expiration></RecordExpiration>",
            ),
        ),
        (
            "the inventory table, the annotation table's own member",
            "metadataInventoryTable",
            inventory_document(
                "<ConfigurationState>ENABLED</ConfigurationState>\
                 <Role>arn:aws:iam::000000000000:role/s3-metadata</Role>",
            ),
        ),
        (
            "the inventory table, a member nested in the wrong container",
            "metadataInventoryTable",
            inventory_document(
                "<ConfigurationState>ENABLED</ConfigurationState>\
                 <EncryptionConfiguration><SseAlgorithm>AES256</SseAlgorithm>\
                 <ConfigurationState>ENABLED</ConfigurationState></EncryptionConfiguration>",
            ),
        ),
        (
            "the journal table, an element of no document of the family",
            "metadataJournalTable",
            journal_document(
                "<RecordExpiration><Expiration>DISABLED</Expiration></RecordExpiration>\
                 <NotAMember>anything</NotAMember>",
            ),
        ),
        (
            "the journal table, a member nested in the wrong container",
            "metadataJournalTable",
            journal_document(
                "<RecordExpiration><Expiration>DISABLED</Expiration>\
                 <RecordExpiration><Expiration>ENABLED</Expiration></RecordExpiration>\
                 </RecordExpiration>",
            ),
        ),
    ];

    for (index, (case, subresource, payload)) in rows.iter().enumerate() {
        let bucket = format!("metadata-undefined-element-{index}");
        given_a_bucket(&router, case, &bucket).await;

        let refused = send(
            &router,
            "PUT",
            &format!("/{bucket}?{subresource}"),
            &[],
            payload,
        )
        .await;
        assert_terse_refusal(&refused, case);
    }
}

/// RULE (the other side of it): the OUTERMOST element is the document the call carries whatever it
/// is named — the codec reads the payload from it and never from its name — so a document named
/// otherwise, whose members are the ones the schema defines, is read rather than refused: a bucket
/// carrying no configuration is then answered about the configuration that is not there.
#[tokio::test]
async fn the_name_of_the_outermost_element_is_not_what_the_document_is_judged_by() {
    let router = router();
    let rows: [(&str, &str, &str); 2] = [
        (
            "the annotation table, a document named for another shape",
            "metadataAnnotationTable",
            "<AnnotationTableConfigurationUpdates>\
             <ConfigurationState>DISABLED</ConfigurationState>\
             </AnnotationTableConfigurationUpdates>",
        ),
        (
            "the journal table, a document named for another shape",
            "metadataJournalTable",
            "<JournalTableConfigurationUpdates><RecordExpiration>\
             <Expiration>DISABLED</Expiration></RecordExpiration>\
             </JournalTableConfigurationUpdates>",
        ),
    ];

    for (index, (case, subresource, payload)) in rows.iter().enumerate() {
        let bucket = format!("metadata-outermost-element-{index}");
        given_a_bucket(&router, case, &bucket).await;

        let answered = send(
            &router,
            "PUT",
            &format!("/{bucket}?{subresource}"),
            &[],
            payload,
        )
        .await;
        assert_eq!(
            (answered.status, answered.error_code()),
            (NOT_FOUND_STATUS, NOT_FOUND_CODE.to_string()),
            "case {case:?}: expected HTTP {NOT_FOUND_STATUS} {NOT_FOUND_CODE}, got {:?} with \
             body {:?}",
            (answered.status, answered.error_code()),
            text(&answered)
        );
    }
}

/// Two of the id-addressed bucket-configuration families, as `(the family, the subresource its
/// delete addresses)`.
///
/// One reading for all four ([`crate::service::configuration_id`] in the crate under test): the
/// id a delete may name is bounded by its LENGTH and has to be stated at all, where every
/// spelling inside that bound is looked up. These two are the families the rows below drive it
/// through; the analytics family's own row is beside them.
const DELETES_THAT_REFUSE_THE_ID: [(&str, &str); 2] = [
    ("metrics", "metrics"),
    ("intelligent-tiering", "intelligent-tiering"),
];

/// RULE: a delete naming an id no bucket configuration may be identified by is refused against the
/// ID — before the configuration is looked up — where an id INSIDE the published length bound is
/// looked up like any other and answered as the configuration that is not there.
///
/// The rows span both halves of the id rule, at the published bound
/// ([`MAX_CONFIGURATION_ID_CHARS`]) and one character past it, over two of the families whose
/// delete is addressed by an id.
#[tokio::test]
async fn a_delete_naming_no_configuration_id_is_refused_against_the_id() {
    let router = router();
    let bucket = "configuration-id-refusals";
    given_a_bucket(&router, "the id rows", bucket).await;

    let at_the_bound = "a".repeat(MAX_CONFIGURATION_ID_CHARS);
    let past_the_bound = "a".repeat(MAX_CONFIGURATION_ID_CHARS + 1);
    // (the case, the id the delete names, whether the id itself is what the refusal names).
    let ids: [(&str, &str, bool); 4] = [
        ("no id at all", "", true),
        ("an id past the published bound", &past_the_bound, true),
        ("an id at the published bound", &at_the_bound, false),
        ("an id inside the bound", "the.configuration_id-1", false),
    ];

    for (family, subresource) in DELETES_THAT_REFUSE_THE_ID {
        for (shape, id, names_the_id) in ids {
            let case = format!("the {family} delete, {shape}");
            let answered = send(
                &router,
                "DELETE",
                &format!("/{bucket}?{subresource}&id={id}"),
                &[],
                "",
            )
            .await;
            let expected = match names_the_id {
                true => (
                    INVALID_CONFIGURATION_ID_STATUS,
                    INVALID_CONFIGURATION_ID_CODE.to_string(),
                    INVALID_CONFIGURATION_ID_MESSAGE.to_string(),
                ),
                false => (
                    NO_SUCH_CONFIGURATION_STATUS,
                    NO_SUCH_CONFIGURATION_CODE.to_string(),
                    NO_SUCH_CONFIGURATION_MESSAGE.to_string(),
                ),
            };
            assert_eq!(
                (
                    answered.status,
                    answered.error_code(),
                    answered.error_message()
                ),
                expected,
                "case {case:?}: expected {expected:?}, got {:?} with body {:?}",
                (
                    answered.status,
                    answered.error_code(),
                    answered.error_message()
                ),
                text(&answered)
            );
        }
    }
}

/// RULE (the same rule, on a third family): the ANALYTICS delete reports an id INSIDE the
/// published bound as a configuration that is not there however it is spelled, and answers the id
/// itself only where the call states none — the one reading every delete of an id-addressed
/// configuration shares.
#[tokio::test]
async fn the_analytics_delete_reports_a_spelled_id_as_a_configuration_that_is_not_there() {
    let router = router();
    let bucket = "analytics-configuration-id";
    given_a_bucket(&router, "the analytics id rows", bucket).await;

    for (case, id, names_the_id) in [
        ("no id at all", "", true),
        ("an id spelled with a character outside the class", "an%20id", false),
        ("an id inside the bound", "the.configuration_id-1", false),
    ] {
        let answered = send(
            &router,
            "DELETE",
            &format!("/{bucket}?analytics&id={id}"),
            &[],
            "",
        )
        .await;
        let expected = match names_the_id {
            true => (
                INVALID_CONFIGURATION_ID_STATUS,
                INVALID_CONFIGURATION_ID_CODE.to_string(),
            ),
            false => (
                NO_SUCH_CONFIGURATION_STATUS,
                NO_SUCH_CONFIGURATION_CODE.to_string(),
            ),
        };
        assert_eq!(
            (answered.status, answered.error_code()),
            expected,
            "case {case:?}: expected {expected:?}, got {:?} with body {:?}",
            (answered.status, answered.error_code()),
            text(&answered)
        );
    }
}
