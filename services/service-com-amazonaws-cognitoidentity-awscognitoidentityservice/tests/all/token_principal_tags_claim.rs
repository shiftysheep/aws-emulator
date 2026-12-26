// SPDX-License-Identifier: CC0-1.0

//! The PRINCIPAL TAGS a minted OpenID Connect token of this service states.
//!
//! RULE: the principal tags an issue of a token carries are stated in that token, under the
//! AWS-namespaced tags claim, as the one member `principal_tags` holding a map of tag id to the
//! LIST of values held under it — and each issue states exactly the tags THAT issue carries,
//! an issue carrying none stating the claim not at all. The tags of an issue are the
//! `PrincipalTags` the developer-identity mint was asked for ("the principal tags that you want
//! to associate with the minted token",
//! `smithy_query(query="doc",shape="GetOpenIdTokenForDeveloperIdentityInput",member="PrincipalTags")`,
//! a map of `PrincipalTagID` (`length 1..128`) to `PrincipalTagValue` (`length 1..256`),
//! `smithy_query(query="shape",shape="PrincipalTags")`), and for the basic flow's mint the
//! pairs the POOL maps for the provider the presented login was made under
//! (`SetPrincipalTagAttributeMap`), read out of that login's own claims.
//!
//! Why it matters: those tags are what the `sts:AssumeRoleWithWebIdentity` exchange of such a
//! token attaches as the session's tags, so every `aws:PrincipalTag/<id>`-conditioned policy a
//! session derived from the token is decided by reads them out of the token itself.
//!
//! The rows differ along what the rule generalises over: how many tags one issue carries (none,
//! one, two, three), the LENGTH of a tag id and of a tag value at each published bound of their
//! modelled ranges (and one past the value's maximum, which the length rule refuses), the shape
//! of the values (ASCII, spaces and punctuation, non-ASCII), successive issues of the SAME
//! identity carrying different tags, and the OPERATION that mints the token.
//!
//! The harness is `identity_pool_flow`'s: one shared engine behind the same
//! `MultiServiceRouter` the production router builds.

use serde_json::{json, Map, Value};

use crate::developer_identity_tokens::{jws_header_and_claims, pool_with_developer_provider};
use crate::identity_pool_flow::{error_code, Emulator};
use crate::mapped_role_resolution::identity_token;

/// The operation whose request carries the tags.
const MINT: &str = "GetOpenIdTokenForDeveloperIdentity";

/// The claim a token states its principal tags under, spelled as a literal so the wire-visible
/// name is pinned by the test rather than read back out of the crate.
const TAGS_CLAIM: &str = "https://aws.amazon.com/tags";

/// The one member that claim's value holds.
const TAGS_CLAIM_MEMBER: &str = "principal_tags";

/// The pool's own developer provider, the "domain" its back end's users are registered under.
const DEVELOPER_PROVIDER: &str = "login.example.backend";

/// The published bounds of the two shapes a `PrincipalTags` entry is made of
/// (`smithy_query(query="shape",shape="PrincipalTags")`: key `PrincipalTagID @length 1..128`,
/// value `PrincipalTagValue @length 1..256`).
const MIN_TAG_ID_LEN: usize = 1;
const MAX_TAG_ID_LEN: usize = 128;
const MIN_TAG_VALUE_LEN: usize = 1;
const MAX_TAG_VALUE_LEN: usize = 256;

/// The status every refusal of this service travels with, whatever `@httpError` the shape it
/// answers is annotated with (`crate::service` owns that rule).
const REFUSED_STATUS: u16 = 400;

/// The `Logins` provider name of the Amazon Cognito user pool the mapped-attribute pool trusts
/// (`cognito-idp.<region>.amazonaws.com/<UserPoolId>`,
/// `smithy_query(query="doc",shape="GetIdInput",member="Logins")`), and the app client its id
/// tokens are issued to.
const USER_POOL_PROVIDER: &str = "cognito-idp.us-east-1.amazonaws.com/us-east-1_tagclaim1";
const CLIENT_ID: &str = "tagclaimclient";

/// The `GetOpenIdTokenForDeveloperIdentity` request for one issue: the developer user
/// identifier, and the `PrincipalTags` the row asks for (sent only when the row names any, so a
/// row with none exercises the member's absence).
fn mint_request(pool_id: &str, identifier: &str, tags: &[(&str, &str)]) -> Value {
    let mut request = json!({
        "IdentityPoolId": pool_id,
        "Logins": {DEVELOPER_PROVIDER: identifier},
    });
    if !tags.is_empty() {
        let asked: Map<String, Value> = tags
            .iter()
            .map(|(id, value)| ((*id).to_string(), json!(value)))
            .collect();
        request["PrincipalTags"] = Value::Object(asked);
    }
    request
}

/// The tags claim `tags` owes a token: the member holding one list per tag id, and `None` for an
/// issue carrying no tag at all — such a token states the claim nowhere.
fn owed_claim(tags: &[(&str, &str)]) -> Option<Value> {
    if tags.is_empty() {
        return None;
    }
    let stated: Map<String, Value> = tags
        .iter()
        .map(|(id, value)| ((*id).to_string(), json!([value])))
        .collect();
    Some(json!({ TAGS_CLAIM_MEMBER: Value::Object(stated) }))
}

