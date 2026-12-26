// SPDX-License-Identifier: CC0-1.0

//! The ACCOUNT resources an identity-pool write may name, over the two writes that name
//! one: the federated identity providers a pool is configured with, and the account a
//! `GetId` is made for.
//!
//! RULES:
//!
//! * A pool federates a provider by naming that provider's IAM REGISTRATION and nothing
//!   else, so a `SamlProviderARNs` / `OpenIdConnectProviderARNs` entry has to be an IAM
//!   identity-provider ARN — the `iam` vendor, no Region (an IAM ARN is partition-global), an
//!   account id spelled out in the account field, and a `saml-provider/<name>` or
//!   `oidc-provider/<name>` resource. A value that is not names no provider at all, so the
//!   write is refused with the modelled `NotAuthorizedException` stating that the identity
//!   provider is not valid for the account — and the pool is left exactly as it was,
//!   whichever of the two writes carried it.
//! * An identity is minted in a pool of the caller's OWN account, so a `GetId` whose
//!   `AccountId` is not the account the pool belongs to reaches a pool it does not own: the
//!   modelled `NotAuthorizedException` stating that access to the pool it named is forbidden,
//!   with no identity minted — while the account the pool does belong to is served.
//!
//! The rows span what each rule generalises over: for a provider ARN, WHICH member carries
//! it, WHICH operation writes it, and HOW the value fails to name a registration (another
//! vendor, another IAM resource type, the other provider kind's resource type, a Region, no
//! account, an account that is no account id, no provider name, no ARN at all), beside the
//! forms that DO name one (this account's and another account's registration, a provider
//! name carrying a path, an entry at the modelled length bound). For `AccountId`, the
//! account the pool belongs to against account ids of other lengths that satisfy the
//! modelled `@length 1..15, @pattern ^\d+$`.
//!
//! The harness is `identity_pool_flow`'s: one shared engine behind the same
//! `MultiServiceRouter` the production router builds.

use serde_json::{json, Map, Value};
use service_com_amazonaws_cognitoidentity_awscognitoidentityservice::state::{
    forbidden_identity_pool_message, pool_configuration::identity_provider_not_valid_message,
};

use crate::identity_pool_flow::{error_code, Emulator};

/// The status this service answers its modelled client errors with: the error class travels
/// in the body and in the error-type header rather than in the status
/// (`crate::service::modeled_error_status`).
const CLIENT_ERROR_STATUS: u16 = 400;

/// The modelled error a write naming a resource of the account the caller may not be given
/// is refused with.
const NOT_AUTHORIZED: &str = "NotAuthorizedException";

/// The message an error response carries.
fn error_message(body: &Value) -> String {
    body["message"]
        .as_str()
        .unwrap_or_else(|| panic!("an error response carries a message: {body}"))
        .to_string()
}

/// A provider registration of the account this emulator serves, of the resource type
/// `resource_type` (`saml-provider` / `oidc-provider`, the two IAM identity-provider
/// resource types a pool's provider ARNs name).
fn own_provider(resource_type: &str, name: &str) -> String {
    format!(
        "arn:aws:iam::{}:{resource_type}/{name}",
        engine::emulator_account_id()
    )
}

/// Every value the rule REFUSES, as `(case, the value)` — written for whichever resource
/// type the member under test names, so the table is run against both members.
///
/// The documentation account id the one cross-account-ish row carries is reserved, so it can
/// never be the account this emulator serves.
fn refused_values(resource_type: &str) -> Vec<(&'static str, String)> {
    vec![
        (
            "an IAM ARN naming no provider resource type",
            format!("arn:aws:iam::{}:saml/a-provider", engine::emulator_account_id()),
        ),
        (
            "an IAM ARN naming another entity type",
            format!("arn:aws:iam::{}:role/a-provider", engine::emulator_account_id()),
        ),
        (
            "an ARN of another vendor",
            "arn:aws:s3:::a-bucket-named-like-this".to_string(),
        ),
        (
            // An IAM ARN is partition-global: a value carrying a Region names no IAM
            // resource, in this account or any other.
            "a provider ARN carrying a Region",
            format!(
                "arn:aws:iam:us-east-1:{}:{resource_type}/a-provider",
                engine::emulator_account_id()
            ),
        ),
        (
            // IAM holds a registration under an account and a name, so a value naming no
            // account reaches no registration.
            "a provider ARN naming no account",
            format!("arn:aws:iam:::{resource_type}/a-provider"),
        ),
        (
            "an account field that is not an account id",
            format!("arn:aws:iam::1234:{resource_type}/a-provider"),
        ),
        (
            "a provider ARN with no provider name",
            format!("arn:aws:iam::{}:{resource_type}/", engine::emulator_account_id()),
        ),
        (
            "a value that is no ARN at all",
            "not-an-arn-but-long-enough-to-be-admitted".to_string(),
        ),
        (
            // The shortest value `ARNString` admits is twenty characters; anything shorter is
            // refused by the constraint walk ahead of the handler instead.
            "a value at the shortest length the shape admits",
            "xxxxxxxxxxxxxxxxxxxx".to_string(),
        ),
    ]
}

