// SPDX-License-Identifier: CC0-1.0

//! What `CreateSecurityConfiguration` judges in the AUTHENTICATION half of a
//! `SecurityConfiguration` document — the Kerberos provider, the properties a cross-realm
//! trust needs and the band its ticket lifetime sits in — plus the one at-rest pairing
//! Amazon EMR supports only under KMS, end to end over the wire.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.CreateSecurityConfiguration` and an `awsJson1_1` body —
//! through the router's `dispatch`, using the harness `tests/all/job_flow_lifecycle.rs`
//! owns, so these are the same bytes an SDK client sends. Nothing reaches into the
//! service's state struct: what was stored, or not stored, is read back through
//! `DescribeSecurityConfiguration`.
//!
//! THE RULE: the document is judged against Amazon EMR's schema for it BEFORE anything is
//! stored — a field whose value is outside the set that field defines, an object leaving out
//! a property its kind requires, a number outside the band its field publishes and a flag
//! switched on beside a value that cannot serve it are each refused with
//! `InvalidRequestException` (HTTP 400) under the one document-level prefix, and a refused
//! create stores nothing, so the name it used is still free.

use serde_json::{json, Value};

use crate::job_flow_lifecycle::{assert_refused, Emr};
use crate::refusal_messages::message;

/// The modelled client-input error this operation declares
/// (`smithy_query(query="operation", operation="CreateSecurityConfiguration")`:
/// `InvalidRequestException`, HTTP 400).
const REFUSED_CODE: &str = "InvalidRequestException";

/// The prefix Amazon EMR states every document-level rejection of a security configuration
/// with.
const PREFIX: &str = "Invalid security configuration; ";

/// Every value `AuthenticationConfiguration.KerberosConfiguration.Provider` defines, in the
/// order the document's own reference lists them. (Amazon EMR Management Guide, the security
/// configuration JSON reference / "Use Kerberos authentication" — the same catalog the
/// handler enforces.)
const KERBEROS_PROVIDERS: [&str; 2] = ["ClusterDedicatedKdc", "ExternalKdc"];

/// Every property a `CrossRealmTrustConfiguration` has to name, sorted — the order a refusal
/// lists the ones a document left out (same reference).
const CROSS_REALM_TRUST_MEMBERS: [&str; 4] = ["AdminServer", "Domain", "KdcServer", "Realm"];

/// The shortest ticket lifetime a cluster-dedicated KDC may be configured with, which the
/// refusal of a shorter one publishes as the field's minimum.
const MIN_TICKET_LIFETIME_IN_HOURS: i64 = 1;

/// A KMS key the rows that need one name.
const KMS_KEY: &str = "arn:aws:kms:us-east-1:123456789012:key/1a1b-2c2d";

/// The clause Amazon EMR states a value outside the set a document field defines with.
fn not_allowed(actual: &str, allowed: &[&str]) -> String {
    format!(
        "instance value ({actual}) is not allowed; allowed values: [{}].",
        allowed.join(", ")
    )
}

/// The clause Amazon EMR states an object leaving out properties its kind requires with.
fn missing_properties(missing: &[&str]) -> String {
    format!(
        "object has missing required properties: [{}].",
        missing.join(", ")
    )
}

/// The clause Amazon EMR states a number below the minimum its field publishes with.
fn below_minimum(actual: i64, minimum: i64) -> String {
    format!("instance value ({actual}) is not allowed; minimum allowed value is: {minimum}.")
}

/// A document whose authentication section carries `kerberos` as its Kerberos
/// configuration.
fn kerberos_document(kerberos: Value) -> String {
    json!({ "AuthenticationConfiguration": { "KerberosConfiguration": kerberos } }).to_string()
}

/// A document whose Kerberos configuration runs a cluster-dedicated KDC configured by
/// `dedicated`.
fn cluster_dedicated_kdc(dedicated: Value) -> String {
    kerberos_document(json!({
        "Provider": "ClusterDedicatedKdc",
        "ClusterDedicatedKdcConfiguration": dedicated,
    }))
}

/// A document carrying `local` as its local-disk encryption configuration, with at-rest
/// encryption switched on.
fn local_disk_document(local: Value) -> String {
    json!({
        "EncryptionConfiguration": {
            "EnableAtRestEncryption": true,
            "AtRestEncryptionConfiguration": { "LocalDiskEncryptionConfiguration": local },
        }
    })
    .to_string()
}

/// A document naming `provider` as its Kerberos provider, carrying the section that provider
/// configures, so every accepted row is a document a cluster could actually be launched
/// against.
fn document_for_provider(provider: &str) -> String {
    match provider {
        "ClusterDedicatedKdc" => cluster_dedicated_kdc(json!({ "TicketLifetimeInHours": 24 })),
        _ => kerberos_document(json!({
            "Provider": provider,
            "ExternalKdcConfiguration": { "KdcServer": "kdc.example.com" },
        })),
    }
}

