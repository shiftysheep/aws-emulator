// SPDX-License-Identifier: CC0-1.0

//! What `PutBucketReplication` refuses a rule's DESTINATION for, and in which words.
//!
//! Both rules here are about the destination half of a replication configuration, which is this
//! service's own state and needs no other service mounted, so they are read in this crate
//! through its own wire harness (they were driven on the assembled router before, where mounting
//! every service bought them nothing).
//!
//! The rules under test:
//!
//! 1. A rule whose destination could never RECEIVE a replica is not stored: replication copies
//!    object versions, so the destination bucket has to exist and to keep versions, the same
//!    requirement the source satisfies ("the destination bucket … must have versioning enabled",
//!    the operation's own documentation). Such a configuration is refused `InvalidRequest`
//!    (HTTP 400) with the sentence stating the requirement the destination broke, and the bucket
//!    keeps whatever configuration it had.
//! 2. A destination whose MEMBERS do not pair is refused the same way: each documented pairing a
//!    container can state one half of, and every storage class outside the ones a replica is
//!    stored in, earn the code of the class that fault belongs to — `InvalidRequest` for a
//!    configuration S3 cannot carry out, `InvalidArgument` for a MEMBER carrying a value it may
//!    not carry in the destination it arrived in — with the sentence stating what the container
//!    broke, while the halves stated together, and a class a replica may be stored in, are
//!    stored.
//! 3. A `Destination$Bucket` that is not a bucket ARN at all is refused `InvalidArgument` for
//!    the PARSE of that value, before the bucket it would name is looked for, and nothing is
//!    stored.
//!
//! Every assertion drives a real HTTP request through the router (the harness the
//! bucket-lifecycle suite owns), so what is pinned is the wire document: the status, the
//! `<Code>` and the `<Message>`.
//!
//! The rows differ along what the rules generalise over: the STATE of the destination (absent,
//! never versioned, versioning suspended, the source itself, ready), and WHICH member pairing
//! the container states one half of.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{create_bucket, router, send, Answer};
use super::bucket_replication::versioned_bucket;

/// The XML namespace a client puts on an Amazon S3 request payload.
const XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The ARN of the IAM role S3 assumes when it replicates objects.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/s3-replication-role";

/// The code S3 answers a request whose content it cannot carry out as given, and the HTTP
/// status its published error list carries for it.
const INVALID_REQUEST: &str = "InvalidRequest";
/// See [`INVALID_REQUEST`].
const BAD_REQUEST: u16 = 400;
/// The code S3 answers a MEMBER carrying a value it may not carry in the destination it arrived
/// in, at the same status.
const INVALID_ARGUMENT: &str = "InvalidArgument";
/// See [`INVALID_ARGUMENT`] — the sentence S3 refuses a `Metrics` block whose `EventThreshold`
/// has no enabled `ReplicationTime` to be measured against with: fixed text naming the two
/// containers the rule is about and nothing of the request.
const EVENT_THRESHOLD_WITHOUT_REPLICATION_TIME: &str =
    "Metrics cannot contain an event threshold when ReplicationTime is not specified or Disabled";
/// See [`INVALID_ARGUMENT`] — the sentence S3 refuses a `Destination$Bucket` it cannot read as a
/// bucket ARN with: fixed text about the PARSE of that value, echoing nothing of it.
const DESTINATION_BUCKET_ARN_UNPARSEABLE: &str = "Failed to parse bucket ARN";

/// The S3 Replication Time Control container and the metrics that measure it, each with the
/// 15-minute threshold S3 RTC publishes.
const REPLICATION_TIME: &str =
    "<ReplicationTime><Status>Enabled</Status><Time><Minutes>15</Minutes></Time>\
     </ReplicationTime>";
/// See [`REPLICATION_TIME`].
const METRICS: &str =
    "<Metrics><Status>Enabled</Status><EventThreshold><Minutes>15</Minutes></EventThreshold>\
     </Metrics>";

/// See [`REPLICATION_TIME`] — the same metrics with no threshold inside them, which is the
/// replication metrics a destination may enable with no time control at all.
const METRICS_WITHOUT_THRESHOLD: &str = "<Metrics><Status>Enabled</Status></Metrics>";

/// See [`REPLICATION_TIME`] — the time control DISABLED, which measures nothing: the threshold
/// inside a `Metrics` block beside it has no enabled control to be measured against, exactly as
/// one beside no control at all has none.
const REPLICATION_TIME_DISABLED: &str =
    "<ReplicationTime><Status>Disabled</Status><Time><Minutes>15</Minutes></Time>\
     </ReplicationTime>";

