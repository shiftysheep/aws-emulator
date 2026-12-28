// SPDX-License-Identifier: CC0-1.0

//! The SERVER-APPLIED DEFAULT of `Environment$kmsKeyId`.
//!
//! The rule under test: an optional member whose own documentation names the value the
//! SERVICE applies when the request names none is reported with that value on every
//! projection of the resource, never as absent — so a `CreateEnvironment` request that
//! names no KMS key leaves the environment's VCF credential secrets encrypted under the
//! Amazon Web Services Secrets Manager managed key ("By default, Amazon EVS use the Amazon
//! Web Services Secrets Manager managed key `aws/secretsmanager`. You can also specify a
//! customer managed key.", `Environment$kmsKeyId`), and every `Environment` projection of
//! that environment names it. A request that DOES name a key keeps naming exactly it, in
//! the form the caller wrote.
//!
//! "Names no key" is asked of the REQUEST, so the table carries each form a request can
//! take it in — no member at all, a member carrying no characters, a member carrying only
//! blanks — beside the forms that name a key: a key id, a key ARN, an alias of a customer
//! managed key, and the managed key itself named by either form of its alias, both of which
//! Secrets Manager answers for (`secrets::names_default_kms_key`).
//!
//! The managed key's name is read from the service that owns it
//! (`secrets::DEFAULT_KMS_KEY_ALIAS`, the alias Amazon Web Services Secrets Manager reports
//! its managed key under), so the expectation is that service's answer rather than a second
//! spelling of the same key written here.
//!
//! Each projection of the environment is asserted — the `Environment` of the create itself,
//! of `GetEnvironment` and of `DeleteEnvironment` — because the member a caller reads to
//! learn which key its credentials are sealed under has to answer the same whichever
//! operation reports it.

use serde_json::{json, Value};
use service_com_amazonaws_secretsmanager_secretsmanager::state as secrets;

use crate::create_environment_network_membership::{register_subnet, register_vpc};
use crate::environment_lifecycle::{call, emulator, error_type, settle, vlans_with_prefix};

/// The prefix length the VLAN blocks of these requests carry: the published minimum, so the
/// ten of them fit in the VPC with room to spare.
const VLAN_PREFIX_LEN: u8 = 28;

/// One row of the table.
struct Row {
    /// The case, named in every assertion.
    case: &'static str,
    /// The `kmsKeyId` member the request carries, or `None` for no member at all.
    named: Option<&'static str>,
    /// What every `Environment` projection of the created environment must report, or
    /// `None` for the managed key the service applies.
    expected: Option<&'static str>,
}