/// `document` is refused with EMR's document-level sentence for `clause`, and stores
/// nothing: `DescribeSecurityConfiguration` on the name it used still reports no
/// configuration under it.
async fn assert_refused_and_stored_nothing(emr: &Emr, case: &str, name: &str, document: &str, clause: &str) {
    let (status, payload) = emr
        .call(
            "CreateSecurityConfiguration",
            json!({ "Name": name, "SecurityConfiguration": document }),
        )
        .await;
    assert_refused(case, status, &payload, REFUSED_CODE);
    let said = message(case, &payload);
    let expected = format!("{PREFIX}{clause}");
    assert_eq!(
        said, expected,
        "case {case:?}: expected {expected:?}, got {said:?}"
    );

    let (status, payload) = emr
        .call("DescribeSecurityConfiguration", json!({ "Name": name }))
        .await;
    assert_refused(
        &format!("{case} (nothing persisted)"),
        status,
        &payload,
        REFUSED_CODE,
    );
    let said = message(case, &payload);
    let expected = format!("Security configuration with name \"{name}\" does not exist.");
    assert_eq!(
        said, expected,
        "case {case:?}: a refused create leaves the name free, expected {expected:?}, got \
         {said:?}"
    );
}

/// `document` is stored under `name` and reads back verbatim.
async fn assert_stored(emr: &Emr, case: &str, name: &str, document: &str) {
    let (status, payload) = emr
        .call(
            "CreateSecurityConfiguration",
            json!({ "Name": name, "SecurityConfiguration": document }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with {payload}"
    );
    let described = emr
        .ok("DescribeSecurityConfiguration", json!({ "Name": name }))
        .await;
    assert_eq!(
        described["SecurityConfiguration"].as_str(),
        Some(document),
        "case {case:?}: expected the stored document back verbatim, got {described}"
    );
}

/// THE RULE on the Kerberos provider: every value the catalog defines is stored, every value
/// outside it is refused by the judgement's own sentence, and the refused create leaves the
/// name free for the corrected document.
#[tokio::test]
async fn the_kerberos_provider_is_one_the_catalog_defines() {
    let emr = Emr::new();

    for provider in KERBEROS_PROVIDERS {
        assert_stored(
            &emr,
            &format!("the provider {provider:?}"),
            &format!("kerberos-{provider}"),
            &document_for_provider(provider),
        )
        .await;
    }

    // A value outside the set, and values the catalog DOES define written in another case —
    // an enum-style catalog is case-sensitive, so those are outside it too.
    for rejected in [
        "ActiveDirectoryKdc",
        "clusterdedicatedkdc",
        "EXTERNALKDC",
        "Kerberos",
    ] {
        let name = format!("kerberos-bad-{rejected}");
        assert_refused_and_stored_nothing(
            &emr,
            &format!("the provider {rejected:?}"),
            &name,
            &kerberos_document(json!({
                "Provider": rejected,
                "ClusterDedicatedKdcConfiguration": { "TicketLifetimeInHours": 12 },
            })),
            &not_allowed(rejected, &KERBEROS_PROVIDERS),
        )
        .await;

        // The refused create consumed nothing, so the corrected document stores under the
        // very name the refusal used.
        assert_stored(
            &emr,
            &format!("the corrected document under the name {rejected:?} was refused on"),
            &name,
            &document_for_provider("ClusterDedicatedKdc"),
        )
        .await;
    }

    // The provider is what the whole section hangs on, so a Kerberos configuration naming
    // none is refused as the schema states a missing property.
    assert_refused_and_stored_nothing(
        &emr,
        "a Kerberos configuration with no Provider",
        "kerberos-no-provider",
        &kerberos_document(json!({ "ClusterDedicatedKdcConfiguration": { "TicketLifetimeInHours": 12 } })),
        &missing_properties(&["Provider"]),
    )
    .await;
}

/// THE RULE on a cross-realm trust: it names every property such a trust needs, and a
/// document leaving any out is refused by a sentence listing exactly those, sorted.
#[tokio::test]
async fn a_cross_realm_trust_names_every_property_that_trust_needs() {
    let emr = Emr::new();
    let complete = json!({
        "Realm": "AD.EXAMPLE.COM",
        "Domain": "ad.example.com",
        "AdminServer": "ad.example.com",
        "KdcServer": "ad.example.com",
    });

    // (case, the trust as submitted, the properties the refusal must list)
    let rows: [(&str, Value, Vec<&str>); 6] = [
        (
            "a trust naming only the realm",
            json!({ "Realm": "AD.EXAMPLE.COM" }),
            vec!["AdminServer", "Domain", "KdcServer"],
        ),
        (
            "a trust naming nothing at all",
            json!({}),
            CROSS_REALM_TRUST_MEMBERS.to_vec(),
        ),
        (
            "a trust naming the realm and its domain",
            json!({ "Realm": "AD.EXAMPLE.COM", "Domain": "ad.example.com" }),
            vec!["AdminServer", "KdcServer"],
        ),
        (
            "a trust missing only the KDC server",
            json!({
                "Realm": "AD.EXAMPLE.COM",
                "Domain": "ad.example.com",
                "AdminServer": "ad.example.com",
            }),
            vec!["KdcServer"],
        ),
        (
            "a trust missing only the admin server",
            json!({
                "Realm": "AD.EXAMPLE.COM",
                "Domain": "ad.example.com",
                "KdcServer": "ad.example.com",
            }),
            vec!["AdminServer"],
        ),
        (
            // A property naming the empty string names no server, so it is as unsupplied as
            // one the document leaves out.
            "a trust whose admin server is the empty string",
            json!({
                "Realm": "AD.EXAMPLE.COM",
                "Domain": "ad.example.com",
                "AdminServer": "",
                "KdcServer": "ad.example.com",
            }),
            vec!["AdminServer"],
        ),
    ];

    for (index, (case, trust, missing)) in rows.into_iter().enumerate() {
        assert_refused_and_stored_nothing(
            &emr,
            case,
            &format!("trust-{index}"),
            &cluster_dedicated_kdc(json!({
                "TicketLifetimeInHours": 24,
                "CrossRealmTrustConfiguration": trust,
            })),
            &missing_properties(&missing),
        )
        .await;
    }

    assert_stored(
        &emr,
        "a trust naming every property it needs",
        "trust-complete",
        &cluster_dedicated_kdc(json!({
            "TicketLifetimeInHours": 24,
            "CrossRealmTrustConfiguration": complete,
        })),
    )
    .await;
}

/// THE RULE on the ticket lifetime: a value below the minimum the field publishes is refused
/// with that minimum stated, and the minimum itself is accepted.
#[tokio::test]
async fn the_ticket_lifetime_is_at_least_the_published_minimum() {
    let emr = Emr::new();

    // The bound itself and values above it, including one far above, are stored.
    for lifetime in [MIN_TICKET_LIFETIME_IN_HOURS, 2, 24, 8_760] {
        assert_stored(
            &emr,
            &format!("a ticket lifetime of {lifetime} hours"),
            &format!("ticket-{lifetime}"),
            &cluster_dedicated_kdc(json!({ "TicketLifetimeInHours": lifetime })),
        )
        .await;
    }

    // One step below the bound, and further below it.
    for lifetime in [MIN_TICKET_LIFETIME_IN_HOURS - 1, -1, -24] {
        assert_refused_and_stored_nothing(
            &emr,
            &format!("a ticket lifetime of {lifetime} hours"),
            &format!("ticket-bad-{}", lifetime.abs()),
            &cluster_dedicated_kdc(json!({ "TicketLifetimeInHours": lifetime })),
            &below_minimum(lifetime, MIN_TICKET_LIFETIME_IN_HOURS),
        )
        .await;
    }
}

/// THE RULE on EBS encryption: the volumes it encrypts are encrypted by KMS, so switching it
/// on under any other local-disk key provider is a document EMR will not store — while the
/// same document under the KMS provider is stored and reads back.
#[tokio::test]
async fn ebs_encryption_is_configured_only_under_the_kms_key_provider() {
    let emr = Emr::new();
    let clause = "EncryptionKeyProviderType is required to be set to AWS KMS when \
                  EnableEbsEncryption is enabled.";

    assert_refused_and_stored_nothing(
        &emr,
        "EBS encryption under a custom key provider",
        "ebs-custom",
        &local_disk_document(json!({
            "EncryptionKeyProviderType": "Custom",
            "EncryptionKeyProviderClass": "com.example.MyKeyProvider",
            "S3Object": "s3://my-bucket/my-key-provider.jar",
            "EnableEbsEncryption": true,
        })),
        clause,
    )
    .await;

    // (case, the local-disk configuration, the name it is stored under)
    let stored: [(&str, Value, &str); 4] = [
        (
            "EBS encryption under the KMS key provider",
            json!({
                "EncryptionKeyProviderType": "AwsKms",
                "AwsKmsKey": KMS_KEY,
                "EnableEbsEncryption": true,
            }),
            "ebs-kms",
        ),
        (
            "a custom key provider with EBS encryption switched off",
            json!({
                "EncryptionKeyProviderType": "Custom",
                "EncryptionKeyProviderClass": "com.example.MyKeyProvider",
                "S3Object": "s3://my-bucket/my-key-provider.jar",
                "EnableEbsEncryption": false,
            }),
            "ebs-custom-off",
        ),
        (
            "a custom key provider that configures no EBS encryption at all",
            json!({
                "EncryptionKeyProviderType": "Custom",
                "EncryptionKeyProviderClass": "com.example.MyKeyProvider",
                "S3Object": "s3://my-bucket/my-key-provider.jar",
            }),
            "ebs-custom-absent",
        ),
        (
            "the KMS key provider with no EBS encryption configured",
            json!({ "EncryptionKeyProviderType": "AwsKms", "AwsKmsKey": KMS_KEY }),
            "ebs-kms-absent",
        ),
    ];

    for (case, local, name) in stored {
        assert_stored(&emr, case, name, &local_disk_document(local)).await;
    }
}
