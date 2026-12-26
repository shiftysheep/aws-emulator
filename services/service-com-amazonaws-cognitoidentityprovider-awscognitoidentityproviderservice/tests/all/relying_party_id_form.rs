// SPDX-License-Identifier: CC0-1.0

//! The form of the relying party a pool's passkey configuration names, over the
//! wire, driven through the router exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`) and read back through
//! the operation that reports the stored configuration.
//!
//! The rule under test: a relying party id is a DOMAIN NAME — the
//! "authentication domain, typically your user pool domain, that passkey
//! providers must use as a relying party (RP) in their configuration"
//! (`WebAuthnConfigurationType.RelyingPartyId` in this service's model), which a
//! ceremony matches against the HOST of the collected origin — so a
//! `WebAuthnConfiguration` whose `RelyingPartyId` carries any character outside
//! the ones a domain name is written with (ASCII letters, digits, the hyphen and
//! the dot, RFC 1035 §2.3.1) is refused `400 InvalidParameterException` and the
//! pool's MFA and passkey configuration is left exactly as it was; a value
//! written as a domain is stored and read back unchanged.
//!
//! The table's rows differ along what the rule generalises over: the characters
//! the value carries (a scheme's `:` and `/`, a path, a query, a port, a space,
//! an underscore, a non-ASCII letter) and the shapes a domain name itself takes
//! (one label, several labels, hyphens, digits and either letter case). Every
//! assertion names the case and reports the value it saw.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::error_wire::{call, error_code, ok, router, REFUSED};

/// The sentence a passkey configuration naming a relying party outside the
/// character set of a domain name is refused with.
const INVALID_CHARACTERS: &str = "RelyingPartyId contains invalid characters";

/// The relying party every row's pool starts from, so a refused call is visible
/// as the configuration still being this one.
const BASELINE_RELYING_PARTY: &str = "example.com";

/// The feature plan the passkey members are configured on (`UserPoolTierType`,
/// `smithy_query(query="shape",shape="UserPoolTierType")`).
const ESSENTIALS: &str = "ESSENTIALS";

/// One row: a `RelyingPartyId` and whether this API stores it.
struct RelyingPartyCase {
    case: &'static str,
    relying_party_id: &'static str,
    stored: bool,
}

/// The table: each row differs along the characters the value carries.
fn relying_party_cases() -> Vec<RelyingPartyCase> {
    vec![
        RelyingPartyCase {
            case: "a two-label domain",
            relying_party_id: "example.com",
            stored: true,
        },
        RelyingPartyCase {
            case: "a subdomain of it",
            relying_party_id: "auth.example.com",
            stored: true,
        },
        RelyingPartyCase {
            case: "labels carrying digits and hyphens",
            relying_party_id: "auth-01.pool-9.example.co.uk",
            stored: true,
        },
        RelyingPartyCase {
            case: "a single label",
            relying_party_id: "localhost",
            stored: true,
        },
        RelyingPartyCase {
            case: "a domain in upper case, which a name comparison folds",
            relying_party_id: "EXAMPLE.COM",
            stored: true,
        },
        RelyingPartyCase {
            case: "a URL: a scheme and a path around the domain",
            relying_party_id: "https://example.com/path",
            stored: false,
        },
        RelyingPartyCase {
            case: "a scheme alone",
            relying_party_id: "https://example.com",
            stored: false,
        },
        RelyingPartyCase {
            case: "a path alone",
            relying_party_id: "example.com/path",
            stored: false,
        },
        RelyingPartyCase {
            case: "a port",
            relying_party_id: "example.com:8443",
            stored: false,
        },
        RelyingPartyCase {
            case: "a query",
            relying_party_id: "example.com?tenant=one",
            stored: false,
        },
        RelyingPartyCase {
            case: "a space inside the name",
            relying_party_id: "exam ple.com",
            stored: false,
        },
        RelyingPartyCase {
            case: "a trailing space",
            relying_party_id: "example.com ",
            stored: false,
        },
        RelyingPartyCase {
            case: "an underscore, which no domain label carries",
            relying_party_id: "exam_ple.com",
            stored: false,
        },
        RelyingPartyCase {
            case: "a non-ASCII letter",
            relying_party_id: "exámple.com",
            stored: false,
        },
        RelyingPartyCase {
            case: "a wildcard label",
            relying_party_id: "*.example.com",
            stored: false,
        },
    ]
}

