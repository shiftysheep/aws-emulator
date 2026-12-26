// SPDX-License-Identifier: CC0-1.0

//! What an UNLINK that takes an identity's LAST login leaves behind, over the developer
//! surface that detaches one.
//!
//! RULE: an identity is never deleted by an unlink — "removing the last linked login will make
//! this identity inaccessible" (`smithy_query(query="doc",shape="UnlinkIdentity")`) — and an
//! identity an unlink left linked to NOTHING is a DISABLED one: every read of it projects the
//! fixed sentinel in place of the providers that were taken off it, nothing resolves to it any
//! more, so the developer user it stood for is "considered [a] new [identity] next time [it is]
//! seen" (`smithy_query(query="doc",shape="UnlinkDeveloperIdentity")`) and signs in to a NEW
//! identity, while the old one vends nothing. It holds whichever unlink removed that last login
//! — the developer one or the public-provider one — because what the rule is about is the
//! identity being left reachable through no login at all.
//!
//! The rows differ along what the rule generalises over: what the identity was reached through
//! before (one developer user identifier, two of them, a developer identifier beside a
//! public-provider login), which call takes the last login off it, in which order the logins
//! are removed, and whether a later call NAMES the disabled id and what it presents beside it.
//!
//! The harness is `identity_pool_flow`'s: one shared engine behind the same
//! `MultiServiceRouter` the production router builds.

use serde_json::{json, Value};

use crate::developer_identity_tokens::{pool_with_developer_provider, token_request};
use crate::identity_pool_flow::Emulator;

/// The operation that detaches a developer login.
const UNLINK_DEVELOPER: &str = "UnlinkDeveloperIdentity";

/// The pool's own developer provider, and a public provider of it the rows present a login of
/// beside the developer one (one of the names `GetId$Logins` publishes).
const DEVELOPER_PROVIDER: &str = "login.example.app";
const PUBLIC_PROVIDER: &str = "graph.facebook.com";

/// The sentinel a read of an identity an unlink left linked to nothing opens its `Logins` list
/// with (`crate::state::DISABLED_LOGIN_PROJECTION`), spelled as a literal so the wire-visible
/// projection is pinned by the test rather than read back out of the crate.
const DISABLED: &str = "DISABLED";

/// The status every refusal of this service travels with.
const REFUSED_STATUS: u16 = 400;

