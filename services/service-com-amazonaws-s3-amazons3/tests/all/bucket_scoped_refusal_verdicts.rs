// SPDX-License-Identifier: CC0-1.0

//! WHICH verdict a bucket-scoped call earns when more than one could be answered: "the method
//! is not allowed against this resource", "the name names no bucket", "the endpoint cannot
//! place the bucket there", "the id is not an id" and "the configuration is not there".
//!
//! Every rule here is about the ORDER and the SUBJECT of a refusal — what the request is told is
//! wrong — and each is read off the model or off a published naming rule:
//!
//! 1. **A sub-resource is a resource OF the address it is stated at, under the METHODS this
//!    model binds an operation on it with.** A method the selected sub-resource serves no
//!    operation under, and a selector stated at an address whose NAME the published rules
//!    reserve to another S3 resource kind (an access point alias and the two other alias forms),
//!    are refused `MethodNotAllowed` (405) with the `<Method>` the request used and the
//!    `<ResourceType>` S3 names the resource by, never as the bucket being absent. A HEAD of
//!    such an alias, which the API documents as standing in place of a bucket name, is likewise
//!    a request S3 cannot read as a HEAD of a bucket (HTTP 400) rather than a bucket that is not
//!    there.
//! 2. **A name no request can ADDRESS a bucket by is refused for the name.** The syntax a
//!    request may name a bucket by is the legacy US East (N. Virginia) rules' two sentences
//!    about the TEXT of a name — its character class and its length bound — because a bucket
//!    created under those rules still exists and a path-style request still addresses it. A name
//!    outside them earns `InvalidBucketName` (400) naming the rejected name; a name only the
//!    CREATE rules refuse still addresses a bucket, which is simply not there (404).
//! 3. **WHERE a create asks the bucket to be placed is judged before the NAME it asks for.** A
//!    regional endpoint can only create a bucket in its own Region, so a create whose location
//!    constraint names another one is a request that endpoint cannot serve whatever name it
//!    carries.
//! 4. **A DELETE naming an id no bucket configuration may be identified by is refused against
//!    the ID**, before the configuration is looked up: no put could have recorded one under it.
//!    WHICH half of the published id rule a family judges that way is that family's own.
//! 5. **A replication rule names the key a replica is sealed under and the objects that key
//!    seals together**: a destination carrying an `EncryptionConfiguration` while the rule
//!    selects none of the KMS-encrypted objects is refused `InvalidRequest`, and a bucket
//!    carrying no replication configuration at all answers
//!    `ReplicationConfigurationNotFoundError` (404) rather than an empty document.
//!
//! Every assertion drives a real HTTP request through the router (the harness
//! [`super::bucket_lifecycle`] owns), so what is pinned is the wire document — status, `<Code>`,
//! `<Message>` and the members that name the subject — and never a handler's internals.

use service_com_amazonaws_s3_amazons3::state::{
    INVALID_BUCKET_NAME_CODE, METHOD_NOT_ALLOWED_CODE, METHOD_NOT_ALLOWED_MESSAGE,
    REPLICATION_CONFIGURATION_NOT_FOUND_CODE,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{create_bucket, router, send, send_in_region};
use super::bucket_replication::{replication_destinations, versioned_bucket};
use super::object_and_tagging_roundtrip::text;

/// The status S3 renders `MethodNotAllowed` at.
const METHOD_NOT_ALLOWED_STATUS: u16 = 405;

/// The XML namespace an S3 request payload carries.
const XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// Stand a bucket up, failing the case loudly when the create did not take.
async fn given_a_bucket(router: &MultiServiceRouter, case: &str, bucket: &str) {
    let created = create_bucket(router, bucket, None, None).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: the bucket {bucket:?} must be created first, got {} with body {:?}",
        created.status,
        text(&created)
    );
}