/// The code S3 answers a document the published schema does not admit with, and the fixed
/// sentence that code publishes.
const MALFORMED_XML: &str = "MalformedXML";
/// See [`MALFORMED_XML`].
const MALFORMED_XML_MESSAGE: &str = "The XML you provided was not well-formed or did not \
                                     validate against our published schema";

/// The `ReplicationConfiguration` payload replicating the whole bucket into `destination`,
/// whose `Destination` carries the `extra` elements the row names and whose rule carries
/// `rule_extra`.
fn replication_payload_with(destination: &str, extra: &str, rule_extra: &str) -> String {
    // A rule carrying a `Filter` is written in the V2 schema, which requires a
    // `DeleteMarkerReplication` element of it ("if you specify a `Filter` in your replication
    // configuration, you must also include a `DeleteMarkerReplication` element", the model's own
    // `DeleteMarkerReplication` documentation), so one stands here unless the row names its own.
    let delete_markers = match rule_extra.contains("DeleteMarkerReplication") {
        true => "",
        false => "<DeleteMarkerReplication><Status>Disabled</Status></DeleteMarkerReplication>",
    };
    format!(
        "<ReplicationConfiguration xmlns=\"{XMLNS}\"><Role>{ROLE_ARN}</Role>\
         <Rule><Priority>1</Priority><Filter></Filter><Status>Enabled</Status>{rule_extra}\
         {delete_markers}\
         <Destination><Bucket>arn:aws:s3:::{destination}</Bucket>{extra}</Destination></Rule>\
         </ReplicationConfiguration>"
    )
}

/// The same payload with a destination carrying nothing beyond its bucket.
fn replication_payload(destination: &str) -> String {
    replication_payload_with(destination, "", "")
}

/// The same payload with `bucket` spelled into `<Bucket>` EXACTLY as the row names it, rather
/// than as the name of a bucket of this store — which is what a row about the value of that
/// member needs.
fn replication_payload_naming(bucket: &str) -> String {
    format!(
        "<ReplicationConfiguration xmlns=\"{XMLNS}\"><Role>{ROLE_ARN}</Role>\
         <Rule><Priority>1</Priority><Filter></Filter><Status>Enabled</Status>\
         <DeleteMarkerReplication><Status>Disabled</Status></DeleteMarkerReplication>\
         <Destination><Bucket>{bucket}</Bucket></Destination></Rule>\
         </ReplicationConfiguration>"
    )
}

/// Put `payload` as `bucket`'s replication configuration.
async fn put_replication(
    router: &MultiServiceRouter,
    bucket: &str,
    payload: &str,
) -> Answer {
    send(router, "PUT", &format!("/{bucket}?replication"), &[], payload).await
}

/// Read `bucket`'s replication configuration back.
async fn get_replication(router: &MultiServiceRouter, bucket: &str) -> Answer {
    send(router, "GET", &format!("/{bucket}?replication"), &[], "").await
}