/// The provider names one identity's read reports.
async fn described_logins(emulator: &Emulator, case: &str, identity_id: &str) -> Vec<String> {
    let described = emulator
        .ok("DescribeIdentity", &json!({"IdentityId": identity_id}))
        .await;
    described["Logins"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: a description carries a Logins list: {described}"))
        .iter()
        .map(|login| login.as_str().unwrap_or_default().to_string())
        .collect()
}

/// The same list, as the descriptions `ListIdentities` pages report it for that identity.
async fn listed_logins(emulator: &Emulator, case: &str, pool_id: &str, identity_id: &str) -> Vec<String> {
    let listed = emulator
        .ok(
            "ListIdentities",
            &json!({"IdentityPoolId": pool_id, "MaxResults": 60}),
        )
        .await;
    let identities = listed["Identities"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: a listing carries Identities: {listed}"))
        .clone();
    identities
        .iter()
        .find(|identity| identity["IdentityId"] == json!(identity_id))
        .map(|identity| {
            identity["Logins"]
                .as_array()
                .map(|logins| {
                    logins
                        .iter()
                        .map(|login| login.as_str().unwrap_or_default().to_string())
                        .collect()
                })
                .unwrap_or_default()
        })
        .unwrap_or_else(|| panic!("case {case:?}: the listing still reports {identity_id}"))
}

/// Register one developer user of the pool, with the public logins the row presents beside the
/// developer one, and answer the identity it is registered under.
async fn registered(
    emulator: &Emulator,
    case: &str,
    pool_id: &str,
    identifier: &str,
    beside: &[(&str, &str)],
) -> String {
    let mut logins: Vec<(&str, &str)> = vec![(DEVELOPER_PROVIDER, identifier)];
    logins.extend(beside.iter().copied());
    let minted = emulator
        .ok(MINT, &token_request(pool_id, &logins, None, None))
        .await;
    minted["IdentityId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the mint answers an IdentityId: {minted}"))
        .to_string()
}

/// The operation that registers a developer user.
const MINT: &str = "GetOpenIdTokenForDeveloperIdentity";

/// Detach one developer user identifier of `identity_id`.
async fn unlink_developer(emulator: &Emulator, pool_id: &str, identity_id: &str, identifier: &str) {
    emulator
        .ok(
            UNLINK_DEVELOPER,
            &json!({
                "IdentityPoolId": pool_id,
                "IdentityId": identity_id,
                "DeveloperProviderName": DEVELOPER_PROVIDER,
                "DeveloperUserIdentifier": identifier,
            }),
        )
        .await;
}

/// RULE: the identity an unlink leaves linked to nothing reads as DISABLED, vends nothing, and
/// the developer user it stood for signs in to a NEW identity.
#[tokio::test]
async fn an_unlink_that_takes_the_last_login_leaves_the_identity_disabled() {
    let emulator = Emulator::new();
    let pool_id =
        pool_with_developer_provider(&emulator, "developer-unlink-disables", Some(DEVELOPER_PROVIDER))
            .await;

    // (case, the identifier registered, the public logins presented beside it, the identifiers
    // the unlink detaches, whether the public logins are unlinked too)
    type Row<'a> = (&'a str, &'a str, Vec<(&'a str, &'a str)>, bool);
    let rows: Vec<Row<'_>> = vec![
        ("the developer login alone", "the-solo-user", vec![], false),
        (
            "a developer login beside a public provider's, both removed",
            "the-federated-user",
            vec![(PUBLIC_PROVIDER, "an-oauth-access-token")],
            true,
        ),
    ];

    for (case, identifier, beside, unlink_public) in &rows {
        let identity_id = registered(&emulator, case, &pool_id, identifier, beside).await;
        // Before the unlink the identity is reached through the logins it was registered with,
        // so the projection below is the unlink's own doing.
        let before = described_logins(&emulator, case, &identity_id).await;
        assert!(
            !before.contains(&DISABLED.to_string()),
            "case {case:?}: the identity reads as linked before the unlink, got {before:?}"
        );

        unlink_developer(&emulator, &pool_id, &identity_id, identifier).await;
        if *unlink_public {
            emulator
                .ok(
                    "UnlinkIdentity",
                    &json!({
                        "IdentityId": &identity_id,
                        "Logins": {PUBLIC_PROVIDER: beside[0].1},
                        "LoginsToRemove": [PUBLIC_PROVIDER],
                    }),
                )
                .await;
        }

        // Every read of the identity projects the sentinel in place of the providers taken off
        // it, and the identity is still stored.
        assert_eq!(
            described_logins(&emulator, case, &identity_id).await,
            vec![DISABLED.to_string()],
            "case {case:?}: an identity left linked to nothing projects the sentinel"
        );
        assert_eq!(
            listed_logins(&emulator, case, &pool_id, &identity_id).await,
            vec![DISABLED.to_string()],
            "case {case:?}: the listing projects it the same way"
        );

        // The old identity vends nothing: the basic flow's mint and the credential exchange are
        // both refused for it, there being no login of it left to present.
        for (operation, request) in [
            (
                "GetOpenIdToken",
                json!({"IdentityId": &identity_id, "Logins": {}}),
            ),
            (
                "GetCredentialsForIdentity",
                json!({"IdentityId": &identity_id}),
            ),
        ] {
            let (status, body) = emulator.call(operation, &request).await;
            assert_eq!(
                status, REFUSED_STATUS,
                "case {case:?}: {operation} vends nothing for a disabled identity, got {status} \
                 with {body}"
            );
            assert!(
                body.get("Token").is_none() && body.get("Credentials").is_none(),
                "case {case:?}: {operation} hands back nothing, got {body}"
            );
        }

        // And the developer user it stood for is seen as new: the same identifier signs in to a
        // DIFFERENT identity, which is the one the pool resolves it to from here on.
        let signed_in_again = registered(&emulator, case, &pool_id, identifier, &[]).await;
        assert_ne!(
            signed_in_again, identity_id,
            "case {case:?}: an unlinked developer user is seen as a new identity"
        );
        let resolved = emulator
            .ok(
                "LookupDeveloperIdentity",
                &json!({"IdentityPoolId": &pool_id, "DeveloperUserIdentifier": identifier}),
            )
            .await;
        assert_eq!(
            resolved["IdentityId"],
            json!(signed_in_again),
            "case {case:?}: the identifier resolves to the identity it was registered in, got \
             {resolved}"
        );
    }
}

