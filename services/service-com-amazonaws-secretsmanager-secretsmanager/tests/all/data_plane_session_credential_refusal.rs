// SPDX-License-Identifier: CC0-1.0

//! A credential ANOTHER service vended for its own data plane, presented to this service.
//!
//! RULE: a credential a service vends for its OWN data plane — minted for one resource of it,
//! authenticating that service's calls on that resource and nothing else — names no principal
//! of this account, so a request presenting it here fails CREDENTIAL RESOLUTION: it is answered
//! with this service's unknown-credential class (`UnrecognizedClientException`) carrying the
//! fixed sentence AWS's credential-resolution stage produces
//! (`service_common::authentication_refusal::UNRESOLVED_CREDENTIAL_MESSAGE`), at the status
//! this endpoint answers a security token it resolves to nothing with — HTTP 400, which is this
//! endpoint's own answer for that stage — and no secret is read and nothing is written, because
//! what fails precedes every document.
//!
//! The register of such credentials is the tree's one copy
//! (`service_common::data_plane_session_credentials`), written by the service that vends one
//! (S3 Express One Zone's `CreateSession` is the shape) and read by every service a credential
//! can be presented to, so the rows below seed it directly: what this suite pins is the answer
//! THIS endpoint gives such a credential.
//!
//! The rows differ along what the rule generalises over: the data plane the credential was
//! vended for (an object store's Zonal endpoint, a search domain's, this service's own name
//! among them), credentials no vend recorded at all, and the operation the refused request
//! named — an account-wide listing, a read of a secret's value and a MUTATION — so the refusal
//! is shown to land ahead of each of them.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_common::authentication_refusal::UNRESOLVED_CREDENTIAL_MESSAGE;
use service_common::data_plane_session_credentials::{
    DataPlaneSession, DataPlaneSessionCredentials,
};

use crate::identity_based_authorization::{call_as, error_code, error_message, router_with_identity};

/// The class this endpoint answers an access key id that resolves to no credential with, and
/// the status it answers that stage with.
const UNRESOLVED_CREDENTIAL_CODE: &str = "UnrecognizedClientException";
const UNRESOLVED_CREDENTIAL_STATUS: u16 = 400;

/// The authorization denial, which no refused row may be answered: it is what a RESOLVED
/// principal gets for an action its policies do not permit.
const AUTHORIZATION_DENIAL: &str = "AccessDeniedException";

/// RULE: a credential vended for another service's data plane resolves to nobody here, while
/// one vended for this service's own plane and one no vend recorded resolve as they always did.
#[tokio::test]
async fn a_credential_vended_for_another_services_data_plane_resolves_to_nobody() {
    let (router, engine) = router_with_identity();

    // (case, the access key id presented, the signing names the register holds for it and the
    //  resource it is scoped to, whether this endpoint resolves it)
    type Row = (
        &'static str,
        &'static str,
        Option<(&'static [&'static str], &'static str)>,
        bool,
    );
    let rows: [Row; 5] = [
        ("a credential no vend recorded", "AKIAORDINARYACCOUNT01", None, true),
        (
            "an object store's Zonal endpoint, for one directory bucket",
            "EMULATORAKZONALOBJECT",
            Some((&["s3", "s3express"], "example--usw2-az1--x-s3")),
            false,
        ),
        (
            "a search domain's own endpoint",
            "EMULATORAKSEARCHPLANE",
            Some((&["es"], "a-domain")),
            false,
        ),
        (
            "a plane whose names include this service's own",
            "EMULATORAKTHISSERVICE",
            Some((&["secretsmanager"], "a-resource-of-this-service")),
            true,
        ),
        ("a second credential no vend recorded", "AKIAORDINARYACCOUNT02", None, true),
    ];

    {
        let register = engine.state::<DataPlaneSessionCredentials>();
        let mut held = register.lock();
        let now = SystemTime::now();
        for (case, access_key_id, vended_for, _) in rows {
            if let Some((signing_names, scope)) = vended_for {
                assert!(
                    held.remember(
                        access_key_id,
                        DataPlaneSession {
                            signing_names: signing_names
                                .iter()
                                .map(|name| (*name).to_string())
                                .collect(),
                            scope: scope.to_string(),
                            expires_at: now + Duration::from_secs(300),
                        },
                        now,
                    ),
                    "case {case:?}: the register must take the vended credential"
                );
            }
        }
    }

    for (case, access_key_id, _, resolved) in rows {
        let secret = format!("data-plane-credential/{}", access_key_id.to_lowercase());
        // The calls a row presents its credential to: a MUTATION, a read of the value it would
        // have written, and the account-wide listing.
        let calls: [(&str, Value); 3] = [
            (
                "CreateSecret",
                json!({ "Name": secret, "SecretString": "the-stored-value" }),
            ),
            ("GetSecretValue", json!({ "SecretId": secret })),
            ("ListSecrets", json!({})),
        ];
        for (operation, body) in &calls {
            let (status, answered) = call_as(&router, access_key_id, operation, body).await;
            if resolved {
                assert!(
                    (200..300).contains(&status),
                    "case {case:?} on {operation}: expected the call to be served, got {status}: \
                     {answered}"
                );
                continue;
            }
            assert_eq!(
                status, UNRESOLVED_CREDENTIAL_STATUS,
                "case {case:?} on {operation}: expected HTTP {UNRESOLVED_CREDENTIAL_STATUS}, got \
                 {status}: {answered}"
            );
            let code = error_code(&answered);
            assert_eq!(
                code, UNRESOLVED_CREDENTIAL_CODE,
                "case {case:?} on {operation}: expected {UNRESOLVED_CREDENTIAL_CODE}, got \
                 {code:?} in {answered}"
            );
            assert_ne!(
                code, AUTHORIZATION_DENIAL,
                "case {case:?} on {operation}: a credential that resolves to nobody is not an \
                 authorization denial, got {answered}"
            );
            let message = error_message(&answered);
            assert_eq!(
                message, UNRESOLVED_CREDENTIAL_MESSAGE,
                "case {case:?} on {operation}: expected {UNRESOLVED_CREDENTIAL_MESSAGE:?}, got \
                 {message:?}"
            );
        }
    }

    // What each row's MUTATION left behind: a refused request wrote nothing, and a resolved one
    // created the secret it named — read with a credential this endpoint resolves.
    let (status, listed) = call_as(&router, "AKIAORDINARYACCOUNT01", "ListSecrets", &json!({})).await;
    assert_eq!(
        status, 200,
        "case \"the store after the refusals\": ListSecrets must be served, got {status}: {listed}"
    );
    let held: Vec<String> = listed
        .get("SecretList")
        .and_then(Value::as_array)
        .map(|secrets| {
            secrets
                .iter()
                .filter_map(|secret| secret.get("Name").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    for (case, access_key_id, _, resolved) in rows {
        let secret = format!("data-plane-credential/{}", access_key_id.to_lowercase());
        assert_eq!(
            held.contains(&secret),
            resolved,
            "case {case:?}: expected the create to have written the secret only where the \
             credential resolved, got {held:?}"
        );
    }
}
