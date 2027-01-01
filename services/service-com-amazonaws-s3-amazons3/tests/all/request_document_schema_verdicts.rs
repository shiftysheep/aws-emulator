// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal a request DOCUMENT earns when what is wrong with it is its SHAPE rather than a
//! value it carries — and which documents the published schema admits after all.
//!
//! Every assertion drives a real HTTP request through the router (the harness is the one
//! [`super::bucket_lifecycle`] owns), so what is pinned is the wire answer — status, error code,
//! message — rather than any validator's internals.
//!
//! The rules under test, each stated over a SET of documents rather than over one:
//!
//! * A container that names none of a child the published schema requires inside it did not
//!   validate against that schema, which S3 answers with `MalformedXML` and that code's own
//!   fixed sentence — a tag predicate naming no `Key` element included, whatever container of
//!   the lifecycle filter it arrived in. The published BOUNDS on a tag key are about the key a
//!   predicate DOES state (the element spelled empty, or spelled with more characters than the
//!   bounds admit), which is a value the schema admits and a key no object could carry.
//! * A LIST the schema spells with a CONTAINER of its own states a list of NO ENTRIES when the
//!   document names no container at all: the codec cannot tell that from a container spelled
//!   empty, so a `Tagging` document naming no `TagSet` is served and takes every tag away,
//!   while a `Tag` that leaves out a child of the pair is a document that did not validate.
//! * A replication filter's conjunction applies "a logical AND to two or more predicates"
//!   (`ReplicationRuleAndOperator`), so one naming fewer than two combines nothing: that is a
//!   document the schema does not admit, answered BEFORE the destination the rule names is
//!   resolved — as is an element the schema declares nowhere in the container it arrived in.
//! * A request HEADER bound to a member the model confines to a published set is read as the
//!   value it carried: an EMPTY `x-amz-transition-default-minimum-object-size` names no
//!   behaviour the service could apply, and is refused with the value echoed, where the two
//!   spellings that member publishes are applied however a client cases them.

use service_com_amazonaws_s3_amazons3::ops::types::TRANSITION_DEFAULT_MINIMUM_OBJECT_SIZE_VALUES;
use service_com_amazonaws_s3_amazons3::state::{
    tag_key_bounds_message, MALFORMED_XML_CODE, MALFORMED_XML_MESSAGE, MAX_TAG_KEY_CHARS,
};

use super::bucket_lifecycle::{router, send, Answer};
use super::bucket_lifecycle_configuration::{configuration, put_lifecycle, rule};
use super::bucket_replication::versioned_bucket;
use super::object_and_tagging_roundtrip::{bucket, text};
use super::object_tagging::{get_object_tagging, object};

/// The namespace every document of this API is written in.
const XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The expiration a lifecycle rule under test carries, so each row is refused for the predicate
/// it states rather than for carrying no action at all.
const ONE_EXPIRATION: &str = "<Expiration><Days>30</Days></Expiration>";

/// The code S3 answers a configuration it cannot carry out with.
const INVALID_REQUEST: &str = "InvalidRequest";

/// Assert that `answer` is the refusal `code` carrying `message`.
fn assert_refused(case: &str, answer: &Answer, code: &str, message: &str) {
    assert_eq!(
        answer.status,
        400,
        "case {case:?}: expected HTTP 400, got {} with body {:?}",
        answer.status,
        text(answer)
    );
    assert_eq!(
        answer.error_code(),
        code,
        "case {case:?}: expected code {code:?}, got {:?} with body {:?}",
        answer.error_code(),
        text(answer)
    );
    assert_eq!(
        answer.error_message(),
        message,
        "case {case:?}: expected message {message:?}, got {:?}",
        answer.error_message()
    );
}

