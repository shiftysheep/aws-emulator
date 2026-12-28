// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the Directory Config objects fleets and image builders join Microsoft
//! Active Directory domains through, over the wire.
//!
//! Every case drives the real awsJson1_1 front door through the shared
//! [`Emulator`](crate::stack_fleet_lifecycle::Emulator) harness, so what is exercised is the
//! dispatch → deserialize → handle → serialize walk.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than over one recorded
//! request:
//!
//! * `CreateDirectoryConfig` persists the object under the `DirectoryName` the request names
//!   and reports the stored record back, so a later `DescribeDirectoryConfigs` answers
//!   identically — the organizational units in the order they were supplied included;
//! * the account holds one Directory Config object per directory name, so a second create of
//!   one is `ResourceAlreadyExistsException`;
//! * `UpdateDirectoryConfig` applies the members it states to the object the account already
//!   holds and leaves every member it does not state as it stands;
//! * `DescribeDirectoryConfigs` reports the named objects, every object when the read names
//!   none, and pages them exactly once;
//! * `DeleteDirectoryConfig` removes the object, is refused for one no fleet joins a domain
//!   through only once nothing holds it, and answers `ResourceNotFoundException` for a
//!   directory name the account holds no object under.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::not_found_refusal_status::REFUSAL_STATUS;
use crate::refusal_messages::{already_exists_sentence, not_found_sentence, refusal};
use crate::stack_fleet_lifecycle::{assert_error, Emulator};


/// The resource word AWS's refusal sentences use for a Directory Config object, as the crate
/// states it (`crate::state::DIRECTORY_CONFIG_KIND`).
const DIRECTORY_CONFIG_KIND: &str = "directory config";

/// `CreateDirectoryConfig` request bodies spanning the class: `DirectoryName` and
/// `OrganizationalUnitDistinguishedNames` are the required members, and every other row adds a
/// different kind of configuration — the service account's credentials, the certificate-based
/// authentication properties, more than one organizational unit, and none at all. Member names,
/// their constraints and the enum values come from
/// `smithy_query(query="operation", operation="CreateDirectoryConfig")` and
/// `CERTIFICATE_BASED_AUTH_STATUS_VALUES` in `src/ops/types/shared_types.rs`.
fn directory_config_rows() -> Vec<(&'static str, Value)> {
    vec![
        (
            "required members only",
            json!({
                "DirectoryName": "minimal.example.com",
                "OrganizationalUnitDistinguishedNames": [
                    "OU=Streaming,DC=minimal,DC=example,DC=com"
                ],
            }),
        ),
        (
            "no organizational unit at all",
            json!({
                "DirectoryName": "empty-ou.example.com",
                "OrganizationalUnitDistinguishedNames": [],
            }),
        ),
        (
            "two organizational units and a service account",
            json!({
                "DirectoryName": "corp.example.com",
                "OrganizationalUnitDistinguishedNames": [
                    "OU=Streaming,DC=corp,DC=example,DC=com",
                    "OU=Builders,DC=corp,DC=example,DC=com",
                ],
                "ServiceAccountCredentials": {
                    "AccountName": "corp\\appstream",
                    "AccountPassword": "a-service-account-password",
                },
            }),
        ),
        (
            "certificate-based authentication enabled",
            json!({
                "DirectoryName": "certs.example.com",
                "OrganizationalUnitDistinguishedNames": [
                    "OU=Streaming,DC=certs,DC=example,DC=com"
                ],
                "ServiceAccountCredentials": {
                    "AccountName": "certs\\appstream",
                    "AccountPassword": "another-service-account-password",
                },
                "CertificateBasedAuthProperties": {
                    "Status": "ENABLED",
                    "CertificateAuthorityArn": "arn:aws:acm-pca:us-east-1:000000000000:certificate-authority/11111111-2222-3333-4444-555555555555",
                },
            }),
        ),
        (
            "certificate-based authentication with no directory login fallback",
            json!({
                "DirectoryName": "fallback.example.com",
                "OrganizationalUnitDistinguishedNames": [
                    "OU=Streaming,DC=fallback,DC=example,DC=com"
                ],
                "CertificateBasedAuthProperties": {
                    "Status": "ENABLED_NO_DIRECTORY_LOGIN_FALLBACK",
                },
            }),
        ),
    ]
}

/// The members a stored object reports exactly as the request supplied them.
///
/// `ServiceAccountCredentials` is among them: the modelled structure declares its
/// `AccountPassword` `@required`, so the credentials cannot be reported without one and a
/// reader handed the structure is handed the pair the request stated.
const ECHOED_MEMBERS: &[&str] = &[
    "DirectoryName",
    "OrganizationalUnitDistinguishedNames",
    "ServiceAccountCredentials",
    "CertificateBasedAuthProperties",
];