/// RULE 1: a sub-resource used with a METHOD it binds no operation under is refused for the
/// method, naming the method used and S3's token for the resource it was used against — never as
/// the bucket being absent.
///
/// The rows differ along what the rule generalises over: WHICH selector is stated (a bucket's
/// and an object's, one spelled in camel case and one hyphenated), WHICH method it is stated
/// with, and whether the bucket it names is one this emulator holds; the served rows are what
/// keeps the refusal about the method rather than about sub-resources generally.
#[tokio::test]
async fn a_subresource_used_with_a_method_it_binds_no_operation_under_is_refused() {
    let router = router();
    let bucket = "subresource-address-probe";
    given_a_bucket(&router, "the address rows", bucket).await;

    // (the case, the method, the path and query, the `<ResourceType>` the refusal must name).
    let refused: [(&str, &str, String, &str); 4] = [
        (
            "a DELETE of a bucket's versioning",
            "DELETE",
            format!("/{bucket}?versioning"),
            "VERSIONING",
        ),
        (
            "a PUT of a read-only sub-resource spelled in camel case",
            "PUT",
            format!("/{bucket}?policyStatus"),
            "POLICY_STATUS",
        ),
        (
            "a DELETE of a bucket's request payment configuration",
            "DELETE",
            format!("/{bucket}?requestPayment"),
            "REQUEST_PAYMENT",
        ),
        (
            "the same method on a bucket this emulator does not hold",
            "DELETE",
            "/absent-bucket-probe?versioning".to_string(),
            "VERSIONING",
        ),
    ];
    for (case, method, uri, resource_type) in &refused {
        let answer = send(&router, method, uri, &[], "").await;
        assert_eq!(
            answer.status, METHOD_NOT_ALLOWED_STATUS,
            "case {case:?}: expected HTTP {METHOD_NOT_ALLOWED_STATUS}, got {} with body {:?}",
            answer.status,
            text(&answer)
        );
        assert_eq!(
            answer.error_code(),
            METHOD_NOT_ALLOWED_CODE,
            "case {case:?}: expected the code {METHOD_NOT_ALLOWED_CODE:?}, got {:?}",
            answer.error_code()
        );
        assert_eq!(
            answer.error_message(),
            METHOD_NOT_ALLOWED_MESSAGE,
            "case {case:?}: expected the message {METHOD_NOT_ALLOWED_MESSAGE:?}, got {:?}",
            answer.error_message()
        );
        assert_eq!(
            answer.element("Method").as_deref(),
            Some(*method),
            "case {case:?}: the document must name the method used, got {:?} in {:?}",
            answer.element("Method"),
            text(&answer)
        );
        assert_eq!(
            answer.element("ResourceType").as_deref(),
            Some(*resource_type),
            "case {case:?}: the document must name the resource addressed, got {:?} in {:?}",
            answer.element("ResourceType"),
            text(&answer)
        );
    }

    // And the addresses this model DOES bind an operation on: each is served by its own
    // operation rather than refused for the method.
    for (case, method, uri, status) in [
        (
            "a read of the same sub-resource",
            "GET",
            format!("/{bucket}?versioning"),
            200,
        ),
        (
            "a sub-resource bound at an object's address",
            "GET",
            format!("/{bucket}/report.csv?acl"),
            404,
        ),
        (
            "a sub-resource bound at both addresses, read at the bucket",
            "GET",
            format!("/{bucket}?tagging"),
            404,
        ),
    ] {
        let answer = send(&router, method, &uri, &[], "").await;
        assert_eq!(
            answer.status, status,
            "case {case:?}: expected HTTP {status}, got {} with body {:?}",
            answer.status,
            text(&answer)
        );
        assert_ne!(
            answer.error_code(),
            METHOD_NOT_ALLOWED_CODE,
            "case {case:?}: the address binds an operation, so it is not refused for the method"
        );
    }
}