/// The MFA and passkey configuration a request sets, naming `relying_party_id`
/// as the relying party.
fn mfa_configuration(relying_party_id: &str) -> Value {
    json!({
        "MfaConfiguration": "OPTIONAL",
        "SoftwareTokenMfaConfiguration": { "Enabled": true },
        "WebAuthnConfiguration": {
            "RelyingPartyId": relying_party_id,
            "UserVerification": "preferred",
        },
    })
}

/// The relying party `GetUserPoolMfaConfig` reports for the pool `user_pool_id`.
async fn stored_relying_party(router: &MultiServiceRouter, user_pool_id: &str) -> Value {
    ok(
        router,
        "GetUserPoolMfaConfig",
        &json!({ "UserPoolId": user_pool_id }),
    )
    .await["WebAuthnConfiguration"]["RelyingPartyId"]
        .clone()
}

#[tokio::test]
async fn a_relying_party_id_is_a_domain_name_and_anything_else_is_refused() {
    let router = router();
    let created = ok(
        &router,
        "CreateUserPool",
        &json!({ "PoolName": "relying-party-form", "UserPoolTier": ESSENTIALS }),
    )
    .await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .expect("a minted pool id")
        .to_string();

    for case in relying_party_cases() {
        let label = case.case;
        // Every row starts from the same stored configuration, so what a refusal
        // left behind is this baseline rather than the previous row's value.
        ok(
            &router,
            "SetUserPoolMfaConfig",
            &{
                let mut body = mfa_configuration(BASELINE_RELYING_PARTY);
                body["UserPoolId"] = json!(user_pool_id);
                body
            },
        )
        .await;

        let mut body = mfa_configuration(case.relying_party_id);
        body["UserPoolId"] = json!(user_pool_id);
        let answered = call(&router, "SetUserPoolMfaConfig", &body).await;

        if case.stored {
            assert_eq!(
                answered.status, 200,
                "case {label:?}: SetUserPoolMfaConfig must store {:?}, got {} with {}",
                case.relying_party_id, answered.status, answered.payload
            );
            // What the call answered is what a later read reports.
            assert_eq!(
                answered.payload["WebAuthnConfiguration"]["RelyingPartyId"],
                json!(case.relying_party_id),
                "case {label:?}: expected the answer to echo {:?}, got {}",
                case.relying_party_id,
                answered.payload
            );
            let read_back = stored_relying_party(&router, &user_pool_id).await;
            assert_eq!(
                read_back,
                json!(case.relying_party_id),
                "case {label:?}: expected the stored relying party to be {:?}, got {read_back}",
                case.relying_party_id
            );
        } else {
            assert_eq!(
                (
                    answered.status,
                    error_code(&answered.payload),
                    answered.payload["message"].as_str().unwrap_or("<none>")
                ),
                (REFUSED, "InvalidParameterException", INVALID_CHARACTERS),
                "case {label:?}: expected a refusal of {:?}, got {} with {}",
                case.relying_party_id,
                answered.status,
                answered.payload
            );
            // The refused call stored nothing: the pool still carries the
            // baseline relying party.
            let read_back = stored_relying_party(&router, &user_pool_id).await;
            assert_eq!(
                read_back,
                json!(BASELINE_RELYING_PARTY),
                "case {label:?}: a refused call leaves the configuration as it was, got \
                 {read_back}"
            );
        }
    }
}
