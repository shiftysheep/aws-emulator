// SPDX-License-Identifier: CC0-1.0

//! A credential ANOTHER service vended for its own data plane, presented to this service.
//!
//! RULE: a credential a service vends for its OWN data plane — minted for one resource of it,
//! authenticating that service's calls on that resource and nothing else — names no principal
//! of this account, so a request presenting it here fails CREDENTIAL RESOLUTION: it is answered
//! with this service's unknown-credential class (`InvalidClientTokenId`, HTTP 403) carrying the
//! fixed sentence AWS's credential-resolution stage produces
//! (`service_common::authentication_refusal::UNRESOLVED_CREDENTIAL_MESSAGE`), and nothing of
//! the account is reported — not even to a read that names nothing, because what fails precedes
//! every document.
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
//! named — an account-wide read and a MUTATION, so the refusal is shown to land ahead of both.

use std::time::{Duration, SystemTime};

use service_common::authentication_refusal::UNRESOLVED_CREDENTIAL_MESSAGE;
use service_common::data_plane_session_credentials::{
    DataPlaneSession, DataPlaneSessionCredentials,
};

use crate::user_lifecycle::{call_signed_by, element, elements, router_with_engine};

/// The class this service answers an access key id that resolves to no credential with, and the
/// status every authentication refusal of its envelope carries.
const UNRESOLVED_CREDENTIAL_CODE: &str = "InvalidClientTokenId";
const UNRESOLVED_CREDENTIAL_STATUS: u16 = 403;

/// The authorization denial, which no refused row may be answered: it is what a RESOLVED
/// principal gets for an action its policies do not permit.
const AUTHORIZATION_DENIAL: &str = "AccessDenied";

/// The user a MUTATION row names, a name per row so two served rows never create one twice:
/// what the rule is about is the credential, and a repeat create of one name would be refused
/// for the name instead.
const REFUSED_USER: &str = "data-plane-credential-refusal";

/// The user the row presenting `access_key_id` creates.
fn user_of(access_key_id: &str) -> String {
    format!("{REFUSED_USER}-{}", access_key_id.to_lowercase())
}

/// RULE: a credential vended for another service's data plane resolves to nobody here, while
/// one vended for this service's own plane and one no vend recorded resolve as they always did.
#[tokio::test]
async fn a_credential_vended_for_another_services_data_plane_resolves_to_nobody() {
    let (router, engine) = router_with_engine();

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
            Some((&["iam"], "a-resource-of-this-service")),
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
        let user = user_of(access_key_id);
        // The calls a row presents its credential to: an account-wide read that names nothing,
        // and a MUTATION, so the refusal is shown to land ahead of both.
        let calls: [(&str, Vec<(&str, &str)>); 2] = [
            ("ListUsers", Vec::new()),
            ("CreateUser", vec![("UserName", user.as_str())]),
        ];
        for (action, params) in &calls {
            let (status, body) = call_signed_by(&router, Some(access_key_id), action, params).await;
            if resolved {
                assert!(
                    (200..300).contains(&status),
                    "case {case:?} on {action}: expected the call to be served, got {status}: \
                     {body}"
                );
                continue;
            }
            assert_eq!(
                status, UNRESOLVED_CREDENTIAL_STATUS,
                "case {case:?} on {action}: expected HTTP {UNRESOLVED_CREDENTIAL_STATUS}, got \
                 {status}: {body}"
            );
            let code = element(&body, "Code");
            assert_eq!(
                code, UNRESOLVED_CREDENTIAL_CODE,
                "case {case:?} on {action}: expected {UNRESOLVED_CREDENTIAL_CODE}, got {code:?} \
                 in {body}"
            );
            assert_ne!(
                code, AUTHORIZATION_DENIAL,
                "case {case:?} on {action}: a credential that resolves to nobody is not an \
                 authorization denial, got {body}"
            );
            let message = element(&body, "Message");
            assert_eq!(
                message, UNRESOLVED_CREDENTIAL_MESSAGE,
                "case {case:?} on {action}: expected {UNRESOLVED_CREDENTIAL_MESSAGE:?}, got \
                 {message:?}"
            );
            // The refusal names the request the way every other error of this service does, so a
            // client correlates it.
            assert_eq!(
                elements(&body, "RequestId").len(),
                1,
                "case {case:?} on {action}: the refusal must name the request it answers, got \
                 {body}"
            );
        }
    }

    // What each row's MUTATION left behind: a refused request wrote nothing, and a resolved one
    // created the user it named — read with a credential this endpoint resolves.
    let (status, listed) = call_signed_by(&router, Some("AKIAORDINARYACCOUNT01"), "ListUsers", &[])
        .await;
    assert_eq!(
        status, 200,
        "case \"the store after the refusals\": ListUsers must be served, got {status}: {listed}"
    );
    let held = elements(&listed, "UserName");
    for (case, access_key_id, _, resolved) in rows {
        assert_eq!(
            held.contains(&user_of(access_key_id)),
            resolved,
            "case {case:?}: expected the create to have written the user only where the \
             credential resolved, got {held:?}"
        );
    }
}
