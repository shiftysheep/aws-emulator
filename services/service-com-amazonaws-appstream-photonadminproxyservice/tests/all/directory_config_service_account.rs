// SPDX-License-Identifier: CC0-1.0

//! The service account a Directory Config object REPORTS.
//!
//! RULE: `ServiceAccountCredentials.AccountPassword` is a credential the caller gives this
//! service — the model declares it `@required` and `@sensitive` on the two writes that take
//! it (`smithy_query(query="shape", shape="ServiceAccountCredentials")`) — and no read of the
//! object hands it back: the `ServiceAccountCredentials` a read reports carries the
//! `AccountName` and NOTHING else, so the password member is absent from the answer rather
//! than present and empty or masked. That holds on every path a `DirectoryConfig` leaves this
//! service by, a create's and an update's own answer included.
//!
//! The rows differ along what the rule generalises over: which path the object is read back
//! through (the create's answer, the update's answer, a read addressed by directory name and
//! a read that names none), whether the write that last stated the credentials was the create
//! or the update, and the shape of the account name and password themselves.

use serde_json::{json, Value};

use crate::stack_fleet_lifecycle::Emulator;

/// The member a read must never carry, and the one it must.
const PASSWORD_MEMBER: &str = "AccountPassword";
const NAME_MEMBER: &str = "AccountName";

/// Service accounts spanning the class: the rows differ along the form of the account name
/// (a domain-qualified name, a UPN, a bare name) and along the length of the password, up to
/// the maximum the model's `AccountPassword` admits (`@length` 1..127).
fn service_accounts() -> Vec<(&'static str, Value)> {
    vec![
        (
            "a domain-qualified account",
            json!({ "AccountName": "EXAMPLECORP\\appstream-joiner", "AccountPassword": "s3cr3t" }),
        ),
        (
            "a user principal name",
            json!({
                "AccountName": "appstream-joiner@corp.example.com",
                "AccountPassword": "p".repeat(127),
            }),
        ),
        (
            "a bare account name and the shortest password",
            json!({ "AccountName": "joiner", "AccountPassword": "x" }),
        ),
    ]
}

/// Assert the credentials `reported` carries are the account name `asked` stated and nothing
/// else.
fn assert_name_only(case: &str, asked: &Value, reported: &Value) {
    let credentials = reported
        .get("ServiceAccountCredentials")
        .unwrap_or_else(|| panic!("case {case:?}: expected the service account, got {reported}"));
    assert_eq!(
        credentials.get(NAME_MEMBER),
        asked.get(NAME_MEMBER),
        "case {case:?}: expected the account name to be reported, got {credentials}"
    );
    assert_eq!(
        credentials.get(PASSWORD_MEMBER),
        None,
        "case {case:?}: expected no {PASSWORD_MEMBER} member at all, got {credentials}"
    );
    assert_eq!(
        credentials.as_object().map(|members| members.len()),
        Some(1),
        "case {case:?}: expected the account name alone, got {credentials}"
    );
}

#[tokio::test]
async fn no_read_path_of_a_directory_config_reports_the_account_password() {
    for (case, credentials) in service_accounts() {
        let emulator = Emulator::new();
        let directory_name = "corp.example.com";

        // The create's own answer.
        let created = emulator
            .ok(
                case,
                "CreateDirectoryConfig",
                json!({
                    "DirectoryName": directory_name,
                    "OrganizationalUnitDistinguishedNames": [
                        "OU=Streaming,DC=corp,DC=example,DC=com"
                    ],
                    "ServiceAccountCredentials": credentials.clone(),
                }),
            )
            .await;
        assert_name_only(case, &credentials, &created["DirectoryConfig"]);

        // A read addressed by the directory name, and a read that names none.
        for (path, request) in [
            ("addressed by name", json!({"DirectoryNames": [directory_name]})),
            ("every object", json!({})),
        ] {
            let case = format!("{case}: a read {path}");
            let read = emulator
                .ok(&case, "DescribeDirectoryConfigs", request)
                .await;
            assert_name_only(&case, &credentials, &read["DirectoryConfigs"][0]);
            assert!(
                !read.to_string().contains(PASSWORD_MEMBER),
                "case {case:?}: the answer must carry no {PASSWORD_MEMBER} key anywhere, got \
                 {read}"
            );
        }

        // An UPDATE that restates the credentials: its own answer, and the read after it.
        let rotated = json!({
            "AccountName": "EXAMPLECORP\\rotated-joiner",
            "AccountPassword": "a-rotated-password",
        });
        let updated = emulator
            .ok(
                case,
                "UpdateDirectoryConfig",
                json!({
                    "DirectoryName": directory_name,
                    "ServiceAccountCredentials": rotated.clone(),
                }),
            )
            .await;
        assert_name_only(case, &rotated, &updated["DirectoryConfig"]);
        let read = emulator
            .ok(
                case,
                "DescribeDirectoryConfigs",
                json!({"DirectoryNames": [directory_name]}),
            )
            .await;
        assert_name_only(case, &rotated, &read["DirectoryConfigs"][0]);

        // An update that states something ELSE leaves the stored account alone, and still
        // reports it as its name alone.
        let moved = emulator
            .ok(
                case,
                "UpdateDirectoryConfig",
                json!({
                    "DirectoryName": directory_name,
                    "OrganizationalUnitDistinguishedNames": [
                        "OU=Moved,DC=corp,DC=example,DC=com"
                    ],
                }),
            )
            .await;
        assert_name_only(case, &rotated, &moved["DirectoryConfig"]);
    }
}
