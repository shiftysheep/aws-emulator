// SPDX-License-Identifier: CC0-1.0

//! The FORM a metadata table's encryption key is named in.
//!
//! The rule under test: **an S3 Metadata table encrypted with KMS names its key by the ARN of a
//! KMS KEY, and a value that is not one is refused before the configuration is recorded.** "If
//! server-side encryption with Key Management Service (KMS) keys (SSE-KMS) is specified, you
//! must also specify the KMS key Amazon Resource Name (ARN). You must specify a
//! customer-managed KMS key that's located in the same Region as the general purpose bucket"
//! (`MetadataTableEncryptionConfiguration$KmsKeyArn`) — so a bare key id, an alias, the ARN of
//! an alias, the ARN of another service's resource and an ARN missing a field each name no key
//! this configuration could encrypt a table with. S3 answers that with the class a request it
//! cannot carry out as given earns, `InvalidRequest` (HTTP 400), under the sentence that asks
//! for the FORMAT to be checked — fixed text with nothing of the request in it — and the
//! configuration is not created.
//!
//! The rule belongs to the MEMBER rather than to one call, so every table that carries the
//! container is judged by it alike: the create that settles a configuration names all three
//! tables, and the rows below drive two of them.
//!
//! The rows span the forms a caller writes a key reference in — the three
//! `ApplyServerSideEncryptionByDefault$KMSMasterKeyID` documents ("you can specify the key ID,
//! key alias, or the Amazon Resource Name (ARN) of the KMS key"), the ARN of an alias, an ARN of
//! another service, an ARN with a field missing, and text that is no ARN at all — and the
//! accepted rows span the key ARNs of other Regions, other accounts and other partitions, since
//! what is judged here is the FORM.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour and what a later read of the configuration reports.

use service_com_amazonaws_s3_amazons3::state::INVALID_REQUEST_CODE;
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{create_bucket, router, send, Answer};
use super::object_and_tagging_roundtrip::text;

/// The sentence S3 publishes for a key reference that is not a KMS key ARN: fixed text asking
/// for the format to be checked, echoing nothing the request sent.
const MALFORMED_KEY_ARN: &str =
    "The specified KMS key ARN isn't valid. Double-check the format of your KMS key ARN, and \
     then try again.";

/// The `TableSseAlgorithm` value that encrypts a metadata table with a KMS key.
const SSE_KMS: &str = "aws:kms";

/// A `MetadataConfiguration` whose journal table is encrypted with `algorithm` and, where one is
/// given, the key reference `key`.
fn configuration(algorithm: &str, key: Option<&str>) -> String {
    format!(
        "<MetadataConfiguration><JournalTableConfiguration><RecordExpiration>\
         <Expiration>DISABLED</Expiration></RecordExpiration>{}\
         </JournalTableConfiguration></MetadataConfiguration>",
        encryption(algorithm, key)
    )
}

/// The same configuration with the encryption named on the INVENTORY table instead, so the rule
/// is driven on a second table that carries the very same container.
fn inventory_table_configuration(algorithm: &str, key: Option<&str>) -> String {
    format!(
        "<MetadataConfiguration><JournalTableConfiguration><RecordExpiration>\
         <Expiration>DISABLED</Expiration></RecordExpiration></JournalTableConfiguration>\
         <InventoryTableConfiguration><ConfigurationState>ENABLED</ConfigurationState>{}\
         </InventoryTableConfiguration></MetadataConfiguration>",
        encryption(algorithm, key)
    )
}

/// The `EncryptionConfiguration` element a table carries: the algorithm, and the key reference
/// where one is given.
fn encryption(algorithm: &str, key: Option<&str>) -> String {
    let key = key
        .map(|key| format!("<KmsKeyArn>{key}</KmsKeyArn>"))
        .unwrap_or_default();
    format!(
        "<EncryptionConfiguration><SseAlgorithm>{algorithm}</SseAlgorithm>{key}\
         </EncryptionConfiguration>"
    )
}

/// `POST /<bucket>?metadataConfiguration` — `CreateBucketMetadataConfiguration`.
async fn create_configuration(
    router: &MultiServiceRouter,
    bucket: &str,
    document: &str,
) -> Answer {
    send(
        router,
        "POST",
        &format!("/{bucket}?metadataConfiguration"),
        &[],
        document,
    )
    .await
}

/// `GET /<bucket>?metadataConfiguration` — what the bucket carries.
async fn read_configuration(router: &MultiServiceRouter, bucket: &str) -> Answer {
    send(
        router,
        "GET",
        &format!("/{bucket}?metadataConfiguration"),
        &[],
        "",
    )
    .await
}

/// The key references that are NOT the ARN of a KMS key, one row per form.
fn refused_key_references() -> Vec<(&'static str, &'static str)> {
    vec![
        (
            "a bare key id",
            "1234abcd-12ab-34cd-56ef-1234567890ab",
        ),
        ("a key alias", "alias/metadata"),
        (
            "the ARN of an alias rather than of a key",
            "arn:aws:kms:us-east-1:111122223333:alias/metadata",
        ),
        (
            "the ARN of another service's resource",
            "arn:aws:s3:::metadata-reports",
        ),
        (
            "a key ARN naming no Region",
            "arn:aws:kms::111122223333:key/1234abcd-12ab-34cd-56ef-1234567890ab",
        ),
        (
            "a key ARN naming no account",
            "arn:aws:kms:us-east-1::key/1234abcd-12ab-34cd-56ef-1234567890ab",
        ),
        (
            "a key ARN whose resource part names no key",
            "arn:aws:kms:us-east-1:111122223333:key/",
        ),
        (
            "text that is no ARN at all",
            "the-compliance-key",
        ),
        ("an empty reference", ""),
    ]
}