/// RULE 1b: a name whose SUFFIX the published rules reserve to another S3 resource KIND
/// addresses that kind and not a general purpose bucket — so a sub-resource call naming one is
/// refused for the METHOD, and a HEAD of an access point's ALIAS, which the API documents as
/// standing in place of a bucket name, is a request S3 cannot read as a HEAD of a bucket.
///
/// The rows span every published suffix: the three ALIAS forms, and the two that name a BUCKET
/// this service serves — a directory bucket and a table bucket — which keep the answer about the
/// bucket they address.
#[tokio::test]
async fn a_name_reserved_to_another_resource_kind_addresses_no_bucket_subresource() {
    let router = router();

    // (the case, the suffix, whether it names a resource of ANOTHER kind).
    for (case, suffix, another_kind) in [
        ("an access point alias", "-s3alias", true),
        ("an Object Lambda Access Point alias", "--ol-s3", true),
        ("a Multi-Region Access Point alias", ".mrap", true),
        ("a directory bucket", "--usw2-az1--x-s3", false),
        ("a table bucket", "--table-s3", false),
    ] {
        let name = format!("quarterly-logs{suffix}");
        let read = send(&router, "GET", &format!("/{name}?encryption"), &[], "").await;
        match another_kind {
            true => {
                assert_eq!(
                    (read.status, read.error_code()),
                    (
                        METHOD_NOT_ALLOWED_STATUS,
                        METHOD_NOT_ALLOWED_CODE.to_string()
                    ),
                    "case {case:?}: the address names no general purpose bucket, so its \
                     sub-resource call is refused for the method, got {:?} with body {:?}",
                    (read.status, read.error_code()),
                    text(&read)
                );
                assert_eq!(
                    read.element("ResourceType").as_deref(),
                    Some("ENCRYPTION"),
                    "case {case:?}: that refusal names the resource addressed, got {:?}",
                    read.element("ResourceType")
                );
            }
            false => assert_eq!(
                (read.status, read.error_code()),
                (404, "NoSuchBucket".to_string()),
                "case {case:?}: the suffix names a bucket this service serves, so the answer is \
                 about the bucket, got {:?} with body {:?}",
                (read.status, read.error_code()),
                text(&read)
            ),
        }
        // And the HEAD of the bucket itself: the ACCESS POINT alias is the form the API
        // documents as standing in place of a bucket name, so one that reaches no access point
        // is a request S3 cannot read as a HEAD of a bucket; every other name addresses a bucket
        // that is simply not there.
        let headed = send(&router, "HEAD", &format!("/{name}"), &[], "").await;
        let expected = match suffix == "-s3alias" {
            true => 400,
            false => 404,
        };
        assert_eq!(
            headed.status, expected,
            "case {case:?} on HeadBucket: expected HTTP {expected}, got {}",
            headed.status
        );
    }

    // The suffix the HEAD rule reads is one the published catalog of reserved suffixes carries,
    // so the rule and the catalog cannot drift apart.
    assert!(
        service_common::s3_bucket_name::RESERVED_SUFFIXES.contains(&"-s3alias"),
        "the access point alias suffix must be one the published rules reserve, got {:?}",
        service_common::s3_bucket_name::RESERVED_SUFFIXES
    );
}

/// RULE 2: a name outside the SYNTAX S3 can address a bucket by — its character class and its
/// length bound — is refused for the NAME, and a name only the CREATE rules refuse addresses a
/// bucket that is simply not there.
///
/// The rows span both ends of that split: each sentence of the addressing syntax, at the
/// published length bound and one character past it, and each sentence of the create's own rules
/// that the addressing syntax does not read.
#[tokio::test]
async fn a_name_outside_the_addressing_syntax_is_refused_for_the_name() {
    let router = router();

    let too_long = "b".repeat(256);
    for (case, spelled, addressed) in [
        ("a tilde", "probe~bucket".to_string(), "probe~bucket"),
        ("parentheses", "probe(bucket)".to_string(), "probe(bucket)"),
        ("a percent-encoded space", "probe%20bucket".to_string(), "probe bucket"),
        ("one character short of the length bound", "ab".to_string(), "ab"),
        ("one character past the length bound", too_long.clone(), too_long.as_str()),
    ] {
        for (call, method, uri) in [
            ("GetBucketEncryption", "GET", format!("/{spelled}?encryption")),
            ("GetBucketTagging", "GET", format!("/{spelled}?tagging")),
            ("DeleteBucket", "DELETE", format!("/{spelled}")),
        ] {
            let answer = send(&router, method, &uri, &[], "").await;
            assert_eq!(
                answer.status, 400,
                "case {case:?} on {call}: expected HTTP 400, got {} with body {:?}",
                answer.status,
                text(&answer)
            );
            assert_eq!(
                answer.error_code(),
                INVALID_BUCKET_NAME_CODE,
                "case {case:?} on {call}: expected the code {INVALID_BUCKET_NAME_CODE:?}, got \
                 {:?}",
                answer.error_code()
            );
            assert_eq!(
                answer.element("BucketName").as_deref(),
                Some(addressed),
                "case {case:?} on {call}: the document must name the rejected bucket, got {:?}",
                answer.element("BucketName")
            );
        }
        let headed = send(&router, "HEAD", &format!("/{spelled}"), &[], "").await;
        assert_eq!(
            headed.status, 400,
            "case {case:?} on HeadBucket: expected HTTP 400, got {}",
            headed.status
        );
    }

    // A name the ADDRESSING syntax admits is a different answer: every sentence of the create's
    // own rules that this syntax does not read leaves a name a request still addresses a bucket
    // by, and the answer is about the bucket, which is not there.
    for (case, name) in [
        ("a name formatted as an IP address", "192.168.5.4"),
        ("an upper-case name", "Absent-But-Addressable"),
        ("an underscore", "absent_but_addressable"),
        ("a leading hyphen", "-absent-but-addressable"),
        ("a leading period", ".absent-but-addressable"),
        ("a trailing hyphen", "absent-but-addressable-"),
        ("two adjacent periods", "absent..but.addressable"),
        ("a reserved prefix", "amzn-s3-demo-absent"),
        ("the shortest name the syntax admits", "abc"),
    ] {
        let answer = send(&router, "GET", &format!("/{name}?encryption"), &[], "").await;
        assert_eq!(
            answer.status, 404,
            "case {case:?}: an addressable name that holds no bucket is absent, got {} with \
             body {:?}",
            answer.status,
            text(&answer)
        );
        assert_eq!(
            answer.error_code(),
            "NoSuchBucket",
            "case {case:?}: expected NoSuchBucket, got {:?}",
            answer.error_code()
        );
    }
}