/// Every value the rule ADMITS for the resource type `resource_type`.
fn admitted_values(resource_type: &str) -> Vec<(&'static str, String)> {
    vec![
        (
            "a registration of this account",
            own_provider(resource_type, "corp-idp"),
        ),
        (
            // Which account holds the registration is not this rule's question: a pool may
            // name one of another account, and what that registration admits is resolved
            // when a login is presented under it.
            "a registration of another account",
            format!("arn:aws:iam::123456789012:{resource_type}/corp-idp"),
        ),
        (
            "a provider name carrying a path separator",
            own_provider(resource_type, "auth.example.com/tenant-7"),
        ),
        (
            "an entry at the maximum length the shape admits",
            {
                let prefix = own_provider(resource_type, "");
                format!("{prefix}{}", "n".repeat(2048 - prefix.len()))
            },
        ),
    ]
}

/// The two members a pool names its federated identity providers by, with the IAM resource
/// type each one's values name ("an array of Amazon Resource Names (ARNs) of the SAML
/// provider for your identity pool" / "the ARNs of the OpenID Connect providers", this
/// service's model).
const PROVIDER_MEMBERS: [(&str, &str); 2] = [
    ("SamlProviderARNs", "saml-provider"),
    ("OpenIdConnectProviderARNs", "oidc-provider"),
];

/// A create request naming `providers` under `member`.
fn create_request(name: &str, member: &str, providers: &[&str]) -> Value {
    let mut request = Map::new();
    request.insert("IdentityPoolName".to_string(), json!(name));
    request.insert("AllowUnauthenticatedIdentities".to_string(), json!(true));
    request.insert(member.to_string(), json!(providers));
    Value::Object(request)
}

/// An update request for `identity_pool_id` naming `providers` under `member`.
fn update_request(identity_pool_id: &str, member: &str, providers: &[&str]) -> Value {
    let mut request = Map::new();
    request.insert("IdentityPoolId".to_string(), json!(identity_pool_id));
    request.insert(
        "IdentityPoolName".to_string(),
        json!("named-by-the-provider-write"),
    );
    request.insert("AllowUnauthenticatedIdentities".to_string(), json!(true));
    request.insert(member.to_string(), json!(providers));
    Value::Object(request)
}

/// RULE: a provider ARN that names no IAM identity-provider registration is refused, on both
/// writes and under both members, and the pool the update named keeps its configuration.
#[tokio::test]
async fn a_provider_arn_that_names_no_registration_is_refused() {
    let emulator = Emulator::new();
    let identity_pool_id = emulator.pool("provider-arn-refusals", true).await;
    let before = emulator
        .ok(
            "DescribeIdentityPool",
            &json!({"IdentityPoolId": &identity_pool_id}),
        )
        .await;

    for (member, resource_type) in PROVIDER_MEMBERS {
        for (case, value) in refused_values(resource_type) {
            // The same value under the same member, written by each of the two operations
            // that configure a pool's providers.
            let requests = [
                ("CreateIdentityPool", create_request("refused-create", member, &[&value])),
                (
                    "UpdateIdentityPool",
                    update_request(&identity_pool_id, member, &[&value]),
                ),
                // And beside a value that DOES name a registration, so one bad entry refuses
                // the whole write.
                (
                    "UpdateIdentityPool",
                    update_request(
                        &identity_pool_id,
                        member,
                        &[&own_provider(resource_type, "corp-idp"), &value],
                    ),
                ),
            ];
            for (operation, request) in requests {
                let (status, body) = emulator.call(operation, &request).await;
                assert_eq!(
                    (status, error_code(&body).as_str()),
                    (CLIENT_ERROR_STATUS, NOT_AUTHORIZED),
                    "case {case:?} at {member} on {operation}: expected \
                     {CLIENT_ERROR_STATUS} {NOT_AUTHORIZED}, got {status} with {body}"
                );
                assert_eq!(
                    error_message(&body),
                    identity_provider_not_valid_message(&value),
                    "case {case:?} at {member} on {operation}: expected the \
                     identity-provider refusal for {value:?}, got {body}"
                );
            }

            // Neither write left anything behind: the pool the update named is as it was,
            // and the create minted no pool to find.
            let described = emulator
                .ok(
                    "DescribeIdentityPool",
                    &json!({"IdentityPoolId": &identity_pool_id}),
                )
                .await;
            assert_eq!(
                described, before,
                "case {case:?} at {member}: a refused write must leave the pool alone, \
                 expected {before}, got {described}"
            );
            let listed = emulator
                .ok("ListIdentityPools", &json!({"MaxResults": 60}))
                .await;
            let names: Vec<&str> = listed["IdentityPools"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: a page carries an IdentityPools list"))
                .iter()
                .filter_map(|pool| pool["IdentityPoolName"].as_str())
                .collect();
            assert!(
                !names.contains(&"refused-create"),
                "case {case:?} at {member}: a refused create must mint no pool, got {names:?}"
            );
        }
    }
}

/// RULE, the admitted side: a value that DOES name a registration is stored by both writes
/// and read back, so the rule refuses only what it must.
#[tokio::test]
async fn a_provider_arn_that_names_a_registration_is_stored_and_read_back() {
    let emulator = Emulator::new();

    for (member, resource_type) in PROVIDER_MEMBERS {
        for (case, value) in admitted_values(resource_type) {
            let created = emulator
                .ok(
                    "CreateIdentityPool",
                    &create_request("admitted-provider", member, &[&value]),
                )
                .await;
            let identity_pool_id = created["IdentityPoolId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: the create answers an IdentityPoolId"))
                .to_string();
            assert_eq!(
                created[member],
                json!([&value]),
                "case {case:?} at {member}: the create answered {}, expected the submitted \
                 entry",
                created[member]
            );

            // Read back through the pool's own reader, then written again by the update and
            // read back once more.
            let described = emulator
                .ok(
                    "DescribeIdentityPool",
                    &json!({"IdentityPoolId": &identity_pool_id}),
                )
                .await;
            assert_eq!(
                described[member],
                json!([&value]),
                "case {case:?} at {member}: DescribeIdentityPool reported {}, expected the \
                 submitted entry",
                described[member]
            );
            let updated = emulator
                .ok(
                    "UpdateIdentityPool",
                    &update_request(&identity_pool_id, member, &[&value]),
                )
                .await;
            assert_eq!(
                updated[member],
                json!([&value]),
                "case {case:?} at {member}: the update answered {}, expected the submitted \
                 entry",
                updated[member]
            );
        }
    }
}