/// The key references that ARE the ARN of a KMS key, whatever Region, account or partition they
/// name.
fn admitted_key_references() -> Vec<(&'static str, &'static str)> {
    vec![
        (
            "a key ARN in this Region",
            "arn:aws:kms:us-east-1:111122223333:key/1234abcd-12ab-34cd-56ef-1234567890ab",
        ),
        (
            "a key ARN in another Region",
            "arn:aws:kms:eu-west-2:111122223333:key/0f0e0d0c-0b0a-0908-0706-050403020100",
        ),
        (
            "a key ARN in another account",
            "arn:aws:kms:us-east-1:444455556666:key/1234abcd-12ab-34cd-56ef-1234567890ab",
        ),
        (
            "a key ARN in another partition",
            "arn:aws-us-gov:kms:us-gov-west-1:111122223333:key/1234abcd-12ab-34cd-56ef-1234567890ab",
        ),
    ]
}

/// RULE: a create whose table names a key reference that is not a KMS key ARN is refused with
/// the published sentence, and the bucket is left carrying no configuration at all.
#[tokio::test]
async fn a_create_naming_a_key_reference_that_is_no_key_arn_is_refused() {
    let router = router();

    for (index, (case, key)) in refused_key_references().into_iter().enumerate() {
        let bucket = format!("metadata-key-form-{index}");
        let created = create_bucket(&router, &bucket, None, None).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the bucket must exist first, got {} with body {:?}",
            created.status,
            text(&created)
        );

        let answer = create_configuration(&router, &bucket, &configuration(SSE_KMS, Some(key))).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400 for a key reference that is no key ARN, got {} \
             with body {:?}",
            answer.status,
            text(&answer)
        );
        assert_eq!(
            answer.error_code(),
            INVALID_REQUEST_CODE,
            "case {case:?}: expected the class a request S3 cannot carry out earns, got {:?}",
            answer.error_code()
        );
        assert_eq!(
            answer.error_message(),
            MALFORMED_KEY_ARN,
            "case {case:?}: expected the published sentence, got {:?}",
            answer.error_message()
        );

        // Nothing was recorded: the bucket still carries no metadata configuration, which its
        // own read answers rather than reporting one.
        let read = read_configuration(&router, &bucket).await;
        assert!(
            read.status >= 400,
            "case {case:?}: a refused create must leave the bucket with no configuration, got \
             HTTP {} with body {:?}",
            read.status,
            text(&read)
        );
    }
}

/// RULE: a create whose table names a KMS key ARN is carried out, whatever Region, account or
/// partition that ARN names, and the bucket then carries a configuration a read reports.
#[tokio::test]
async fn a_create_naming_a_key_arn_is_served() {
    let router = router();

    for (index, (case, key)) in admitted_key_references().into_iter().enumerate() {
        let bucket = format!("metadata-key-arn-{index}");
        let created = create_bucket(&router, &bucket, None, None).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the bucket must exist first, got {} with body {:?}",
            created.status,
            text(&created)
        );

        let answer =
            create_configuration(&router, &bucket, &configuration(SSE_KMS, Some(key))).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected the create to be served, got {} with body {:?}",
            answer.status,
            text(&answer)
        );

        let read = read_configuration(&router, &bucket).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the bucket must carry the configuration the create settled, got \
             HTTP {} with body {:?}",
            read.status,
            text(&read)
        );
    }
}

/// RULE: the form rule is the MEMBER's, so the same refusal answers a key reference named on
/// another table of the configuration — here the inventory table, which carries the very same
/// container — and nothing is recorded for it either.
#[tokio::test]
async fn the_key_form_rule_holds_on_every_table_that_carries_the_container() {
    let router = router();

    for (index, (case, key)) in refused_key_references().into_iter().enumerate() {
        let bucket = format!("metadata-key-form-inventory-{index}");
        let created = create_bucket(&router, &bucket, None, None).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the bucket must exist first, got {} with body {:?}",
            created.status,
            text(&created)
        );

        let answer = create_configuration(
            &router,
            &bucket,
            &inventory_table_configuration(SSE_KMS, Some(key)),
        )
        .await;
        assert_eq!(
            (answer.status, answer.error_message()),
            (400, MALFORMED_KEY_ARN.to_string()),
            "case {case:?}: the inventory table's key reference must be judged by the same \
             rule, got {:?} with body {:?}",
            (answer.status, answer.error_message()),
            text(&answer)
        );
        let read = read_configuration(&router, &bucket).await;
        assert!(
            read.status >= 400,
            "case {case:?}: a refused create must leave the bucket with no configuration, got \
             HTTP {} with body {:?}",
            read.status,
            text(&read)
        );
    }
}
