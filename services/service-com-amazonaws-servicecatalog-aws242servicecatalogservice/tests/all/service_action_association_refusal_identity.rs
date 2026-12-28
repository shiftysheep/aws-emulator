// SPDX-License-Identifier: CC0-1.0

//! WHAT a refused self-service-action association says, over the wire, for every operation
//! that makes or removes one.
//!
//! Two rules are under test, and both are about the IDENTITY a refusal reports:
//!
//! 1. An association IS the (action, product, version) triple, so a refusal about one names
//!    all three — the action, the product and the version — because the same action may be
//!    associated with a version of one product and not of another, and
//!    `FailedServiceActionAssociations` is the only channel a batch caller has for a
//!    per-entry failure (the call itself is a 200).
//! 2. A request to remove an association resolves the resources the association is made of
//!    before the association itself, so an identifier this account holds no resource for is
//!    refused as THAT resource being absent — never as an association that merely is not
//!    stored, which is the benign, already-done outcome a reconciliation loop treats as
//!    success.
//!
//! Each row varies what the rules generalise over: which operation form carries the
//! request (one triple, or a list of them), which half of the association rule refused it
//! (a pair already stored, a pair that is not stored), which product of several the version
//! hangs off, and the shape of an identifier nothing answers to.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_product, emulator, error_code, first_provisioning_artifact_id, message,
};

/// `case` as an `IdempotencyToken`: the modelled pattern is `^[a-zA-Z0-9][a-zA-Z0-9_-]*$`,
/// which a prose case name is not.
fn token(case: &str) -> String {
    case.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// One product and the id of the single version `CreateProduct` minted for it — the pair an
/// association is addressed by.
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

/// Create one self-service action of definition type `SSM_AUTOMATION` and answer the id the
/// service minted.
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

/// The two forms a request to make or remove ONE association takes: the single-triple
/// operation, which lifts a refusal into its own modelled error, and the batch one, which
/// reports the same refusal as one entry of `FailedServiceActionAssociations` under a 200.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    Single,
    Batch,
}

impl Form {
    /// The operation name this form sends for making (`associate`) or removing an
    /// association.
    fn operation(self, associate: bool) -> &'static str {
        match (self, associate) {
            (Self::Single, true) => "AssociateServiceActionWithProvisioningArtifact",
            (Self::Single, false) => "DisassociateServiceActionFromProvisioningArtifact",
            (Self::Batch, true) => "BatchAssociateServiceActionWithProvisioningArtifact",
            (Self::Batch, false) => "BatchDisassociateServiceActionFromProvisioningArtifact",
        }
    }
}

/// What a refused request reported: the error identity (the modelled error's code for a
/// single triple, the modelled `ServiceActionAssociationErrorCode` for a batch entry) and
/// the sentence it carried.
#[derive(Debug)]
struct Reported {
    code: String,
    sentence: String,
}

/// Send ONE association request in `form` and answer what it reported about the single entry
/// it carried, asserting that the request was refused at all.
async fn refusal(
    router: &MultiServiceRouter,
    case: &str,
    form: Form,
    associate: bool,
    product_id: &str,
    provisioning_artifact_id: &str,
    service_action_id: &str,
) -> Reported {
    let triple = json!({
        "ServiceActionId": service_action_id,
        "ProductId": product_id,
        "ProvisioningArtifactId": provisioning_artifact_id,
    });
    let operation = form.operation(associate);
    match form {
        Form::Single => {
            let (status, body) = call(router, operation, &triple).await;
            assert_eq!(
                status, 400,
                "case {case:?}: {operation} must refuse this triple, got {status} with {body}"
            );
            Reported {
                code: error_code(&body),
                sentence: message(&body),
            }
        }
        Form::Batch => {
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
            let failed = body["FailedServiceActionAssociations"]
                .as_array()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: {operation} reported no failure list at all: {body}")
                });
            assert_eq!(
                failed.len(),
                1,
                "case {case:?}: the one entry sent must be the one reported back, got {body}"
            );
            let entry = &failed[0];
            // The reported entry is the entry that was sent: all three of its ids come back,
            // which is what lets a caller reconcile it.
            assert_eq!(
                entry["ServiceActionId"].as_str(),
                Some(service_action_id),
                "case {case:?}: the failed entry must name the action it was sent for: {entry}"
            );
            assert_eq!(
                entry["ProductId"].as_str(),
                Some(product_id),
                "case {case:?}: the failed entry must name the product it was sent for: {entry}"
            );
            assert_eq!(
                entry["ProvisioningArtifactId"].as_str(),
                Some(provisioning_artifact_id),
                "case {case:?}: the failed entry must name the version it was sent for: {entry}"
            );
            Reported {
                code: read(case, entry, "ErrorCode"),
                sentence: read(case, entry, "ErrorMessage"),
            }
        }
    }
}