/// Assert the object a create or a read reports carries every member `asked` stated, and the
/// instant the record was created.
fn assert_reports(case: &str, asked: &Value, reported: &Value) {
    for member in ECHOED_MEMBERS {
        assert_eq!(
            reported.get(*member),
            asked.get(*member),
            "case {case:?}: expected {member} to be reported as it was supplied, got {reported}"
        );
    }
    assert!(
        reported.get("CreatedTime").is_some(),
        "case {case:?}: expected the object to report the instant it was created, got {reported}"
    );
}

/// A create persists the object under its directory name and reports the stored record, which
/// a later read answers identically.
#[tokio::test]
async fn a_create_persists_the_object_and_a_read_answers_the_same_record() {
    let emulator = Emulator::new();
    for (case, asked) in directory_config_rows() {
        let created = emulator
            .ok(case, "CreateDirectoryConfig", asked.clone())
            .await;
        let reported = &created["DirectoryConfig"];
        assert_reports(case, &asked, reported);

        let directory_name = asked["DirectoryName"].as_str().expect("every row names one");
        let read = emulator
            .ok(
                case,
                "DescribeDirectoryConfigs",
                json!({"DirectoryNames": [directory_name]}),
            )
            .await;
        assert_eq!(
            read["DirectoryConfigs"].as_array().map(Vec::len),
            Some(1),
            "case {case:?}: expected the read to answer exactly the named object, got {read}"
        );
        assert_eq!(
            &read["DirectoryConfigs"][0], reported,
            "case {case:?}: expected the read to answer the record the create reported"
        );
    }

    // A read that names none asks about every object the account holds, exactly once.
    let all = emulator
        .ok("every object", "DescribeDirectoryConfigs", json!({}))
        .await;
    let reported: Vec<String> = all["DirectoryConfigs"]
        .as_array()
        .expect("the read answers a list")
        .iter()
        .map(|record| record["DirectoryName"].as_str().unwrap_or("").to_string())
        .collect();
    let expected: BTreeSet<String> = directory_config_rows()
        .iter()
        .map(|(_, asked)| asked["DirectoryName"].as_str().unwrap_or("").to_string())
        .collect();
    assert_eq!(
        reported.iter().cloned().collect::<BTreeSet<String>>(),
        expected,
        "expected every created object to be reported once, got {reported:?}"
    );
    assert_eq!(
        reported.len(),
        expected.len(),
        "expected no object to be reported twice, got {reported:?}"
    );
}

/// A read sized by `MaxResults` walks every object exactly once by following `NextToken`.
#[tokio::test]
async fn a_paged_read_walks_every_object_exactly_once() {
    let emulator = Emulator::new();
    for (case, asked) in directory_config_rows() {
        emulator.ok(case, "CreateDirectoryConfig", asked).await;
    }
    let mut walked: Vec<String> = Vec::new();
    let mut next_token: Option<String> = None;
    // Bounded: a page holds at least one record, so the whole set is walked in at most as many
    // steps as there are rows.
    for _ in 0..directory_config_rows().len() + 1 {
        let mut request = json!({"MaxResults": 2});
        if let Some(token) = next_token.take() {
            request["NextToken"] = Value::String(token);
        }
        let page = emulator
            .ok("a paged read", "DescribeDirectoryConfigs", request)
            .await;
        let records = page["DirectoryConfigs"]
            .as_array()
            .expect("the read answers a list");
        assert!(
            records.len() <= 2,
            "expected a page of at most the asked size, got {page}"
        );
        for record in records {
            walked.push(record["DirectoryName"].as_str().unwrap_or("").to_string());
        }
        match page["NextToken"].as_str() {
            Some(token) => next_token = Some(token.to_string()),
            None => break,
        }
    }
    let expected: BTreeSet<String> = directory_config_rows()
        .iter()
        .map(|(_, asked)| asked["DirectoryName"].as_str().unwrap_or("").to_string())
        .collect();
    assert_eq!(
        walked.len(),
        expected.len(),
        "expected every object exactly once across the pages, got {walked:?}"
    );
    assert_eq!(
        walked.into_iter().collect::<BTreeSet<String>>(),
        expected,
        "expected the pages to cover every object"
    );
}