/// RULE 3: a create is judged by WHERE it asks the bucket to be placed before it is judged by
/// the NAME it asks for — and a create that states no location at all, at an endpoint that
/// cannot place a bucket in the Region an absent constraint means, is answered for the BODY it
/// did not send.
///
/// The rows differ along what the rule generalises over: whether the name is one the create
/// rules admit, which Region the constraint names (one the model publishes and one it does not),
/// whether the create asks for tags, and whether it carries a document at all.
#[tokio::test]
async fn a_creates_location_is_judged_before_its_name() {
    let router = router();

    // The constraint the endpoint cannot serve leads, whichever name the create carries: the
    // endpoint is `us-east-1`'s and the constraint names another Region.
    for (case, name) in [
        ("a name the create rules admit", "location-before-name"),
        ("a name they do not", "Location_Before_Name"),
        ("a name formatted as an IP address", "192.168.5.4"),
    ] {        let payload = format!(
            "<CreateBucketConfiguration xmlns=\"{XMLNS}\">\
             <LocationConstraint>us-west-2</LocationConstraint>\
             </CreateBucketConfiguration>"
        );
        let answer = send(&router, "PUT", &format!("/{name}"), &[], &payload).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} with body {:?}",
            answer.status,
            text(&answer)
        );
        assert_eq!(
            answer.error_code(),
            "IllegalLocationConstraintException",
            "case {case:?}: the endpoint cannot place the bucket in that Region, got {:?} in \
             {:?}",
            answer.error_code(),
            text(&answer)
        );
        assert_eq!(
            answer.error_message(),
            "The us-west-2 location constraint is incompatible for the region specific \
             endpoint this request was sent to.",
            "case {case:?}: expected the sentence naming the constraint, got {:?}",
            answer.error_message()
        );
    }

    // A value no published Region names is the same statement at a regional endpoint: the
    // endpoint serves its own Region and nothing else.
    let rejected = send(
        &router,
        "PUT",
        "/unserved-region-probe",
        &[],
        &format!(
            "<CreateBucketConfiguration xmlns=\"{XMLNS}\">\
             <LocationConstraint>us-west-9</LocationConstraint></CreateBucketConfiguration>"
        ),
    )
    .await;
    assert_eq!(
        rejected.error_code(),
        "IllegalLocationConstraintException",
        "case \"a Region the model does not publish\": got {:?} in {:?}",
        rejected.error_code(),
        text(&rejected)
    );

    // A create that asks for TAGS is refused for the CONSTRAINT itself, which the document
    // names in its own member.
    let tagged = send(
        &router,
        "PUT",
        "/tagged-cross-region-probe",
        &[],
        &format!(
            "<CreateBucketConfiguration xmlns=\"{XMLNS}\">\
             <LocationConstraint>us-west-2</LocationConstraint>\
             <Tags><Tag><Key>team</Key><Value>data</Value></Tag></Tags>\
             </CreateBucketConfiguration>"
        ),
    )
    .await;
    assert_eq!(
        (tagged.status, tagged.error_code()),
        (400, "InvalidLocationConstraint".to_string()),
        "case \"a tagged create across Regions\": expected the constraint refusal, got {:?} in \
         {:?}",
        (tagged.status, tagged.error_code()),
        text(&tagged)
    );
    assert_eq!(
        tagged.element("LocationConstraint").as_deref(),
        Some("us-west-2"),
        "case \"a tagged create across Regions\": the document must name the constraint, got \
         {:?}",
        tagged.element("LocationConstraint")
    );

    // A create that sent NO document at all states its location nowhere, and the configuration
    // is not a required member of the request, so it asks for the one Region the unspecified
    // constraint means: an endpoint that cannot serve that Region answers for the location.
    let bodyless = send_in_region(
        &router,
        "us-west-2",
        "PUT",
        "/bodyless-regional-create",
        &[],
        "",
    )
    .await;
    assert_eq!(
        (bodyless.status, bodyless.error_code()),
        (400, "IllegalLocationConstraintException".to_string()),
        "case \"a create with no document at a regional endpoint\": expected the location \
         refusal, got {:?} in {:?}",
        (bodyless.status, bodyless.error_code()),
        text(&bodyless)
    );
    assert_eq!(
        bodyless.error_message(),
        "The unspecified location constraint is incompatible for the region specific endpoint \
         this request was sent to.",
        "case \"a create with no document at a regional endpoint\": got {:?}",
        bodyless.error_message()
    );

    // And the same create at the endpoint that CAN serve the Region an absent constraint means
    // is served: the rules above are about the endpoint and not about a body a create owes.
    let served = create_bucket(&router, "bodyless-default-create", None, None).await;
    assert_eq!(
        served.status, 200,
        "case \"a create with no document at the default Region's endpoint\": expected HTTP \
         200, got {} with body {:?}",
        served.status,
        text(&served)
    );
}