/// One string member of a failed entry.
fn read(case: &str, entry: &Value, member: &str) -> String {
    entry[member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a failed entry carries no {member}: {entry}"))
        .to_string()
}

/// Store one association, asserting the service served it.
async fn associate(router: &MultiServiceRouter, version: &Version, action_id: &str) {
    let (status, body) = call(
        router,
        "AssociateServiceActionWithProvisioningArtifact",
        &json!({
            "ServiceActionId": action_id,
            "ProductId": version.product_id,
            "ProvisioningArtifactId": version.provisioning_artifact_id,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "seed AssociateServiceActionWithProvisioningArtifact: expected 200, got {status} with \
         {body}"
    );
}

/// RULE 1: a refusal about the association itself names the whole (action, product, version)
/// triple, whichever operation form carried the request and whichever half of the rule
/// refused it.
#[tokio::test]
async fn an_association_refusal_names_the_action_the_product_and_the_version() {
    let router = emulator();
    // Two products, so the product the refusal names is the one the entry carried rather
    // than whichever product happens to hold the action elsewhere.
    let first = seed_version(&router, "identity-first").await;
    let second = seed_version(&router, "identity-second").await;
    let associated = seed_action(&router, "identity-associated").await;
    let unassociated = seed_action(&router, "identity-unassociated").await;
    associate(&router, &first, &associated).await;

    // Rows differ along the operation form, which half of the association rule refused the
    // request, and which product of the two the version hangs off: a pair already stored is
    // the duplicate, a pair that is not stored has nothing to remove — including a stored
    // action asked about on a version of ANOTHER product.
    let rows: [(&str, Form, bool, &Version, &str, &str, &str); 6] = [
        (
            "one triple, a pair already stored",
            Form::Single,
            true,
            &first,
            &associated,
            "DuplicateResourceException",
            "is already associated with",
        ),
        (
            "a list, a pair already stored",
            Form::Batch,
            true,
            &first,
            &associated,
            "DUPLICATE_RESOURCE",
            "is already associated with",
        ),
        (
            "one triple, a stored action this version does not carry",
            Form::Single,
            false,
            &first,
            &unassociated,
            "ResourceNotFoundException",
            "is not associated with",
        ),
        (
            "a list, a stored action this version does not carry",
            Form::Batch,
            false,
            &first,
            &unassociated,
            "RESOURCE_NOT_FOUND",
            "is not associated with",
        ),
        (
            "one triple, a version of another product",
            Form::Single,
            false,
            &second,
            &associated,
            "ResourceNotFoundException",
            "is not associated with",
        ),
        (
            "a list, a version of another product",
            Form::Batch,
            false,
            &second,
            &associated,
            "RESOURCE_NOT_FOUND",
            "is not associated with",
        ),
    ];

    for (case, form, associate_it, version, action, expected_code, state_of_it) in rows {
        let reported = refusal(
            &router,
            case,
            form,
            associate_it,
            &version.product_id,
            &version.provisioning_artifact_id,
            action,
        )
        .await;
        assert_eq!(
            reported.code, expected_code,
            "case {case:?}: expected the {expected_code} refusal, got {reported:?}"
        );
        let expected = format!(
            "Service action {action} {state_of_it} product {} and provisioningArtifact {}",
            version.product_id, version.provisioning_artifact_id
        );
        assert_eq!(
            reported.sentence, expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            reported.sentence
        );
    }
}

/// RULE 2: a removal addresses an identifier the account holds no ACTION for as that action
/// being absent, not as an association that merely is not stored.
#[tokio::test]
async fn a_removal_naming_an_action_this_account_does_not_hold_is_refused_on_existence() {
    let router = emulator();
    let version = seed_version(&router, "existence-version").await;
    let stored = seed_action(&router, "existence-stored").await;

    // Rows differ along the shape of the identifier nothing answers to — one shaped like a
    // minted action id, one at the modelled minimum length, and one made of the other
    // characters the modelled `Id` pattern `^[a-zA-Z0-9_\-]*$` admits — and along the
    // operation form that carried it.
    for unknown in ["act-zzzzzzzzzzzzz", "a", "act_000-ZZ"] {
        for form in [Form::Single, Form::Batch] {
            let case = format!("{form:?} removal naming {unknown:?}");
            let reported = refusal(
                &router,
                &case,
                form,
                false,
                &version.product_id,
                &version.provisioning_artifact_id,
                unknown,
            )
            .await;
            let expected_code = match form {
                Form::Single => "ResourceNotFoundException",
                Form::Batch => "RESOURCE_NOT_FOUND",
            };
            assert_eq!(
                reported.code, expected_code,
                "case {case:?}: expected the {expected_code} refusal, got {reported:?}"
            );
            let expected = format!("Service action {unknown} not found");
            assert_eq!(
                reported.sentence, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                reported.sentence
            );
        }
    }

    // An identifier that names no action is refused on the ACTION even when the rest of the
    // triple names nothing either: the resources are resolved in the order a stored
    // association is made of them, the action first.
    for form in [Form::Single, Form::Batch] {
        let case = format!("{form:?} removal naming neither an action nor a product");
        let reported = refusal(
            &router,
            &case,
            form,
            false,
            "prod-zzzzzzzzzzzzz",
            "pa-zzzzzzzzzzzzz",
            "act-zzzzzzzzzzzzz",
        )
        .await;
        assert_eq!(
            reported.sentence, "Service action act-zzzzzzzzzzzzz not found",
            "case {case:?}: the action is resolved first, got {:?}",
            reported.sentence
        );
    }

    // The regression guard of the same rule: a STORED action that this version does not
    // carry keeps the not-associated refusal, because the resource exists and it is the
    // association that is absent.
    for form in [Form::Single, Form::Batch] {
        let case = format!("{form:?} removal of a stored action this version does not carry");
        let reported = refusal(
            &router,
            &case,
            form,
            false,
            &version.product_id,
            &version.provisioning_artifact_id,
            &stored,
        )
        .await;
        let expected = format!(
            "Service action {stored} is not associated with product {} and \
             provisioningArtifact {}",
            version.product_id, version.provisioning_artifact_id
        );
        assert_eq!(
            reported.sentence, expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            reported.sentence
        );
    }

    // And the stored action the removals never resolved is untouched: it still reads back,
    // so none of those refusals removed anything.
    let (status, described) = call(&router, "DescribeServiceAction", &json!({"Id": stored})).await;
    assert_eq!(
        status, 200,
        "case \"the stored action survives\": expected 200, got {status} with {described}"
    );
    assert_eq!(
        described["ServiceActionDetail"]["ServiceActionSummary"]["Id"].as_str(),
        Some(stored.as_str()),
        "case \"the stored action survives\": expected the stored action, got {described}"
    );
}