/// One row of the tag-predicate table: the case, the rule body, and the refusal the document
/// earns.
///
/// The rows differ along WHAT is wrong with the key — the `Key` element left out of the
/// predicate, a predicate that names neither half of the pair, the element spelled empty, and a
/// key one character past the published maximum — and along WHERE the predicate sits (the
/// filter's own `Tag` and the one inside its `And`), since neither the schema nor the bounds
/// belong to the container.
fn tag_predicate_rows() -> Vec<(&'static str, String, &'static str, String)> {
    let over_long = "k".repeat(MAX_TAG_KEY_CHARS + 1);
    vec![
        (
            "a predicate that names no Key element",
            format!(
                "<ID>keyless</ID><Status>Enabled</Status>\
                 <Filter><Tag><Value>data</Value></Tag></Filter>{ONE_EXPIRATION}"
            ),
            MALFORMED_XML_CODE,
            MALFORMED_XML_MESSAGE.to_string(),
        ),
        (
            "a predicate closed on itself, which names neither half of the pair",
            format!(
                "<ID>empty-tag</ID><Status>Enabled</Status>\
                 <Filter><Tag/></Filter>{ONE_EXPIRATION}"
            ),
            MALFORMED_XML_CODE,
            MALFORMED_XML_MESSAGE.to_string(),
        ),
        (
            "a predicate inside an And that names no Key element",
            format!(
                "<ID>keyless-and</ID><Status>Enabled</Status><Filter><And>\
                 <Prefix>logs/</Prefix><Tag><Value>data</Value></Tag></And></Filter>\
                 {ONE_EXPIRATION}"
            ),
            MALFORMED_XML_CODE,
            MALFORMED_XML_MESSAGE.to_string(),
        ),
        (
            "a key element spelled empty, which states a key of no characters",
            format!(
                "<ID>empty-key</ID><Status>Enabled</Status>\
                 <Filter><Tag><Key></Key><Value>data</Value></Tag></Filter>{ONE_EXPIRATION}"
            ),
            INVALID_REQUEST,
            tag_key_bounds_message(),
        ),
        (
            "an empty key inside an And",
            format!(
                "<ID>empty-key-and</ID><Status>Enabled</Status><Filter><And>\
                 <Prefix>logs/</Prefix><Tag><Key></Key><Value>data</Value></Tag></And>\
                 </Filter>{ONE_EXPIRATION}"
            ),
            INVALID_REQUEST,
            tag_key_bounds_message(),
        ),
        (
            "a key one character past the published maximum",
            format!(
                "<ID>over-long-key</ID><Status>Enabled</Status>\
                 <Filter><Tag><Key>{over_long}</Key><Value>data</Value></Tag></Filter>\
                 {ONE_EXPIRATION}"
            ),
            INVALID_REQUEST,
            tag_key_bounds_message(),
        ),
    ]
}

/// RULE: a lifecycle tag predicate that leaves the `Key` element OUT is a document that did not
/// validate against the published schema; one that states a key outside the published bounds on
/// a tag key is refused against those bounds.
#[tokio::test]
async fn a_tag_predicate_missing_its_key_element_is_a_document_that_did_not_validate() {
    let router = router();
    let name = "lifecycle-tag-predicate-shape";
    bucket(&router, name).await;

    for (case, body, code, message) in tag_predicate_rows() {
        let document = configuration(&[rule(&body)]);
        let refused = put_lifecycle(&router, name, &[], &document).await;
        assert_refused(case, &refused, code, &message);
    }
}

/// One row of the tag-set container table: the case and the document, each naming NO `TagSet`
/// container at all.
///
/// The rows differ along HOW the container is left out — the root element opened and closed
/// around nothing, closed on itself, carrying the namespace this API's documents are written in,
/// and behind an XML declaration — because none of them states a tag set of any entries.
fn tag_set_container_rows() -> Vec<(&'static str, String)> {
    vec![
        (
            "a root element opened and closed around nothing",
            "<Tagging></Tagging>".to_string(),
        ),
        ("a root element closed on itself", "<Tagging/>".to_string()),
        (
            "a root element carrying this API's namespace",
            format!("<Tagging xmlns=\"{XMLNS}\"></Tagging>"),
        ),
        (
            "a document behind an XML declaration",
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Tagging></Tagging>".to_string(),
        ),
    ]
}