/// RULE 4: a delete naming an id no bucket configuration may be identified by is refused against
/// the ID, before the configuration is looked up — and WHICH half of the published id rule a
/// family judges that way is that family's own.
///
/// The rows span the published id rule — a value stated at all, and its character class — over
/// every family whose delete is addressed by an id, and keep an id the rule ADMITS answering as
/// the configuration that is not there.
#[tokio::test]
async fn a_delete_naming_no_configuration_id_is_refused_against_the_id() {
    let router = router();
    let bucket = "configuration-id-verdicts";
    given_a_bucket(&router, "the id rows", bucket).await;

    // The S3 Inventory and S3 Intelligent-Tiering deletes judge the WHOLE id rule before the
    // lookup; the analytics and metrics deletes look up every spelling inside the published
    // bound and answer the configuration as the one that is not there (recorded behaviour, and
    // the split `crate::service::configuration_id` holds).
    for (family, refuses_a_spelled_id) in [
        ("inventory", true),
        ("intelligent-tiering", true),
        ("metrics", false),
        ("analytics", false),
    ] {
        for (case, id, outside_the_class) in [
            ("a space", "an%20id", true),
            ("a slash", "reports/daily", true),
            ("a colon", "arn%3Areports", true),
            ("no id at all", "", false),
            ("an id the rule admits", "the.configuration_id-1", false),
        ] {
            let answer = send(
                &router,
                "DELETE",
                &format!("/{bucket}?{family}&id={id}"),
                &[],
                "",
            )
            .await;
            // A call that states NO id is refused against the id by every family; a spelled one
            // by the families that judge the whole rule, and looked up by the others.
            let refused = match outside_the_class {
                true => refuses_a_spelled_id,
                false => id.is_empty(),
            };
            let expected = match refused {
                true => (400, "InvalidConfigurationId".to_string()),
                false => (404, "NoSuchConfiguration".to_string()),
            };
            assert_eq!(
                (answer.status, answer.error_code()),
                expected,
                "case {case:?} on the {family} delete: expected {expected:?}, got {:?} in {:?}",
                (answer.status, answer.error_code()),
                text(&answer)
            );
            if refused {
                assert_eq!(
                    answer.error_message(),
                    "The specified configuration id is invalid.",
                    "case {case:?} on the {family} delete: got {:?}",
                    answer.error_message()
                );
            }
        }
    }
}