#[tokio::test]
async fn an_unspecified_kms_key_is_the_secrets_manager_managed_key() {
    let rows: &[Row] = &[
        Row {
            case: "no kmsKeyId member at all",
            named: None,
            expected: None,
        },
        Row {
            case: "the member carrying no characters names no key either",
            named: Some(""),
            expected: None,
        },
        Row {
            case: "the member carrying only blanks names no key either",
            named: Some("   "),
            expected: None,
        },
        Row {
            // A customer managed key named by its id keeps naming exactly that key.
            case: "a customer managed key id",
            named: Some("8f4c2b1e-5a3d-4f6b-9c7e-0a1b2c3d4e5f"),
            expected: Some("8f4c2b1e-5a3d-4f6b-9c7e-0a1b2c3d4e5f"),
        },
        Row {
            case: "a customer managed key named by its ARN",
            named: Some(
                "arn:aws:kms:us-west-2:123456789012:key/8f4c2b1e-5a3d-4f6b-9c7e-0a1b2c3d4e5f",
            ),
            expected: Some(
                "arn:aws:kms:us-west-2:123456789012:key/8f4c2b1e-5a3d-4f6b-9c7e-0a1b2c3d4e5f",
            ),
        },
        Row {
            case: "a customer managed key named by an alias of its own",
            named: Some("alias/evs-vcf-credentials"),
            expected: Some("alias/evs-vcf-credentials"),
        },
        Row {
            // The managed key named on purpose is a key the caller named: it is reported
            // in the form the caller wrote, both forms of that one alias naming it.
            case: "the managed key named by its alias",
            named: Some("alias/aws/secretsmanager"),
            expected: Some("alias/aws/secretsmanager"),
        },
        Row {
            case: "the managed key named by its alias, unprefixed",
            named: Some("aws/secretsmanager"),
            expected: Some("aws/secretsmanager"),
        },
    ];

    for row in rows {
        let case = row.case;
        let router = emulator();
        let vpc_id = register_vpc(&router.engine, "10.0.0.0/16", &[]);
        let service_access_subnet_id = register_subnet(&router.engine, &vpc_id, "10.0.240.0/24");

        let mut request = json!({
            "vpcId": vpc_id,
            "serviceAccessSubnetId": service_access_subnet_id,
            "vcfVersion": "VCF-5.2.1",
            "termsAccepted": true,
            "initialVlans": vlans_with_prefix(VLAN_PREFIX_LEN),
        });
        if let Some(named) = row.named {
            request["kmsKeyId"] = json!(named);
        }

        let expected: Value = match row.expected {
            Some(key) => json!(key),
            // The managed key as the service that owns it names it.
            None => json!(secrets::DEFAULT_KMS_KEY_ALIAS),
        };

        let (status, body) = call(&router, "CreateEnvironment", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} ({}) {body}",
            error_type(&body)
        );
        assert_eq!(
            body["environment"]["kmsKeyId"], expected,
            "case {case:?}: expected the created environment to report {expected}, got {}",
            body["environment"]["kmsKeyId"]
        );

        let id = body["environment"]["environmentId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no environmentId in {body}"))
            .to_string();
        let (status, got) = call(&router, "GetEnvironment", &json!({ "environmentId": id })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetEnvironment expected HTTP 200, got {status} {got}"
        );
        assert_eq!(
            got["environment"]["kmsKeyId"], expected,
            "case {case:?}: expected the read-back environment to report {expected}, got {}",
            got["environment"]["kmsKeyId"]
        );

        // The third projection of the same record: the `Environment` the delete answers
        // with, once the deployment the clock owes the new environment has been settled.
        settle(&router);
        let (status, deleted) =
            call(&router, "DeleteEnvironment", &json!({ "environmentId": id })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteEnvironment expected HTTP 200, got {status} {deleted}"
        );
        assert_eq!(
            deleted["environment"]["kmsKeyId"], expected,
            "case {case:?}: expected the deleted environment to report {expected}, got {}",
            deleted["environment"]["kmsKeyId"]
        );
    }
}

/// A request that names no key and one that names the managed key on purpose report the
/// SAME key — the managed one — so a caller cannot tell the two requests apart by the key
/// their credentials are sealed under, which is what the documented default means.
#[tokio::test]
async fn the_applied_default_is_the_key_an_explicit_request_names() {
    for (case, named) in [
        ("no kmsKeyId member", None),
        (
            "the managed key named by its alias",
            Some("alias/aws/secretsmanager"),
        ),
        (
            "the managed key named by its alias, unprefixed",
            Some("aws/secretsmanager"),
        ),
    ] {
        // A fresh emulator per case, so each environment is deployed into a VPC of its own
        // and no two of them contend for the same VLAN blocks.
        let router = emulator();
        let vpc_id = register_vpc(&router.engine, "10.0.0.0/16", &[]);
        let service_access_subnet_id = register_subnet(&router.engine, &vpc_id, "10.0.240.0/24");

        let mut request = json!({
            "vpcId": vpc_id,
            "serviceAccessSubnetId": service_access_subnet_id,
            "vcfVersion": "VCF-5.2.1",
            "termsAccepted": true,
            "initialVlans": vlans_with_prefix(VLAN_PREFIX_LEN),
        });
        if let Some(named) = named {
            request["kmsKeyId"] = json!(named);
        }

        let (status, body) = call(&router, "CreateEnvironment", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} ({}) {body}",
            error_type(&body)
        );
        let reported = body["environment"]["kmsKeyId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no kmsKeyId in {body}"))
            .to_string();
        assert!(
            secrets::names_default_kms_key(&reported),
            "case {case:?}: expected the Secrets Manager managed key, got {reported:?}"
        );
    }
}