/// RULE 1: `PutBucketReplication` stores no rule whose DESTINATION could never receive a
/// replica, and the refusal states the requirement the destination broke.
///
/// The rows span what the rule generalises over: a destination nothing holds, one that is there
/// with versioning never configured, one whose versioning was SUSPENDED (which keeps no object
/// versions either), the source bucket itself, and the destination that satisfies both — which
/// is the row that shows the refusals are about the destination and not about the
/// configuration.
#[tokio::test]
async fn a_replication_destination_that_can_take_no_replica_is_refused() {
    let router = router();
    let source = "replication-destination-source";
    versioned_bucket(&router, source).await;

    // The destinations, each in the state its row is about.
    let unversioned = "replication-dest-unversioned";
    let created = create_bucket(&router, unversioned, None, None).await;
    assert_eq!(
        created.status, 200,
        "the unversioned destination must be created, got {} with body {:?}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    let suspended_destination = "replication-dest-suspended";
    let created = create_bucket(&router, suspended_destination, None, None).await;
    assert_eq!(
        created.status, 200,
        "the suspended destination must be created, got {} with body {:?}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    let suspended = format!(
        "<VersioningConfiguration xmlns=\"{XMLNS}\">\
         <Status>Suspended</Status></VersioningConfiguration>"
    );
    let answered = send(
        &router,
        "PUT",
        &format!("/{suspended_destination}?versioning"),
        &[],
        &suspended,
    )
    .await;
    assert_eq!(
        answered.status, 200,
        "the suspended destination must take its versioning status, got {} with body {:?}",
        answered.status,
        String::from_utf8_lossy(&answered.body)
    );
    let ready = "replication-dest-ready";
    versioned_bucket(&router, ready).await;

    // (case, the destination the rule names, whether the configuration is stored)
    let rows: [(&str, &str, bool); 5] = [
        ("a destination nothing holds", "replication-dest-absent", false),
        (
            "a destination whose versioning was never configured",
            unversioned,
            false,
        ),
        (
            "a destination whose versioning is suspended",
            suspended_destination,
            false,
        ),
        ("a destination that is the source bucket", source, false),
        ("a destination that exists with versioning enabled", ready, true),
    ];

    for (case, destination, stored) in rows {
        let answered = put_replication(&router, source, &replication_payload(destination)).await;
        if !stored {
            assert_eq!(
                (answered.status, answered.error_code().as_str()),
                (BAD_REQUEST, INVALID_REQUEST),
                "case {case:?}: a rule that could never replicate must be refused, expected \
                 {BAD_REQUEST} {INVALID_REQUEST:?}, got {} {:?} with body {:?}",
                answered.status,
                answered.error_code(),
                String::from_utf8_lossy(&answered.body)
            );
            assert!(
                answered.error_message().contains("Destination bucket must"),
                "case {case:?}: the refusal must state the requirement the destination broke, \
                 got {:?}",
                answered.error_message()
            );
            // Nothing was stored, so the read still reports no configuration at all.
            let read = get_replication(&router, source).await;
            assert_eq!(
                read.status, 404,
                "case {case:?}: a refused put records nothing, got {} with body {:?}",
                read.status,
                String::from_utf8_lossy(&read.body)
            );
            continue;
        }
        assert_eq!(
            answered.status, 200,
            "case {case:?}: a destination that can take a replica is accepted, got {} with body \
             {:?}",
            answered.status,
            String::from_utf8_lossy(&answered.body)
        );
        // Round trip: the configuration the put named is the one the bucket holds.
        let read = get_replication(&router, source).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the stored configuration must read back, got {} with body {:?}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        let body = String::from_utf8_lossy(&read.body).into_owned();
        assert!(
            body.contains(&format!("arn:aws:s3:::{destination}")),
            "case {case:?}: the read must report the destination the put named, got {body:?}"
        );
    }
}

/// RULE 2, the other half of the destination's validation: a `Destination` whose MEMBERS do not
/// describe a destination S3 can write is refused HTTP 400 with what the container broke, and
/// nothing is stored — the pairing requirements under the code of the class each belongs to
/// (`InvalidRequest` for a configuration S3 cannot carry out, `InvalidArgument` for a member
/// carrying a value it may not carry there, such as an `EventThreshold` with no enabled
/// `ReplicationTime` to be measured against), and a storage class outside the ones a replica is
/// stored in under `MalformedXML`, the published schema enumerating those classes.
///
/// The rows span what the rule generalises over: each documented pairing a container can state
/// one half of (`ReplicationTime` without the `Metrics` that measure it, an `EventThreshold`
/// without the control it is measured against — both with no control at all and with one that is
/// `Disabled`, the two ways a destination states no enabled control — an
/// `AccessControlTranslation` without the `Account` whose the replicas become, a rule that OPTS
/// IN to the objects stored under SSE-KMS without the `EncryptionConfiguration` naming the key
/// its replicas are sealed under), storage classes outside and inside the set a replica may be
/// stored in, and — the rows that show what each requirement really pairs — a destination naming
/// both containers together and one enabling the metrics alone, both of which are stored.
#[tokio::test]
async fn a_replication_destination_whose_members_do_not_pair_is_refused() {
    let router = router();
    let source = "replication-members-source";
    let destination = "replication-members-destination";
    for name in [source, destination] {
        versioned_bucket(&router, name).await;
    }
    let both_halves = format!("{REPLICATION_TIME}{METRICS}");
    // A class a replica MAY be stored in, named beside both halves of the time control so the
    // row that is stored reports the members the put named.
    let replica_class = format!("{both_halves}<StorageClass>GLACIER_IR</StorageClass>");
    // The threshold beside a control that is DISABLED: the other way a destination states one
    // with no enabled control to measure it against.
    let threshold_beside_a_disabled_control = format!("{REPLICATION_TIME_DISABLED}{METRICS}");

    // (case, the elements the Destination carries beyond its bucket, the elements the rule
    // carries, the code and sentence the refusal states — both empty for a row that is stored)
    let rows: [(&str, &str, &str, &str, &str); 11] = [
        (
            "ReplicationTime with no Metrics beside it",
            REPLICATION_TIME,
            "",
            INVALID_REQUEST,
            "Replication destination must contain both ReplicationTime and Metrics or neither.",
        ),
        (
            "an event threshold with no ReplicationTime beside it",
            METRICS,
            "",
            INVALID_ARGUMENT,
            EVENT_THRESHOLD_WITHOUT_REPLICATION_TIME,
        ),
        (
            "an event threshold beside a ReplicationTime that is Disabled",
            threshold_beside_a_disabled_control.as_str(),
            "",
            INVALID_ARGUMENT,
            EVENT_THRESHOLD_WITHOUT_REPLICATION_TIME,
        ),
        (
            "AccessControlTranslation with no Account beside it",
            "<AccessControlTranslation><Owner>Destination</Owner></AccessControlTranslation>",
            "",
            INVALID_REQUEST,
            "Account must be specified if the Owner in AccessControlTranslation has a value",
        ),
        (
            "an opt-in to the SSE-KMS objects with no replica key beside it",
            "",
            "<SourceSelectionCriteria><SseKmsEncryptedObjects><Status>Enabled</Status>\
             </SseKmsEncryptedObjects></SourceSelectionCriteria>",
            INVALID_REQUEST,
            "ReplicaKmsKeyID or UseSourceMultiRegionKey must be specified in \
             EncryptionConfiguration when SseKmsEncryptedObjects is enabled.",
        ),
        (
            "the file-system class the member names outright",
            "<StorageClass>FSX_OPENZFS</StorageClass>",
            "",
            MALFORMED_XML,
            MALFORMED_XML_MESSAGE,
        ),
        (
            "the class of another storage system",
            "<StorageClass>SNOW</StorageClass>",
            "",
            MALFORMED_XML,
            MALFORMED_XML_MESSAGE,
        ),
        (
            "the class of a directory bucket",
            "<StorageClass>EXPRESS_ONEZONE</StorageClass>",
            "",
            MALFORMED_XML,
            MALFORMED_XML_MESSAGE,
        ),
        (
            "both halves of the time control",
            both_halves.as_str(),
            "",
            "",
            "",
        ),
        (
            "the metrics alone, with no threshold and no time control",
            METRICS_WITHOUT_THRESHOLD,
            "",
            "",
            "",
        ),
        (
            "a class a replica may be stored in",
            replica_class.as_str(),
            "",
            "",
            "",
        ),
    ];

    let mut stored_configuration = false;
    for (case, extra, rule_extra, code, refusal) in rows {
        let answered = put_replication(
            &router,
            source,
            &replication_payload_with(destination, extra, rule_extra),
        )
        .await;
        if !refusal.is_empty() {
            assert_eq!(
                (answered.status, answered.error_code().as_str()),
                (BAD_REQUEST, code),
                "case {case:?}: expected {BAD_REQUEST} {code:?}, got {} {:?} with \
                 body {:?}",
                answered.status,
                answered.error_code(),
                String::from_utf8_lossy(&answered.body)
            );
            assert_eq!(
                answered.error_message(),
                refusal,
                "case {case:?}: expected the sentence {refusal:?}, got {:?}",
                answered.error_message()
            );
            // A refused put records NOTHING: the bucket still reports whatever it held before
            // this row — no configuration at all until a row of this table is stored, which the
            // subresource reports as the not-found of that subresource.
            let read = get_replication(&router, source).await;
            let expected_status = match stored_configuration {
                true => 200,
                false => 404,
            };
            assert_eq!(
                read.status,
                expected_status,
                "case {case:?}: a refused put must leave the stored configuration alone, \
                 expected HTTP {expected_status} from the read, got {} with body {:?}",
                read.status,
                String::from_utf8_lossy(&read.body)
            );
            if !stored_configuration {
                assert_eq!(
                    read.error_code(),
                    "ReplicationConfigurationNotFoundError",
                    "case {case:?}: the read of a bucket carrying no configuration names that \
                     subresource, got {:?} with body {:?}",
                    read.error_code(),
                    String::from_utf8_lossy(&read.body)
                );
            }
            continue;
        }
        assert_eq!(
            answered.status, 200,
            "case {case:?}: a destination whose members pair is accepted, got {} with body {:?}",
            answered.status,
            String::from_utf8_lossy(&answered.body)
        );
        stored_configuration = true;
        // Round trip: the configuration the put named is the one the bucket holds.
        let read = get_replication(&router, source).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the stored configuration must read back, got {} with body {:?}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        let body = String::from_utf8_lossy(&read.body).into_owned();
        assert!(
            body.contains("<Metrics>"),
            "case {case:?}: the read must report the members the put named, got {body:?}"
        );
    }
}

/// RULE 3: a `Destination$Bucket` S3 cannot READ as a bucket ARN is refused `InvalidArgument`
/// (HTTP 400) with the sentence stating that parse — "the Amazon Resource Name (ARN) of the
/// bucket where you want Amazon S3 to store the results" (`Destination$Bucket`) is the whole
/// form that member takes, so a value outside it names no destination at all and nothing is
/// stored.
///
/// The rows span what the rule generalises over — every FIELD of the bucket-ARN form a value can
/// break: no ARN at all (the bare name of a bucket this store really holds, so the refusal is
/// about the FORM and not about the bucket), an ARN whose resource part names no bucket, an ARN
/// of another vendor, one qualified by a Region, one qualified by an account, and an access
/// point's ARN, which names a resource of S3 that is not a bucket — beside the one value the
/// form admits, which is stored.
#[tokio::test]
async fn a_destination_that_is_not_a_bucket_arn_is_refused_for_the_parse() {
    let router = router();
    let source = "replication-destination-arn-source";
    let destination = "replication-destination-arn-target";
    for name in [source, destination] {
        versioned_bucket(&router, name).await;
    }
    let account = "000000000000";
    let access_point = format!("arn:aws:s3:us-east-1:{account}:accesspoint/reports");
    let account_qualified = format!("arn:aws:s3::{account}:{destination}");
    let valid = format!("arn:aws:s3:::{destination}");

    // (case, the value `<Bucket>` carries, whether the configuration is stored)
    let rows: [(&str, &str, bool); 7] = [
        ("the bare name of a bucket that is really there", destination, false),
        ("an ARN whose resource part names no bucket", "arn:aws:s3:::", false),
        (
            "an ARN of another vendor",
            "arn:aws:sqs:us-east-1:000000000000:reports",
            false,
        ),
        (
            "a bucket ARN qualified by a Region",
            "arn:aws:s3:us-east-1::replication-destination-arn-target",
            false,
        ),
        (
            "a bucket ARN qualified by an account",
            account_qualified.as_str(),
            false,
        ),
        ("the ARN of an access point", access_point.as_str(), false),
        ("the ARN of the destination bucket", valid.as_str(), true),
    ];

    for (case, bucket, stored) in rows {
        let answered = put_replication(&router, source, &replication_payload_naming(bucket)).await;
        if !stored {
            assert_eq!(
                (answered.status, answered.error_code().as_str()),
                (BAD_REQUEST, INVALID_ARGUMENT),
                "case {case:?}: expected {BAD_REQUEST} {INVALID_ARGUMENT:?}, got {} {:?} with \
                 body {:?}",
                answered.status,
                answered.error_code(),
                String::from_utf8_lossy(&answered.body)
            );
            assert_eq!(
                answered.error_message(),
                DESTINATION_BUCKET_ARN_UNPARSEABLE,
                "case {case:?}: expected the sentence {DESTINATION_BUCKET_ARN_UNPARSEABLE:?}, \
                 got {:?}",
                answered.error_message()
            );
            // Nothing was stored, so the read still reports no configuration at all.
            let read = get_replication(&router, source).await;
            assert_eq!(
                read.status, 404,
                "case {case:?}: a refused put records nothing, got {} with body {:?}",
                read.status,
                String::from_utf8_lossy(&read.body)
            );
            continue;
        }
        assert_eq!(
            answered.status, 200,
            "case {case:?}: the one form the member takes is accepted, got {} with body {:?}",
            answered.status,
            String::from_utf8_lossy(&answered.body)
        );
        let read = get_replication(&router, source).await;
        let body = String::from_utf8_lossy(&read.body).into_owned();
        assert!(
            body.contains(&format!("arn:aws:s3:::{destination}")),
            "case {case:?}: the read must report the destination the put named, got {body:?}"
        );
    }
}