/// The tags claim the token `token` states, read out of the token itself (its form and its
/// signature asserted by the shared reading).
fn stated_claim(case: &str, token: &str) -> Option<Value> {
    let (_, claims) = jws_header_and_claims(case, token);
    claims.get(TAGS_CLAIM).cloned()
}

/// Mint one token, insisting the call was served, and answer it with the identity it names.
async fn minted(emulator: &Emulator, case: &str, request: &Value) -> (String, String) {
    let (status, body) = emulator.call(MINT, request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the mint is served, got {status} with {body}"
    );
    let identity_id = body["IdentityId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a served mint answers an IdentityId: {body}"))
        .to_string();
    let token = body["Token"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a served mint answers a Token: {body}"))
        .to_string();
    (identity_id, token)
}

/// RULE: each issue of a developer-identity token states exactly the principal tags that issue
/// asked for, and an issue that asked for none states the claim not at all.
#[tokio::test]
async fn each_issue_states_exactly_the_principal_tags_it_asked_for() {
    let emulator = Emulator::new();
    let pool_id =
        pool_with_developer_provider(&emulator, "tags-claim", Some(DEVELOPER_PROVIDER)).await;

    let at_max_id = "i".repeat(MAX_TAG_ID_LEN);
    let at_min_id = "i".repeat(MIN_TAG_ID_LEN);
    let at_max_value = "v".repeat(MAX_TAG_VALUE_LEN);
    let at_min_value = "v".repeat(MIN_TAG_VALUE_LEN);

    // (case, the tags the issue asks for)
    let rows: Vec<(&str, Vec<(&str, &str)>)> = vec![
        ("no PrincipalTags at all", vec![]),
        ("one tag", vec![("team", "blue")]),
        ("two tags", vec![("team", "blue"), ("tier", "gold")]),
        (
            "three tags",
            vec![("team", "blue"), ("tier", "gold"), ("region", "eu")],
        ),
        (
            "a tag id and a value at the modelled minimum length",
            vec![(at_min_id.as_str(), at_min_value.as_str())],
        ),
        (
            "a tag id at the modelled maximum length",
            vec![(at_max_id.as_str(), "blue")],
        ),
        (
            "a tag value at the modelled maximum length",
            vec![("dept", at_max_value.as_str())],
        ),
        (
            "values carrying spaces, punctuation and non-ASCII",
            vec![("owner", "Jane Doe #7 (eu)"), ("team", "チーム-42")],
        ),
    ];

    for (row, (case, tags)) in rows.iter().enumerate() {
        let identifier = format!("tags-user-{row}");
        let (_, token) = minted(
            &emulator,
            case,
            &mint_request(&pool_id, &identifier, tags),
        )
        .await;
        let stated = stated_claim(case, &token);
        assert_eq!(
            stated,
            owed_claim(tags),
            "case {case:?}: expected the tags claim {:?}, got {stated:?}",
            owed_claim(tags)
        );
    }
}

/// RULE, the other half of "each issue": the claim follows the ISSUE and not the identity, so
/// successive issues for one developer user each state their own tags — including an issue that
/// asks for none after one that asked for some.
#[tokio::test]
async fn the_tags_claim_follows_each_issue_of_the_same_identity() {
    let emulator = Emulator::new();
    let pool_id =
        pool_with_developer_provider(&emulator, "tags-claim-issues", Some(DEVELOPER_PROVIDER))
            .await;
    let identifier = "the-re-signing-in-backend-user";

    // The issues one after another, each with the tags it asks for.
    let issues: Vec<(&str, Vec<(&str, &str)>)> = vec![
        ("the first issue, two tags", vec![("team", "blue"), ("tier", "gold")]),
        ("a second issue, one other tag", vec![("team", "red")]),
        ("a third issue, no tags at all", vec![]),
        ("a fourth issue, tags again", vec![("tier", "silver")]),
    ];

    let mut answered: Option<String> = None;
    for (case, tags) in &issues {
        let (identity_id, token) = minted(
            &emulator,
            case,
            &mint_request(&pool_id, identifier, tags),
        )
        .await;
        // Every issue is for the one identity the identifier is registered under, so the claim
        // is the only thing that moves between them.
        if let Some(first) = &answered {
            assert_eq!(
                &identity_id, first,
                "case {case:?}: the identifier resolves to the identity it is registered under"
            );
        }
        answered = Some(identity_id);
        let stated = stated_claim(case, &token);
        assert_eq!(
            stated,
            owed_claim(tags),
            "case {case:?}: expected the tags claim {:?}, got {stated:?}",
            owed_claim(tags)
        );
    }
}