/// An update applies the members it states and leaves every member it does not state as it
/// stands; the object keeps the directory name it is addressed by.
#[tokio::test]
async fn an_update_applies_the_members_it_states_in_place() {
    // The rows differ along WHICH member the update states: the organizational units alone, the
    // service account alone, the certificate-based authentication alone, and all three.
    let rows: &[(&str, Value, &[&str])] = &[
        (
            "the organizational units alone",
            json!({"OrganizationalUnitDistinguishedNames": ["OU=Moved,DC=corp,DC=example,DC=com"]}),
            &["OrganizationalUnitDistinguishedNames"],
        ),
        (
            "the service account alone",
            json!({
                "ServiceAccountCredentials": {
                    "AccountName": "corp\\rotated",
                    "AccountPassword": "a-rotated-password",
                },
            }),
            &["ServiceAccountCredentials"],
        ),
        (
            "the certificate-based authentication alone",
            json!({"CertificateBasedAuthProperties": {"Status": "DISABLED"}}),
            &["CertificateBasedAuthProperties"],
        ),
        (
            "every member at once",
            json!({
                "OrganizationalUnitDistinguishedNames": [
                    "OU=A,DC=corp,DC=example,DC=com",
                    "OU=B,DC=corp,DC=example,DC=com",
                ],
                "ServiceAccountCredentials": {
                    "AccountName": "corp\\everything",
                    "AccountPassword": "an-everything-password",
                },
                "CertificateBasedAuthProperties": {"Status": "ENABLED"},
            }),
            &[
                "OrganizationalUnitDistinguishedNames",
                "ServiceAccountCredentials",
                "CertificateBasedAuthProperties",
            ],
        ),
    ];
    for (case, change, changed) in rows {
        let emulator = Emulator::new();
        let created = emulator
            .ok(
                case,
                "CreateDirectoryConfig",
                json!({
                    "DirectoryName": "corp.example.com",
                    "OrganizationalUnitDistinguishedNames": [
                        "OU=Streaming,DC=corp,DC=example,DC=com"
                    ],
                    "ServiceAccountCredentials": {
                        "AccountName": "corp\\appstream",
                        "AccountPassword": "a-service-account-password",
                    },
                    "CertificateBasedAuthProperties": {"Status": "ENABLED"},
                }),
            )
            .await;
        let before = created["DirectoryConfig"].clone();

        let mut request = (*change).clone();
        request["DirectoryName"] = Value::String("corp.example.com".to_string());
        let updated = emulator.ok(case, "UpdateDirectoryConfig", request).await;
        let after = &updated["DirectoryConfig"];

        assert_eq!(
            after["DirectoryName"], before["DirectoryName"],
            "case {case:?}: expected the object to keep the directory name it is addressed by"
        );
        assert_eq!(
            after["CreatedTime"], before["CreatedTime"],
            "case {case:?}: expected the object to keep the instant it was created at"
        );
        for member in *changed {
            assert_eq!(
                after.get(*member),
                change.get(*member),
                "case {case:?}: expected {member} to carry what the update stated, got {after}"
            );
        }
        for member in ECHOED_MEMBERS {
            if changed.contains(member) || *member == "DirectoryName" {
                continue;
            }
            assert_eq!(
                after.get(*member),
                before.get(*member),
                "case {case:?}: expected {member} to be left as it stands, got {after}"
            );
        }

        // The read answers the updated record, so the change is in the store rather than in the
        // update's answer alone.
        let read = emulator
            .ok(
                case,
                "DescribeDirectoryConfigs",
                json!({"DirectoryNames": ["corp.example.com"]}),
            )
            .await;
        assert_eq!(
            &read["DirectoryConfigs"][0], after,
            "case {case:?}: expected the read to answer the updated record"
        );
    }
}