/// RULE: a `Tagging` document that names no `TagSet` container states a tag set of NO ENTRIES —
/// the write is served and the object is left carrying no tags.
#[tokio::test]
async fn a_tagging_document_naming_no_tag_set_container_takes_every_tag_away() {
    let router = router();
    let name = "tag-set-container-absent";
    bucket(&router, name).await;
    let key = "tagged/object.bin";
    object(&router, name, key).await;

    for (case, document) in tag_set_container_rows() {
        // A tag set to take away, so the empty one the row states is observable.
        let tagged = send(
            &router,
            "PUT",
            &format!("/{name}/{key}?tagging"),
            &[],
            &format!(
                "<Tagging xmlns=\"{XMLNS}\"><TagSet><Tag><Key>team</Key>\
                 <Value>storage</Value></Tag></TagSet></Tagging>"
            ),
        )
        .await;
        assert_eq!(
            tagged.status,
            200,
            "case {case:?}: the subject tag set must be stored first, got {} with body {:?}",
            tagged.status,
            text(&tagged)
        );

        let served = send(
            &router,
            "PUT",
            &format!("/{name}/{key}?tagging"),
            &[],
            &document,
        )
        .await;
        assert_eq!(
            served.status,
            200,
            "case {case:?}: a document naming no tag set states one of no entries, so the \
             write is served; got {} with body {:?}",
            served.status,
            text(&served)
        );

        let read = get_object_tagging(&router, name, key, "").await;
        assert_eq!(
            read.elements("Key"),
            Vec::<String>::new(),
            "case {case:?}: the object must carry no tags afterwards, got {:?}",
            text(&read)
        );
    }
}

/// One row of the tag table: the case, the `Tag` the document carries, and whether the schema
/// admits it.
///
/// The rows differ along which half of the pair the tag states: both, the value spelled empty or
/// closed on itself — which the schema admits, a tag's value being any text at all — and each
/// half left out, which it does not.
fn tag_rows() -> Vec<(&'static str, &'static str, bool)> {
    vec![
        ("a key and a value", "<Tag><Key>team</Key><Value>s3</Value></Tag>", true),
        (
            "a value spelled empty",
            "<Tag><Key>team</Key><Value></Value></Tag>",
            true,
        ),
        (
            "a value closed on itself",
            "<Tag><Key>team</Key><Value/></Tag>",
            true,
        ),
        ("a tag naming no value", "<Tag><Key>team</Key></Tag>", false),
        ("a tag naming no key", "<Tag><Value>s3</Value></Tag>", false),
    ]
}

/// RULE: a `Tag` of a tag set owes both halves of the pair — a document leaving either out did
/// not validate — while the VALUE may be any text, the empty one included.
#[tokio::test]
async fn a_tag_of_a_tag_set_owes_both_halves_of_the_pair() {
    let router = router();
    let name = "tag-set-tag-shape";
    bucket(&router, name).await;
    let key = "tagged/pair.bin";
    object(&router, name, key).await;

    for (case, tag, admitted) in tag_rows() {
        let document = format!("<Tagging xmlns=\"{XMLNS}\"><TagSet>{tag}</TagSet></Tagging>");
        let answer = send(
            &router,
            "PUT",
            &format!("/{name}/{key}?tagging"),
            &[],
            &document,
        )
        .await;
        match admitted {
            true => assert_eq!(
                answer.status,
                200,
                "case {case:?}: the published schema admits this tag, got {} with body {:?}",
                answer.status,
                text(&answer)
            ),
            false => assert_refused(case, &answer, MALFORMED_XML_CODE, MALFORMED_XML_MESSAGE),
        }
    }
}

/// The role a replication configuration under test replicates under.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/s3-replication-role";

/// A destination bucket ARN naming a bucket this emulator does NOT hold, so a document that
/// reaches the destination resolution is answered about that destination — which is what tells
/// a document the schema refuses from a configuration S3 cannot carry out.
const ABSENT_DESTINATION_ARN: &str = "arn:aws:s3:::replication-destination-never-created";

/// A replication configuration carrying one rule whose filter is `filter`.
fn replication_configuration(filter: &str, destination: &str) -> String {
    format!(
        "<ReplicationConfiguration xmlns=\"{XMLNS}\"><Role>{ROLE_ARN}</Role><Rule>\
         <ID>r1</ID><Priority>1</Priority>{filter}<Status>Enabled</Status>\
         <DeleteMarkerReplication><Status>Disabled</Status></DeleteMarkerReplication>\
         <Destination><Bucket>{destination}</Bucket></Destination></Rule>\
         </ReplicationConfiguration>"
    )
}

