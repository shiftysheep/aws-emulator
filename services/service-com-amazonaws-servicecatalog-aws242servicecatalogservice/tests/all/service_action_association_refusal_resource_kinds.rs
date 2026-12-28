// SPDX-License-Identifier: CC0-1.0

//! HOW a refusal about a self-service-action association NAMES the two resources the
//! association hangs off.
//!
//! RULE: inside such a sentence the product is named by the ordinary lower-case noun and the
//! version by the lower-camel `provisioningArtifact`, as the API itself words them — never
//! by the emulator's internal type names for those resources. The sentence is the only thing
//! that tells these refusals apart from the operation's other refusals, since they share one
//! error code and one status, so its fixed text is part of the contract.
//!
//! Rows vary what the rule generalises over: which half of the association rule refused the
//! request (a pair that is not stored, a pair already stored), which operation form carried
//! it (one triple, or a list of them), and which product of two the version hangs off — the
//! ids themselves are whatever the service minted, since they are the sentence's variable
//! parts.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, create_product, emulator, first_provisioning_artifact_id, message};

/// `case` as an `IdempotencyToken`: the modelled pattern is `^[a-zA-Z0-9][a-zA-Z0-9_-]*$`.
fn token(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// Create one self-service action and answer the id the service minted.
async fn seed_action(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = call(
        router,
        "CreateServiceAction",
        &json!({
            "Name": name,
            "DefinitionType": "SSM_AUTOMATION",
            "Definition": {"Name": "AWS-RestartEC2Instance", "Version": "1"},
            "IdempotencyToken": token(name),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "seed CreateServiceAction({name:?}): expected 200, got {status} with {created}"
    );
    created["ServiceActionDetail"]["ServiceActionSummary"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("seed CreateServiceAction({name:?}): no Id in {created}"))
        .to_string()
}

/// One product and the version `CreateProduct` minted for it.
struct Version {
    product_id: String,
    provisioning_artifact_id: String,
}

/// Seed one product and answer it with its first version.
async fn seed_version(router: &MultiServiceRouter, name: &str) -> Version {
    let product_id = create_product(router, name, &token(name)).await;
    let provisioning_artifact_id = first_provisioning_artifact_id(router, &product_id).await;
    Version {
        product_id,
        provisioning_artifact_id,
    }
}

/// The two forms a request about ONE association takes.
#[derive(Debug, Clone, Copy)]
enum Form {
    /// The single-triple operation, which lifts the refusal into its own modelled error
    /// under a 400.
    Single,
    /// The batch operation, which reports the same refusal as one entry of
    /// `FailedServiceActionAssociations` under a 200.
    Batch,
}

/// Send one association request and answer the SENTENCE it was refused with, asserting that
/// it was refused at all.
async fn refusal_sentence(
    case: &str,
    router: &MultiServiceRouter,
    form: Form,
    associate: bool,
    version: &Version,
    service_action_id: &str,
) -> String {
    let triple = json!({
        "ServiceActionId": service_action_id,
        "ProductId": version.product_id,
        "ProvisioningArtifactId": version.provisioning_artifact_id,
    });
    match form {
        Form::Single => {
            let operation = if associate {
                "AssociateServiceActionWithProvisioningArtifact"
            } else {
                "DisassociateServiceActionFromProvisioningArtifact"
            };
            let (status, body) = call(router, operation, &triple).await;
            assert_eq!(
                status, 400,
                "case {case:?}: {operation} must refuse this triple, got {status} with {body}"
            );
            message(&body)
        }
        Form::Batch => {
            let operation = if associate {
                "BatchAssociateServiceActionWithProvisioningArtifact"
            } else {
                "BatchDisassociateServiceActionFromProvisioningArtifact"
            };
            let (status, body) = call(
                router,
                operation,
                &json!({"ServiceActionAssociations": [triple]}),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: {operation} reports a per-entry failure under 200, got {status} \
                 with {body}"
            );
            let failed: &Value = &body["FailedServiceActionAssociations"][0];
            failed["ErrorMessage"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: {operation} reported no failed entry message: {body}")
                })
                .to_string()
        }
    }
}

/// RULE: both halves of the association rule word the product and the version the way the
/// API does, in every operation form and for whichever product the version hangs off.
#[tokio::test]
async fn an_association_refusal_words_the_product_and_the_version_as_the_api_does() {
    let router = emulator();
    let first = seed_version(&router, "kinds-first").await;
    let second = seed_version(&router, "kinds-second").await;
    let associated = seed_action(&router, "kinds-associated").await;
    let unassociated = seed_action(&router, "kinds-unassociated").await;
    let (status, body) = call(
        &router,
        "AssociateServiceActionWithProvisioningArtifact",
        &json!({
            "ServiceActionId": associated,
            "ProductId": first.product_id,
            "ProvisioningArtifactId": first.provisioning_artifact_id,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "seed AssociateServiceActionWithProvisioningArtifact: expected 200, got {status} with \
         {body}"
    );

    // (case, form, associate, version, action, what the sentence states of the action)
    let rows: [(&str, Form, bool, &Version, &str, &str); 6] = [
        (
            "one triple, a pair that is not stored",
            Form::Single,
            false,
            &first,
            &unassociated,
            "is not associated with",
        ),
        (
            "a list, a pair that is not stored",
            Form::Batch,
            false,
            &first,
            &unassociated,
            "is not associated with",
        ),
        (
            "one triple, a version of another product",
            Form::Single,
            false,
            &second,
            &associated,
            "is not associated with",
        ),
        (
            "a list, a version of another product",
            Form::Batch,
            false,
            &second,
            &associated,
            "is not associated with",
        ),
        (
            "one triple, a pair already stored",
            Form::Single,
            true,
            &first,
            &associated,
            "is already associated with",
        ),
        (
            "a list, a pair already stored",
            Form::Batch,
            true,
            &first,
            &associated,
            "is already associated with",
        ),
    ];

    for (case, form, associate, version, action, state_of_it) in rows {
        let sentence = refusal_sentence(case, &router, form, associate, version, action).await;
        let expected = format!(
            "Service action {action} {state_of_it} product {} and provisioningArtifact {}",
            version.product_id, version.provisioning_artifact_id
        );
        assert_eq!(
            sentence, expected,
            "case {case:?}: expected {expected:?}, got {sentence:?}"
        );
        // The internal type names are what the sentence must NOT carry: a caller matching the
        // refusal on its text has nothing else to match it on.
        assert!(
            !sentence.contains(" Product ") && !sentence.contains("ProvisioningArtifact"),
            "case {case:?}: the resources must not be named by the internal type names, got \
             {sentence:?}"
        );
    }
}