/// RULE: an identity an unlink left linked to nothing is INACCESSIBLE: nothing is linked into
/// it again, and the developer user it stood for is one the pool has registered nothing against,
/// so a call NAMING that identity and presenting such a user is served as the call naming no
/// identity it is — the user is registered in a NEW identity and the disabled record is left
/// exactly as the unlink left it. Where the identifier presented is one the pool has registered
/// under ANOTHER identity, the call presents a login of that other account and none of the
/// identity it named, which is the authorization failure it is.
#[tokio::test]
async fn naming_the_disabled_identity_registers_the_user_in_a_new_identity() {
    let emulator = Emulator::new();
    let pool_id = pool_with_developer_provider(
        &emulator,
        "developer-unlink-naming",
        Some(DEVELOPER_PROVIDER),
    )
    .await;

    let case = "the identity the unlink disabled, named again";
    let identifier = "the-signing-in-again-backend-user";
    let disabled = registered(&emulator, case, &pool_id, identifier, &[]).await;
    unlink_developer(&emulator, &pool_id, &disabled, identifier).await;

    // (case, the identifier presented beside the disabled id, the identity owed — `None` for a
    // row that owes a refusal)
    let other_user = "another-backend-user";
    let other_identity = registered(&emulator, case, &pool_id, other_user, &[]).await;
    let rows: Vec<(&str, &str, Option<&str>)> = vec![
        (
            "an identifier the pool has registered under another identity",
            other_user,
            Some(other_identity.as_str()),
        ),
        (
            "the identifier the unlink detached, registered nowhere now",
            identifier,
            None,
        ),
        (
            "an identifier the pool has never registered",
            "a-brand-new-backend-user",
            None,
        ),
    ];

    for (row, identifier, owed) in &rows {
        let (status, body) = emulator
            .call(
                MINT,
                &token_request(
                    &pool_id,
                    &[(DEVELOPER_PROVIDER, identifier)],
                    Some(disabled.as_str()),
                    None,
                ),
            )
            .await;
        match owed {
            // An identifier of another account: the call presents a login of that account and
            // none of the identity it named, which is the authorization failure every
            // login-authorized call of this service answers in one sentence.
            Some(other) => {
                assert_eq!(
                    status, REFUSED_STATUS,
                    "case {row:?}: expected HTTP {REFUSED_STATUS}, got {status} with {body}"
                );
                assert_eq!(
                    body["message"].as_str().unwrap_or_default(),
                    "Logins don't match. Please include at least one valid login for this \
                     identity or identity pool.",
                    "case {row:?}: expected the logins-mismatch sentence, got {body}"
                );
                assert_eq!(
                    emulator
                        .ok(
                            "LookupDeveloperIdentity",
                            &json!({
                                "IdentityPoolId": &pool_id,
                                "DeveloperUserIdentifier": identifier,
                            }),
                        )
                        .await["IdentityId"],
                    json!(other),
                    "case {row:?}: the refusal left the registration where it was"
                );
                // And the refusal left the disabled record exactly as the unlink left it.
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {row:?}: a user the pool has registered nowhere is registered in a new \
                     identity, got {status} with {body}"
                );
                let answered = body["IdentityId"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {row:?}: a served mint answers an IdentityId: {body}"));
                assert_ne!(
                    answered, disabled,
                    "case {row:?}: nothing is linked into the identity the unlink disabled"
                );
            }
        }
        // Whatever the row asked for, the disabled record is left exactly as the unlink left it.
        assert_eq!(
            described_logins(&emulator, row, &disabled).await,
            vec![DISABLED.to_string()],
            "case {row:?}: the disabled identity is left as the unlink left it"
        );
    }
}

/// RULE, the boundary: an unlink that leaves a login behind leaves the identity LINKED, so the
/// sentinel is the state of an identity nothing reaches rather than the mark of an unlink.
#[tokio::test]
async fn an_unlink_that_leaves_a_login_behind_leaves_the_identity_linked() {
    let emulator = Emulator::new();
    let pool_id = pool_with_developer_provider(
        &emulator,
        "developer-unlink-keeps-logins",
        Some(DEVELOPER_PROVIDER),
    )
    .await;

    // Two of the backend's users on one identity, so one unlink leaves the other registered:
    // the state the service's own join leaves an identity in
    // ([`crate::identity_pool_flow::Emulator::register_developer_user_identifier`]).
    let case = "two developer user identifiers, one unlinked";
    let identity_id = registered(&emulator, case, &pool_id, "the-first-user", &[]).await;
    emulator.register_developer_user_identifier(
        &pool_id,
        DEVELOPER_PROVIDER,
        "the-second-user",
        &identity_id,
    );
    unlink_developer(&emulator, &pool_id, &identity_id, "the-first-user").await;
    assert_eq!(
        described_logins(&emulator, case, &identity_id).await,
        vec![DEVELOPER_PROVIDER.to_string()],
        "case {case:?}: an identity an identifier is still registered against stays linked"
    );

    // And the identifier that is left still resolves to it.
    let resolved: Value = emulator
        .ok(
            "LookupDeveloperIdentity",
            &json!({"IdentityPoolId": &pool_id, "DeveloperUserIdentifier": "the-second-user"}),
        )
        .await;
    assert_eq!(
        resolved["IdentityId"],
        json!(identity_id),
        "case {case:?}: the identifier the unlink did not name still resolves, got {resolved}"
    );

    // The other order, over a public-provider login: the developer identifier goes and the
    // public one stays, so the identity is reached through that provider still.
    let case = "a public-provider login left behind";
    let federated = registered(
        &emulator,
        case,
        &pool_id,
        "the-federated-user",
        &[(PUBLIC_PROVIDER, "another-oauth-access-token")],
    )
    .await;
    unlink_developer(&emulator, &pool_id, &federated, "the-federated-user").await;
    assert_eq!(
        described_logins(&emulator, case, &federated).await,
        vec![PUBLIC_PROVIDER.to_string()],
        "case {case:?}: the provider the unlink did not name is still linked"
    );
}