/// The account holds one object per directory name, and a call naming one it holds none of is
/// refused — each with the sentence AWS words that refusal in.
#[tokio::test]
async fn the_directory_name_is_the_identity_and_an_unknown_one_is_refused() {
    let emulator = Emulator::new();
    let created = json!({
        "DirectoryName": "corp.example.com",
        "OrganizationalUnitDistinguishedNames": ["OU=Streaming,DC=corp,DC=example,DC=com"],
    });
    emulator
        .ok("the first create", "CreateDirectoryConfig", created.clone())
        .await;

    // A second create of the same name, however differently the rest of the request is stated,
    // asks for a name that is taken.
    for (case, mut asked) in [
        ("the same request again", created.clone()),
        (
            "another organizational unit under the same name",
            json!({
                "DirectoryName": "corp.example.com",
                "OrganizationalUnitDistinguishedNames": ["OU=Other,DC=corp,DC=example,DC=com"],
            }),
        ),
    ] {
        asked["DirectoryName"] = Value::String("corp.example.com".to_string());
        let message = refusal(
            &emulator,
            case,
            "CreateDirectoryConfig",
            asked,
            REFUSAL_STATUS,
            "ResourceAlreadyExistsException",
        )
        .await;
        assert_eq!(
            message,
            already_exists_sentence(DIRECTORY_CONFIG_KIND, "corp.example.com"),
            "case {case:?}: expected AWS's duplicate-name sentence, got {message:?}"
        );
    }

    // A read, an update and a delete each refuse a directory name the account holds no object
    // under, with the not-found sentence naming that name.
    for (case, operation, body) in [
        (
            "a read of an unknown name",
            "DescribeDirectoryConfigs",
            json!({"DirectoryNames": ["nowhere.example.com"]}),
        ),
        (
            "an update of an unknown name",
            "UpdateDirectoryConfig",
            json!({
                "DirectoryName": "nowhere.example.com",
                "OrganizationalUnitDistinguishedNames": ["OU=X,DC=nowhere,DC=example,DC=com"],
            }),
        ),
        (
            "a delete of an unknown name",
            "DeleteDirectoryConfig",
            json!({"DirectoryName": "nowhere.example.com"}),
        ),
    ] {
        let message = refusal(
            &emulator,
            case,
            operation,
            body,
            REFUSAL_STATUS,
            "ResourceNotFoundException",
        )
        .await;
        assert_eq!(
            message,
            not_found_sentence(DIRECTORY_CONFIG_KIND, "nowhere.example.com"),
            "case {case:?}: expected AWS's not-found sentence, got {message:?}"
        );
    }
}

/// A delete removes the object, and one a fleet still joins its domain through is refused until
/// nothing holds it.
#[tokio::test]
async fn a_delete_removes_the_object_and_is_refused_while_a_fleet_joins_through_it() {
    let emulator = Emulator::new();
    emulator
        .ok(
            "the object",
            "CreateDirectoryConfig",
            json!({
                "DirectoryName": "corp.example.com",
                "OrganizationalUnitDistinguishedNames": [
                    "OU=Streaming,DC=corp,DC=example,DC=com"
                ],
                "ServiceAccountCredentials": {
                    "AccountName": "corp\\appstream",
                    "AccountPassword": "a-service-account-password",
                },
            }),
        )
        .await;
    // A second object nothing joins through, so the rows below differ along whether the object
    // is held at all.
    emulator
        .ok(
            "an unheld object",
            "CreateDirectoryConfig",
            json!({
                "DirectoryName": "spare.example.com",
                "OrganizationalUnitDistinguishedNames": [],
            }),
        )
        .await;

    // A fleet joined to the domain is what holds the object.
    let images = emulator
        .ok("the image catalog", "DescribeImages", json!({}))
        .await;
    let image = images["Images"][0]["Name"]
        .as_str()
        .expect("the catalog publishes images")
        .to_string();
    emulator
        .ok(
            "the fleet",
            "CreateFleet",
            json!({
                "Name": "joined-fleet",
                "ImageName": image,
                "InstanceType": "stream.standard.small",
                "ComputeCapacity": {"DesiredInstances": 1},
                "DomainJoinInfo": {
                    "DirectoryName": "corp.example.com",
                    "OrganizationalUnitDistinguishedName":
                        "OU=Streaming,DC=corp,DC=example,DC=com",
                },
            }),
        )
        .await;

    let message = refusal(
        &emulator,
        "an object a fleet joins through",
        "DeleteDirectoryConfig",
        json!({"DirectoryName": "corp.example.com"}),
        REFUSAL_STATUS,
        "ResourceInUseException",
    )
    .await;
    assert!(
        message.contains("corp.example.com"),
        "expected the in-use refusal to name the directory, got {message:?}"
    );

    // The object nothing joins through is deleted, and the read no longer reports it.
    emulator
        .ok(
            "an unheld object",
            "DeleteDirectoryConfig",
            json!({"DirectoryName": "spare.example.com"}),
        )
        .await;
    assert_error(
        &emulator,
        "a read of the deleted object",
        "DescribeDirectoryConfigs",
        json!({"DirectoryNames": ["spare.example.com"]}),
        REFUSAL_STATUS,
        "ResourceNotFoundException",
    )
    .await;

    // And once the fleet is gone, so is what held the object: the delete then succeeds.
    emulator
        .ok(
            "the fleet",
            "DeleteFleet",
            json!({"Name": "joined-fleet"}),
        )
        .await;
    emulator
        .ok(
            "the object",
            "DeleteDirectoryConfig",
            json!({"DirectoryName": "corp.example.com"}),
        )
        .await;
    let all = emulator
        .ok("every object", "DescribeDirectoryConfigs", json!({}))
        .await;
    assert_eq!(
        all["DirectoryConfigs"].as_array().map(Vec::len),
        Some(0),
        "expected no object left after both were deleted, got {all}"
    );
}