/// RULE: the length rule refuses a tag value PAST the modelled maximum and only past it, so a
/// 256-character value is minted into the token and a 257-character one is refused with nothing
/// minted.
#[tokio::test]
async fn a_tag_value_past_the_modelled_maximum_is_refused_and_the_bound_itself_is_served() {
    let emulator = Emulator::new();
    let pool_id =
        pool_with_developer_provider(&emulator, "tags-claim-bounds", Some(DEVELOPER_PROVIDER))
            .await;

    let at_limit = "v".repeat(MAX_TAG_VALUE_LEN);
    let case = "a value of exactly the modelled maximum length";
    let (_, token) = minted(
        &emulator,
        case,
        &mint_request(&pool_id, "at-the-limit-user", &[("dept", at_limit.as_str())]),
    )
    .await;
    assert_eq!(
        stated_claim(case, &token),
        owed_claim(&[("dept", at_limit.as_str())]),
        "case {case:?}: a value at the modelled limit reaches the token"
    );

    // One character past it, and one character past the tag id's own maximum: each refused by
    // the constraint the MODEL states, ahead of the operation, so nothing is minted.
    let past_value = "v".repeat(MAX_TAG_VALUE_LEN + 1);
    let past_id = "i".repeat(MAX_TAG_ID_LEN + 1);
    let refused: Vec<(&str, Vec<(&str, &str)>)> = vec![
        (
            "a value one character past the modelled maximum",
            vec![("dept", past_value.as_str())],
        ),
        (
            "a tag id one character past the modelled maximum",
            vec![(past_id.as_str(), "blue")],
        ),
        ("an empty value, below the modelled minimum", vec![("dept", "")]),
    ];
    for (case, tags) in &refused {
        let (status, body) = emulator
            .call(MINT, &mint_request(&pool_id, "past-the-limit-user", tags))
            .await;
        assert_eq!(
            status, REFUSED_STATUS,
            "case {case:?}: expected HTTP {REFUSED_STATUS}, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: a value outside a modelled constraint is refused by the constraint \
             walk, got {body}"
        );
        assert!(
            body.get("Token").is_none(),
            "case {case:?}: a refused call mints nothing, got {body}"
        );
    }
}

/// RULE, over the OTHER operation that mints such a token: the tags of an issue made by the
/// basic flow's mint are the pairs the POOL maps for the provider the presented login was made
/// under, read out of that login's own claims — stated in the same claim, in the same shape.
#[tokio::test]
async fn the_basic_flows_token_states_the_tags_its_pool_maps_for_the_login() {
    let emulator = Emulator::new();
    let created = emulator
        .ok(
            "CreateIdentityPool",
            &json!({
                "IdentityPoolName": "tags-claim-mapped",
                "AllowUnauthenticatedIdentities": true,
                "CognitoIdentityProviders": [{
                    "ProviderName": USER_POOL_PROVIDER,
                    "ClientId": CLIENT_ID,
                    "ServerSideTokenCheck": false,
                }],
            }),
        )
        .await;
    let pool_id = created["IdentityPoolId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateIdentityPool answers an IdentityPoolId: {created}"))
        .to_string();
    emulator
        .ok(
            "SetPrincipalTagAttributeMap",
            &json!({
                "IdentityPoolId": &pool_id,
                "IdentityProviderName": USER_POOL_PROVIDER,
                "UseDefaults": false,
                "PrincipalTags": {"Department": "custom:dept", "Tenant": "custom:tenant"},
            }),
        )
        .await;

    // (case, the claims the presented id token carries, the tags claim owed)
    let rows: Vec<(&str, Value, Option<Value>)> = vec![
        (
            "both mapped attributes claimed",
            json!({"custom:dept": "eng", "custom:tenant": "acme"}),
            Some(json!({
                TAGS_CLAIM_MEMBER: {"Department": ["eng"], "Tenant": ["acme"]},
            })),
        ),
        (
            "one of them claimed",
            json!({"custom:dept": "sales"}),
            Some(json!({TAGS_CLAIM_MEMBER: {"Department": ["sales"]}})),
        ),
        (
            // A mapped attribute the token claims nothing for contributes no tag, so a token
            // claiming none of them states the claim not at all.
            "neither of them claimed",
            json!({}),
            None,
        ),
    ];

    for (row, (case, claims, owed)) in rows.iter().enumerate() {
        let mut token_claims = json!({
            "iss": format!("https://{USER_POOL_PROVIDER}"),
            "sub": format!("the-user-pool-user-{row}"),
            "aud": CLIENT_ID,
            "token_use": "id",
            "exp": 4_102_444_800u64,
        });
        for (name, value) in claims.as_object().into_iter().flatten() {
            token_claims[name] = value.clone();
        }
        let login = identity_token(&token_claims);
        let logins = json!({USER_POOL_PROVIDER: &login});
        let identity_id = emulator.identity(&pool_id, Some(logins.clone())).await;
        let minted = emulator
            .ok(
                "GetOpenIdToken",
                &json!({"IdentityId": &identity_id, "Logins": logins}),
            )
            .await;
        let token = minted["Token"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the mint answers a Token: {minted}"));
        let stated = stated_claim(case, token);
        assert_eq!(
            &stated, owed,
            "case {case:?}: expected the tags claim {owed:?}, got {stated:?}"
        );
    }
}
