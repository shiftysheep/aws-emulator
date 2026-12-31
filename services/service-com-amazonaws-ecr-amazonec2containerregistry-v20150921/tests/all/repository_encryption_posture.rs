// SPDX-License-Identifier: CC0-1.0

//! Which encryption posture a repository of this registry is created under, end to end over the
//! wire.
//!
//! RULE: a repository is created under the encryption postures ECR holds a repository in — the
//! Amazon S3-managed one and single-layer KMS — and a create asking for one outside them is
//! refused with the `KmsException` the operation models (HTTP 400,
//! `smithy_query(query="operation", operation="CreateRepository")` declares it), stating that
//! the repository encryption type is invalid, and NO repository is created: a following
//! `DescribeRepositories` for that name reports it absent. The model's `EncryptionType` is wider
//! than the set a repository is created under — it also spells the dual-layer KMS posture — so
//! what the enum admits at the request boundary is not what the service creates a repository
//! under.
//!
//! The rows differ along what the rule generalises over: which posture the create asks for, and
//! whether it names a key beside it — a refused posture is refused whether it names one or not,
//! and an accepted one is accepted either way.
//!
//! The refusal's sentence is the service's recorded behaviour, so it is spelled out literally
//! here as a client pinned to it spells it.

use serde_json::{json, Value};

use crate::wire::{at, call, carries, emulator, ok, REGISTRY_ID};

/// The message the refusal carries: this service's own opening for a KMS failure of an ECR
/// action, and the reason the create failed.
const INVALID_ENCRYPTION_TYPE_MESSAGE: &str =
    "The Amazon ECR action failed due to a KMS exception: Invalid repository encryption type.";

/// A key ARN of this account, in the form `EncryptionConfiguration$kmsKey` admits. Nothing
/// resolves it here: a refused posture is refused before any key is reached, which is half of
/// what these rows assert.
fn key_arn() -> String {
    format!("arn:aws:kms:eu-west-1:{REGISTRY_ID}:key/00000000-0000-4000-8000-000000000000")
}

#[tokio::test]
async fn a_repository_is_created_only_under_a_posture_its_registry_holds_repositories_in() {
    let router = emulator();
    let arn = key_arn();

    // (case, repository name, the encryptionConfiguration the create carries, whether the
    //  create is refused)
    let rows: Vec<(&str, &str, Option<Value>, bool)> = vec![
        (
            "no encryption configuration at all",
            "posture-default",
            None,
            false,
        ),
        (
            "the Amazon S3-managed posture",
            "posture-aes256",
            Some(json!({"encryptionType": "AES256"})),
            false,
        ),
        (
            "single-layer KMS naming no key",
            "posture-kms",
            Some(json!({"encryptionType": "KMS"})),
            false,
        ),
        (
            "single-layer KMS naming a key",
            "posture-kms-with-key",
            Some(json!({"encryptionType": "KMS", "kmsKey": arn})),
            false,
        ),
        (
            "dual-layer KMS naming no key",
            "posture-dsse",
            Some(json!({"encryptionType": "KMS_DSSE"})),
            true,
        ),
        (
            "dual-layer KMS naming a key",
            "posture-dsse-with-key",
            Some(json!({"encryptionType": "KMS_DSSE", "kmsKey": arn})),
            true,
        ),
    ];

    for (case, name, encryption, refused) in &rows {
        let mut request = json!({"repositoryName": name});
        if let Some(encryption) = encryption {
            request["encryptionConfiguration"] = encryption.clone();
        }
        let answer = call(&router, "CreateRepository", &request).await;

        if !*refused {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected the create to be served, got {} with {}",
                answer.status, answer.body
            );
            // The posture the repository was created under is the one it reports, to the
            // create and to every later reader of the record.
            let expected = encryption
                .as_ref()
                .and_then(|configuration| configuration["encryptionType"].as_str())
                .unwrap_or("AES256");
            assert_eq!(
                at(&answer.body, "/repository/encryptionConfiguration/encryptionType"),
                json!(expected),
                "case {case:?}: expected the repository to report {expected}, got {}",
                answer.body
            );
            let described = ok(
                &router,
                case,
                "DescribeRepositories",
                &json!({"repositoryNames": [name]}),
            )
            .await;
            assert_eq!(
                at(
                    &described,
                    "/repositories/0/encryptionConfiguration/encryptionType"
                ),
                json!(expected),
                "case {case:?}: expected the stored repository to report {expected}, got \
                 {described}"
            );
            continue;
        }

        assert_eq!(
            (answer.status, answer.error_code()),
            (400, "KmsException"),
            "case {case:?}: expected the create to be refused as a KMS failure, got {} with {}",
            answer.status,
            answer.body
        );
        assert_eq!(
            at(&answer.body, "/message"),
            json!(INVALID_ENCRYPTION_TYPE_MESSAGE),
            "case {case:?}: expected the refusal to state the invalid posture, got {}",
            answer.body
        );
        // Nothing of KMS is in this refusal: the create never reached it, so there is no
        // error code of KMS's to report.
        assert!(
            !carries(&answer.body, "kmsError"),
            "case {case:?}: expected no kmsError on a refusal KMS never answered, got {}",
            answer.body
        );

        // And nothing was created: the name resolves to no repository at all.
        let described = call(
            &router,
            "DescribeRepositories",
            &json!({"repositoryNames": [name]}),
        )
        .await;
        assert_eq!(
            (described.status, described.error_code()),
            (400, "RepositoryNotFoundException"),
            "case {case:?}: expected the refused create to leave no repository, got {} with {}",
            described.status,
            described.body
        );
        assert_eq!(
            at(&described.body, "/message"),
            json!(format!(
                "The repository with name '{name}' does not exist in the registry with id \
                 '{REGISTRY_ID}'"
            )),
            "case {case:?}: expected the absent-repository sentence, got {}",
            described.body
        );
    }
}