/// One row of the conjunction table: the case, the `Filter` the rule carries, and how many
/// predicates its conjunction names.
///
/// The rows differ along which predicates the conjunction states and how many: none at all, the
/// key prefix alone, one tag alone, and then the pairs a conjunction really is.
fn conjunction_rows() -> Vec<(&'static str, String, usize)> {
    let tag = "<Tag><Key>team</Key><Value>s3</Value></Tag>";
    vec![
        (
            "a conjunction of nothing",
            "<Filter><And></And></Filter>".to_string(),
            0,
        ),
        (
            "a conjunction of the key prefix alone",
            "<Filter><And><Prefix>a/</Prefix></And></Filter>".to_string(),
            1,
        ),
        (
            "a conjunction of one tag alone",
            format!("<Filter><And>{tag}</And></Filter>"),
            1,
        ),
        (
            "a conjunction of a prefix and a tag",
            format!("<Filter><And><Prefix>a/</Prefix>{tag}</And></Filter>"),
            2,
        ),
        (
            "a conjunction of two tags",
            format!(
                "<Filter><And>{tag}<Tag><Key>stage</Key><Value>live</Value></Tag></And></Filter>"
            ),
            2,
        ),
    ]
}

/// RULE: a replication filter's conjunction names at least two predicates; one naming fewer did
/// not validate against the published schema, and is answered BEFORE the destination the rule
/// names is resolved.
#[tokio::test]
async fn a_replication_conjunction_of_fewer_than_two_predicates_did_not_validate() {
    let router = router();
    let source = "replication-conjunction-source";
    versioned_bucket(&router, source).await;
    let destination = "replication-conjunction-destination";
    versioned_bucket(&router, destination).await;
    let held = format!("arn:aws:s3:::{destination}");

    for (case, filter, predicates) in conjunction_rows() {
        // Against a destination this emulator does NOT hold, so the verdict on the DOCUMENT is
        // what answers rather than the destination's own absence.
        let document = replication_configuration(&filter, ABSENT_DESTINATION_ARN);
        let answer = send(
            &router,
            "PUT",
            &format!("/{source}?replication"),
            &[],
            &document,
        )
        .await;
        match predicates < 2 {
            true => assert_refused(case, &answer, MALFORMED_XML_CODE, MALFORMED_XML_MESSAGE),
            false => assert_eq!(
                answer.error_code(),
                INVALID_REQUEST,
                "case {case:?}: the schema admits this conjunction, so the rule is answered \
                 about the destination it names; got {:?} with body {:?}",
                answer.error_code(),
                text(&answer)
            ),
        }

        // And against a destination it DOES hold, a conjunction the schema admits is stored.
        if predicates >= 2 {
            let document = replication_configuration(&filter, &held);
            let stored = send(
                &router,
                "PUT",
                &format!("/{source}?replication"),
                &[],
                &document,
            )
            .await;
            assert_eq!(
                stored.status,
                200,
                "case {case:?}: expected the configuration to be stored, got {} with body {:?}",
                stored.status,
                text(&stored)
            );
            let read = send(&router, "GET", &format!("/{source}?replication"), &[], "").await;
            assert!(
                read.element("Role").as_deref() == Some(ROLE_ARN),
                "case {case:?}: the stored configuration must read back, got {:?}",
                text(&read)
            );
        }
    }
}

