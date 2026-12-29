// SPDX-License-Identifier: CC0-1.0

//! A credential ANOTHER service vended for its own data plane, presented to this service.
//!
//! RULE: a credential a service vends for its OWN data plane — minted for one resource of it,
//! authenticating that service's calls on that resource and nothing else — is not a session of
//! this service and names no principal of the account, so a request presenting it here fails
//! CREDENTIAL RESOLUTION: it is answered with this service's unresolved-credential class
//! (`InvalidClientTokenId`, HTTP 403) and the fixed sentence AWS's credential-resolution stage
//! produces (`service_common::authentication_refusal::UNRESOLVED_CREDENTIAL_MESSAGE`), and
//! nothing about a caller is reported — not even for the operation that needs no permissions
//! at all, because what fails precedes every document.
//!
//! The register of such credentials is the tree's one copy
//! (`service_common::data_plane_session_credentials`), written by the service that vends one
//! (S3 Express One Zone's `CreateSession` is the shape) and read by every service a credential
//! can be presented to, so the rows below seed it directly: what this suite pins is the answer
//! THIS endpoint gives such a credential, and the S3 crate's own suite pins that a vend records
//! one.
//!
//! The rows differ along what the rule generalises over: the data plane the credential was
//! vended for (an object store's Zonal endpoint, a search domain's, this service's own name
//! among them), the signing-name spelling the record carries, and credentials no vend recorded
//! at all. A credential that is served opens and closes the table, so each refusal is shown
//! against one the endpoint answers immediately before and after it.

use service_common::authentication_refusal::UNRESOLVED_CREDENTIAL_MESSAGE;
use service_common::data_plane_session_credentials::{
    DataPlaneSession, DataPlaneSessionCredentials,
};
use std::time::{Duration, SystemTime};

use super::sts_sessions::{call, element, emulator, member};

/// The one call every row makes: the operation whose model lists no error of its own, so
/// everything a row observes is this service's own credential resolution.
const CALL: &str = "GetCallerIdentity";

/// This service's class for an access key id that resolves to no credential, and the status
/// every authentication refusal of its envelope carries.
const UNRESOLVED_CREDENTIAL_CODE: &str = "InvalidClientTokenId";
const UNRESOLVED_CREDENTIAL_STATUS: u16 = 403;

/// The authorization denial, which no row may be answered: it is what a RESOLVED principal
/// gets for an action its policies do not permit, and none of these requests ever named a
/// principal whose policies could be read.
const AUTHORIZATION_DENIAL: &str = "AccessDenied";

/// One row: the credential the request presents, the record (if any) the register holds for
/// it, and whether this endpoint resolves it.
struct Row {
    case: &'static str,
    access_key_id: &'static str,
    /// The signing names the record names, and the resource it is scoped to — `None` for a
    /// credential the register holds no record of.
    vended_for: Option<(&'static [&'static str], &'static str)>,
    resolved: bool,
}

/// RULE: a credential vended for another service's data plane resolves to nobody here, while
/// one vended for this service's own plane and one no vend recorded resolve as they always did.
#[tokio::test]
async fn a_credential_vended_for_another_services_data_plane_resolves_to_nobody() {
    let (router, engine) = emulator();

    let rows: [Row; 7] = [
        Row {
            case: "a credential no vend recorded",
            access_key_id: "AKIAORDINARYACCOUNT01",
            vended_for: None,
            resolved: true,
        },
        Row {
            case: "an object store's Zonal endpoint, for one directory bucket",
            access_key_id: "EMULATORAKZONALOBJECT",
            vended_for: Some((&["s3", "s3express"], "example--usw2-az1--x-s3")),
            resolved: false,
        },
        Row {
            case: "that plane's name spelled differently",
            access_key_id: "EMULATORAKZONALSPELT0",
            vended_for: Some((&["S3", "S3Express"], "example--use1-az4--x-s3")),
            resolved: false,
        },
        Row {
            case: "a search domain's own endpoint",
            access_key_id: "EMULATORAKSEARCHPLANE",
            vended_for: Some((&["es"], "a-domain")),
            resolved: false,
        },
        Row {
            case: "a plane that names several services, none of them this one",
            access_key_id: "EMULATORAKMANYPLANES0",
            vended_for: Some((&["s3", "s3express", "es", "kafka"], "a-resource")),
            resolved: false,
        },
        Row {
            case: "a plane whose names include this service's own",
            access_key_id: "EMULATORAKTHISSERVICE",
            vended_for: Some((&["sts"], "a-session-of-this-service")),
            resolved: true,
        },
        Row {
            case: "a second credential no vend recorded",
            access_key_id: "AKIAORDINARYACCOUNT02",
            vended_for: None,
            resolved: true,
        },
    ];

    // The register is seeded once, with every record the table names: it is the one place a
    // service deciding a request reads such a credential from.
    {
        let register = engine.state::<DataPlaneSessionCredentials>();
        let mut held = register.lock();
        let now = SystemTime::now();
        for row in &rows {
            if let Some((signing_names, scope)) = row.vended_for {
                assert!(
                    held.remember(
                        row.access_key_id,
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
                    "case {:?}: the register must take the vended credential",
                    row.case
                );
            }
        }
    }

    for row in &rows {
        let (status, body) = call(&router, row.access_key_id, CALL, &[]).await;
        let case = row.case;
        if row.resolved {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the caller's identity with HTTP 200, got {status}: \
                 {body}"
            );
            let arn = member(case, &body, "Arn");
            assert!(
                arn.starts_with("arn:aws:iam::"),
                "case {case:?}: expected an IAM principal ARN, got {arn:?}"
            );
            assert!(
                element(&body, "Account").is_some_and(|account| !account.is_empty()),
                "case {case:?}: expected the account to be reported, got {body}"
            );
            continue;
        }
        assert_eq!(
            status, UNRESOLVED_CREDENTIAL_STATUS,
            "case {case:?}: expected HTTP {UNRESOLVED_CREDENTIAL_STATUS}, got {status}: {body}"
        );
        let code = member(case, &body, "Code");
        assert_eq!(
            code, UNRESOLVED_CREDENTIAL_CODE,
            "case {case:?}: expected {UNRESOLVED_CREDENTIAL_CODE}, got {code:?} in {body}"
        );
        assert_ne!(
            code, AUTHORIZATION_DENIAL,
            "case {case:?}: a credential that resolves to nobody is not an authorization \
             denial, got {body}"
        );
        let message = member(case, &body, "Message");
        assert_eq!(
            message, UNRESOLVED_CREDENTIAL_MESSAGE,
            "case {case:?}: expected {UNRESOLVED_CREDENTIAL_MESSAGE:?}, got {message:?}"
        );
        // Nothing about a caller: the refusal precedes every document, so there is no identity
        // to report.
        for absent in ["Arn", "Account", "UserId"] {
            assert!(
                element(&body, absent).is_none(),
                "case {case:?}: a refused request must report no {absent}, got {body}"
            );
        }
    }

    // The refusal is a READ: the register still holds exactly what was seeded, so a refused
    // request changes nothing a later caller sees — and the credentials that resolved before
    // the refusals resolve after them too, which the rows that close the table showed.
    let register = engine.state::<DataPlaneSessionCredentials>();
    let held = register.lock();
    for row in &rows {
        assert_eq!(
            held.session(row.access_key_id).is_some(),
            row.vended_for.is_some(),
            "case {:?}: expected the register to hold its record unchanged, got {:?}",
            row.case,
            held.session(row.access_key_id)
        );
    }
}