/// RULE: `GetId` mints an identity only for the account the pool belongs to; any other
/// account id the model admits is refused and mints nothing.
#[tokio::test]
async fn get_id_mints_only_for_the_account_the_pool_belongs_to() {
    let emulator = Emulator::new();
    let identity_pool_id = emulator.pool("get-id-account", true).await;

    // (case, the AccountId the call carries)
    // `AccountId` is modelled `@length 1..15, @pattern ^\d+$`
    // (`smithy_query(query="operation",operation="GetId")`), so every row is digits within
    // that bound: what decides them is WHOSE account they name.
    let rows: Vec<(&str, Option<String>)> = vec![
        (
            "the account the pool belongs to",
            Some(engine::emulator_account_id().to_string()),
        ),
        ("no AccountId at all", None),
        (
            "another twelve-digit account id",
            Some("123456789012".to_string()),
        ),
        (
            "an account id at the shortest modelled length",
            Some("1".to_string()),
        ),
        (
            "an account id at the longest modelled length",
            Some("9".repeat(15)),
        ),
        (
            "the owning account id one digit short",
            Some("0".repeat(11)),
        ),
    ];

    let mut minted: Vec<String> = Vec::new();
    for (case, account_id) in &rows {
        let mut request = Map::new();
        request.insert("IdentityPoolId".to_string(), json!(&identity_pool_id));
        if let Some(account_id) = account_id {
            request.insert("AccountId".to_string(), json!(account_id));
        }
        let request = Value::Object(request);

        // A call carrying no AccountId, and one carrying the pool's own account, are served:
        // both name no other account.
        let names_another_account = account_id
            .as_deref()
            .is_some_and(|account_id| account_id != engine::emulator_account_id());
        let (status, body) = emulator.call("GetId", &request).await;
        if names_another_account {
            assert_eq!(
                (status, error_code(&body).as_str()),
                (CLIENT_ERROR_STATUS, NOT_AUTHORIZED),
                "case {case:?}: expected {CLIENT_ERROR_STATUS} {NOT_AUTHORIZED}, got \
                 {status} with {body}"
            );
            assert_eq!(
                error_message(&body),
                forbidden_identity_pool_message(&identity_pool_id),
                "case {case:?}: expected the forbidden-pool refusal for \
                 {identity_pool_id:?}, got {body}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the call to be served, got {status} with {body}"
            );
            let identity_id = body["IdentityId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a served GetId answers an IdentityId"))
                .to_string();
            minted.push(identity_id);
        }
    }

    // The refused calls created nothing: the pool holds exactly the identities the served
    // calls minted.
    let listed = emulator
        .ok(
            "ListIdentities",
            &json!({"IdentityPoolId": &identity_pool_id, "MaxResults": 60}),
        )
        .await;
    let identities: Vec<&str> = listed["Identities"]
        .as_array()
        .expect("a listing carries an Identities list")
        .iter()
        .filter_map(|identity| identity["IdentityId"].as_str())
        .collect();
    assert_eq!(
        identities.len(),
        minted.len(),
        "a refused GetId must mint no identity: expected {minted:?}, got {identities:?}"
    );
    for identity_id in &minted {
        assert!(
            identities.contains(&identity_id.as_str()),
            "expected the pool to hold the identity {identity_id:?} a served call minted, \
             got {identities:?}"
        );
    }
}
