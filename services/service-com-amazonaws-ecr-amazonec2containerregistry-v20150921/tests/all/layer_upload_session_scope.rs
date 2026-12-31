// SPDX-License-Identifier: CC0-1.0

//! What becomes of a layer upload session when the repository it was opened against is deleted,
//! end to end over the wire.
//!
//! RULE: an upload session belongs to the repository it was initiated in, so deleting that
//! repository destroys the session — an upload id from before the delete addresses no upload
//! afterwards, whether the name was recreated or not, and the bytes that session had received
//! become no layer of any repository. The call that names it is refused rather than served: with
//! `UploadNotFoundException` where a repository of that name exists to resolve the upload
//! against ("the upload could not be found, or the specified upload ID is not valid for this
//! repository", `smithy_query(query="operation", operation="UploadLayerPart")`), and with
//! `RepositoryNotFoundException` where the name resolves to no repository at all. A freshly
//! initiated upload against the new repository completes normally.
//!
//! The rows differ along what the rule generalises over: which call addresses the stale session
//! (the part upload that carries bytes into it and the completion that closes it) crossed with
//! whether the deleted repository's name was recreated.

use serde_json::{json, Value};

use crate::wire::{at, call, emulator, layer_digest, ok, REGISTRY_ID};

/// The bytes the interrupted push was sending: the first half goes into the session that the
/// delete destroys, and the whole blob is what the fresh session pushes afterwards.
fn blob_bytes() -> Vec<u8> {
    (0..512u32)
        .map(|index| u8::try_from((index * 31 + 7) % 256).unwrap_or_default())
        .collect()
}

/// A `layerPartBlob` member: a blob travels base64-encoded on the awsJson1_1 wire, with the
/// codec the wire serializer itself uses.
fn blob(bytes: &[u8]) -> Value {
    Value::String(aws_smithy_types::base64::encode(bytes))
}

/// Open an upload against `repository` and answer the id it is addressed by.
async fn opened_upload(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    repository: &str,
) -> String {
    let opened = ok(
        router,
        case,
        "InitiateLayerUpload",
        &json!({"repositoryName": repository}),
    )
    .await;
    at(&opened, "/uploadId")
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: InitiateLayerUpload must hand back an uploadId"))
        .to_string()
}

/// The sentence every refusal of an upload this registry cannot resolve carries: the three
/// things the request named — the upload, the repository and the registry.
fn upload_not_found_message(upload_id: &str, repository: &str) -> String {
    format!(
        "The upload with id '{upload_id}' in the repository with name '{repository}' in registry \
         with id '{REGISTRY_ID}' does not exist"
    )
}

#[tokio::test]
async fn a_deleted_repositorys_upload_session_is_resumable_nowhere() {
    let router = emulator();
    let bytes = blob_bytes();
    let half = bytes.len() / 2;

    // (case, repository name, the call that addresses the stale session, whether the name is
    //  recreated after the delete, the error code the call is refused with)
    let rows: Vec<(&str, &str, &str, bool, &str)> = vec![
        (
            "a part upload addressing the session of a recreated namesake",
            "stale-part-recreated",
            "UploadLayerPart",
            true,
            "UploadNotFoundException",
        ),
        (
            "a completion addressing the session of a recreated namesake",
            "stale-complete-recreated",
            "CompleteLayerUpload",
            true,
            "UploadNotFoundException",
        ),
        (
            "a part upload addressing the session of a name that is gone",
            "stale-part-gone",
            "UploadLayerPart",
            false,
            "RepositoryNotFoundException",
        ),
        (
            "a completion addressing the session of a name that is gone",
            "stale-complete-gone",
            "CompleteLayerUpload",
            false,
            "RepositoryNotFoundException",
        ),
    ];

    for (case, repository, operation, recreated, code) in &rows {
        ok(
            &router,
            case,
            "CreateRepository",
            &json!({"repositoryName": repository}),
        )
        .await;
        let stale = opened_upload(&router, case, repository).await;
        // The push gets halfway: the session holds bytes when its repository is deleted.
        let received = ok(
            &router,
            case,
            "UploadLayerPart",
            &json!({
                "repositoryName": repository,
                "uploadId": stale,
                "partFirstByte": 0,
                "partLastByte": half - 1,
                "layerPartBlob": blob(&bytes[..half]),
            }),
        )
        .await;
        assert_eq!(
            at(&received, "/lastByteReceived"),
            json!(half - 1),
            "case {case:?}: the first part must be received before the delete, got {received}"
        );

        ok(
            &router,
            case,
            "DeleteRepository",
            &json!({"repositoryName": repository, "force": true}),
        )
        .await;
        if *recreated {
            ok(
                &router,
                case,
                "CreateRepository",
                &json!({"repositoryName": repository}),
            )
            .await;
        }

        // The stale session is addressed by the leg of the push that was interrupted.
        let request = if *operation == "UploadLayerPart" {
            json!({
                "repositoryName": repository,
                "uploadId": stale,
                "partFirstByte": half,
                "partLastByte": bytes.len() - 1,
                "layerPartBlob": blob(&bytes[half..]),
            })
        } else {
            json!({
                "repositoryName": repository,
                "uploadId": stale,
                "layerDigests": [layer_digest(&bytes)],
            })
        };
        let refused = call(&router, operation, &request).await;
        assert_eq!(
            (refused.status, refused.error_code()),
            (400, *code),
            "case {case:?}: expected {operation} to be refused with {code}, got {} with {}",
            refused.status,
            refused.body
        );
        if *code == "UploadNotFoundException" {
            assert_eq!(
                at(&refused.body, "/message"),
                json!(upload_not_found_message(&stale, repository)),
                "case {case:?}: expected the refusal to name the upload, the repository and \
                 the registry, got {}",
                refused.body
            );
        }

        // Nothing of the dead session became a layer of the namesake, and a fresh session
        // against it pushes the whole blob through.
        if !*recreated {
            continue;
        }
        let digest = layer_digest(&bytes);
        let availability = ok(
            &router,
            case,
            "BatchCheckLayerAvailability",
            &json!({"repositoryName": repository, "layerDigests": [digest.clone()]}),
        )
        .await;
        assert_eq!(
            at(&availability, "/layers/0/layerAvailability"),
            json!("UNAVAILABLE"),
            "case {case:?}: the bytes of the dead session must be no layer of the namesake, \
             got {availability}"
        );

        let fresh = opened_upload(&router, case, repository).await;
        assert_ne!(
            fresh, stale,
            "case {case:?}: a fresh session must be a session of its own, got {fresh}"
        );
        ok(
            &router,
            case,
            "UploadLayerPart",
            &json!({
                "repositoryName": repository,
                "uploadId": fresh,
                "partFirstByte": 0,
                "partLastByte": bytes.len() - 1,
                "layerPartBlob": blob(&bytes),
            }),
        )
        .await;
        let completed = ok(
            &router,
            case,
            "CompleteLayerUpload",
            &json!({
                "repositoryName": repository,
                "uploadId": fresh,
                "layerDigests": [digest.clone()],
            }),
        )
        .await;
        assert_eq!(
            at(&completed, "/layerDigest"),
            json!(digest),
            "case {case:?}: the fresh session must register the whole blob, got {completed}"
        );
        let available = ok(
            &router,
            case,
            "BatchCheckLayerAvailability",
            &json!({"repositoryName": repository, "layerDigests": [digest]}),
        )
        .await;
        assert_eq!(
            at(&available, "/layers/0/layerAvailability"),
            json!("AVAILABLE"),
            "case {case:?}: the layer the fresh session registered must be available, got \
             {available}"
        );
    }
}