/// RULE 5: a destination that names the key a replica is sealed under while its rule selects
/// none of the objects that key seals is refused, and a bucket carrying no replication
/// configuration answers that it has none.
///
/// The rows span both halves of the published requirement — the criteria without the key and the
/// key without the criteria — and the pair that satisfies it.
#[tokio::test]
async fn a_replication_rule_names_its_replica_key_and_the_objects_it_seals_together() {
    let router = router();
    let bucket = "replication-encryption-verdicts";
    versioned_bucket(&router, bucket).await;
    replication_destinations(&router).await;

    // A bucket that was never given a configuration reports that it has none.
    let absent = send(&router, "GET", &format!("/{bucket}?replication"), &[], "").await;
    assert_eq!(
        (absent.status, absent.error_code()),
        (404, REPLICATION_CONFIGURATION_NOT_FOUND_CODE.to_string()),
        "case \"a bucket with no replication configuration\": expected the not-found refusal, \
         got {:?} in {:?}",
        (absent.status, absent.error_code()),
        text(&absent)
    );

    let destination = "arn:aws:s3:::replication-destination";
    let role = "arn:aws:iam::000000000000:role/s3-replication-role";
    let key = "arn:aws:kms:us-east-1:000000000000:key/00000000-0000-0000-0000-000000000000";
    // (the case, the `SourceSelectionCriteria` the rule carries, the `EncryptionConfiguration`
    // its destination carries, the sentence the put earns — `None` for a pair S3 applies).
    let rows: [(&str, &str, String, Option<&str>); 4] = [
        (
            "an encryption configuration and no selection criteria",
            "",
            format!("<EncryptionConfiguration><ReplicaKmsKeyID>{key}</ReplicaKmsKeyID>\
                     </EncryptionConfiguration>"),
            Some("SseKmsEncryptedObjects must be specified if EncryptionConfiguration is \
                  present."),
        ),
        (
            "an empty encryption configuration and no selection criteria",
            "",
            "<EncryptionConfiguration></EncryptionConfiguration>".to_string(),
            Some("SseKmsEncryptedObjects must be specified if EncryptionConfiguration is \
                  present."),
        ),
        (
            "selection criteria and no encryption configuration",
            "<SourceSelectionCriteria><SseKmsEncryptedObjects><Status>Enabled</Status>\
             </SseKmsEncryptedObjects></SourceSelectionCriteria>",
            String::new(),
            Some(
                "ReplicaKmsKeyID or UseSourceMultiRegionKey must be specified in \
                 EncryptionConfiguration when SseKmsEncryptedObjects is enabled.",
            ),
        ),
        (
            "both halves of the requirement",
            "<SourceSelectionCriteria><SseKmsEncryptedObjects><Status>Enabled</Status>\
             </SseKmsEncryptedObjects></SourceSelectionCriteria>",
            format!("<EncryptionConfiguration><ReplicaKmsKeyID>{key}</ReplicaKmsKeyID>\
                     </EncryptionConfiguration>"),
            None,
        ),
    ];
    for (case, criteria, encryption, refusal) in &rows {
        let payload = format!(
            "<ReplicationConfiguration xmlns=\"{XMLNS}\"><Role>{role}</Role><Rule>\
             <ID>{case}</ID><Prefix></Prefix><Status>Enabled</Status>{criteria}\
             <Destination><Bucket>{destination}</Bucket>{encryption}</Destination>\
             </Rule></ReplicationConfiguration>"
        );
        let answer = send(
            &router,
            "PUT",
            &format!("/{bucket}?replication"),
            &[],
            &payload,
        )
        .await;
        match refusal {
            Some(message) => {
                assert_eq!(
                    (answer.status, answer.error_code()),
                    (400, "InvalidRequest".to_string()),
                    "case {case:?}: expected the request refusal, got {:?} in {:?}",
                    (answer.status, answer.error_code()),
                    text(&answer)
                );
                assert_eq!(
                    answer.error_message(),
                    *message,
                    "case {case:?}: expected the sentence naming the requirement, got {:?}",
                    answer.error_message()
                );
                // Refused BEFORE anything is written: the bucket still carries no
                // configuration at all.
                let read = send(&router, "GET", &format!("/{bucket}?replication"), &[], "").await;
                assert_eq!(
                    read.error_code(),
                    REPLICATION_CONFIGURATION_NOT_FOUND_CODE,
                    "case {case:?}: a refused put must leave the bucket unconfigured, got {:?}",
                    read.error_code()
                );
            }
            None => {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: S3 applies this pair, got {} with body {:?}",
                    answer.status,
                    text(&answer)
                );
                // And the configuration reads back through the same sub-resource.
                let read = send(&router, "GET", &format!("/{bucket}?replication"), &[], "").await;
                assert_eq!(
                    read.status, 200,
                    "case {case:?}: the stored configuration must read back, got {} with body \
                     {:?}",
                    read.status,
                    text(&read)
                );
                assert_eq!(
                    read.element("ReplicaKmsKeyID").as_deref(),
                    Some(key),
                    "case {case:?}: the report must carry the replica key, got {:?} in {:?}",
                    read.element("ReplicaKmsKeyID"),
                    text(&read)
                );
            }
        }
    }
}