/// One row of the undeclared-element table: the case and the document.
///
/// The rows differ along WHERE the element the schema declares nowhere arrived — beside a
/// destination's bucket, inside a rule, and as the root element the payload claims to be — since
/// an element is judged against the container it arrived in.
fn undeclared_element_rows() -> Vec<(&'static str, String)> {
    vec![
        (
            "an element the schema declares nowhere inside a destination",
            format!(
                "<ReplicationConfiguration xmlns=\"{XMLNS}\"><Role>{ROLE_ARN}</Role><Rule>\
                 <ID>r1</ID><Filter><Prefix>a/</Prefix></Filter><Status>Enabled</Status>\
                 <Priority>1</Priority>\
                 <DeleteMarkerReplication><Status>Disabled</Status></DeleteMarkerReplication>\
                 <Destination><Bucket>{ABSENT_DESTINATION_ARN}</Bucket>\
                 <Buckets>two</Buckets></Destination></Rule></ReplicationConfiguration>"
            ),
        ),
        (
            "a misspelled container inside a rule",
            format!(
                "<ReplicationConfiguration xmlns=\"{XMLNS}\"><Role>{ROLE_ARN}</Role><Rule>\
                 <ID>r1</ID><Filtre><Prefix>a/</Prefix></Filtre><Status>Enabled</Status>\
                 <Destination><Bucket>{ABSENT_DESTINATION_ARN}</Bucket></Destination>\
                 </Rule></ReplicationConfiguration>"
            ),
        ),
        (
            "a root element naming another container of this API",
            format!(
                "<ReplicationConfigurations xmlns=\"{XMLNS}\"><Role>{ROLE_ARN}</Role><Rule>\
                 <ID>r1</ID><Filter><Prefix>a/</Prefix></Filter><Status>Enabled</Status>\
                 <Priority>1</Priority>\
                 <DeleteMarkerReplication><Status>Disabled</Status></DeleteMarkerReplication>\
                 <Destination><Bucket>{ABSENT_DESTINATION_ARN}</Bucket></Destination>\
                 </Rule></ReplicationConfigurations>"
            ),
        ),
    ]
}

/// RULE: a replication document naming an element the published schema declares nowhere in the
/// container it arrived in did not validate — answered before the destination it names is
/// resolved.
#[tokio::test]
async fn a_replication_document_naming_an_undeclared_element_did_not_validate() {
    let router = router();
    let source = "replication-undeclared-element-source";
    versioned_bucket(&router, source).await;

    for (case, document) in undeclared_element_rows() {
        let answer = send(
            &router,
            "PUT",
            &format!("/{source}?replication"),
            &[],
            &document,
        )
        .await;
        assert_refused(case, &answer, MALFORMED_XML_CODE, MALFORMED_XML_MESSAGE);
    }
}

/// The header a lifecycle put names the minimum-object-size behaviour in.
const MINIMUM_OBJECT_SIZE_HEADER: &str = "x-amz-transition-default-minimum-object-size";

/// RULE: an empty `x-amz-transition-default-minimum-object-size` names no behaviour the service
/// could apply and is refused with the value echoed; the published spellings are applied however
/// a client cases them.
#[tokio::test]
async fn an_empty_minimum_object_size_header_names_no_behaviour() {
    let router = router();
    let name = "lifecycle-minimum-object-size-header";
    bucket(&router, name).await;
    let document = configuration(&[rule(&format!(
        "<ID>sized</ID><Status>Enabled</Status><Filter><Prefix>logs/</Prefix></Filter>\
         {ONE_EXPIRATION}"
    ))]);

    // One row per way a value states NOTHING: the header sent empty, which names no behaviour
    // at all.
    for (case, value) in [("the header sent empty", "")] {
        let refused = put_lifecycle(
            &router,
            name,
            &[(MINIMUM_OBJECT_SIZE_HEADER, value)],
            &document,
        )
        .await;
        assert_refused(
            case,
            &refused,
            INVALID_REQUEST,
            &format!("Invalid TransitionDefaultMinimumObjectSize found: {value}"),
        );
    }

    // And every spelling the member publishes is applied, in the case the model gives it and in
    // the ones a client may send it in.
    for published in TRANSITION_DEFAULT_MINIMUM_OBJECT_SIZE_VALUES {
        for value in [
            published.to_string(),
            published.to_uppercase(),
            published.to_lowercase(),
        ] {
            let stored = put_lifecycle(
                &router,
                name,
                &[(MINIMUM_OBJECT_SIZE_HEADER, &value)],
                &document,
            )
            .await;
            assert_eq!(
                stored.status,
                200,
                "case {value:?}: the behaviour the member publishes must be applied, got {} \
                 with body {:?}",
                stored.status,
                text(&stored)
            );
            assert_eq!(
                stored.header(MINIMUM_OBJECT_SIZE_HEADER).as_deref(),
                Some(*published),
                "case {value:?}: the applied behaviour must be reported as the member spells it"
            );
        }
    }
}
