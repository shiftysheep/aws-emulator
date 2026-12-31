// SPDX-License-Identifier: CC0-1.0

//! The `From` address of a user pool's email configuration, over the wire
//! (`POST /` with `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! RULE: the member carries "either the sender's email address or the sender's
//! name with their email address. For example, `testuser@example.com` or
//! `Test User <testuser@example.com>`"
//! (`smithy_query(query="shape",shape="EmailConfigurationType")`), so a value
//! naming no address at all is refused 400 `InvalidParameterException` with
//! [`INVALID_FROM`] — and refused for THAT before the rules about the sending
//! ACCOUNT are applied, so only a value that IS an address can reach the refusal
//! the built-in account owes a custom sender ([`DEFAULT_SENDER_FROM`]). The
//! member is `@length 0..131072` (the same shape), so a longer value is refused
//! for the bound it missed before the value is read as an address at all.
//!
//! The rows span what the rule generalises over, so no row is the rule: the SIZE
//! of the value (a short one, the bound itself, one past the bound), its FORM (a
//! bare address, a display name with an address, text that is no address), and
//! the sending ACCOUNT the configuration names (the built-in one, named and left
//! unnamed).

use serde_json::{json, Value};

use crate::error_wire::{call, error_code, router, REFUSED};

/// The sentence a value that names no address is refused with.
const INVALID_FROM: &str = "Provided From email address is invalid";

/// The sentence the BUILT-IN sending account owes a configuration that carries a
/// `From` address at all.
const DEFAULT_SENDER_FROM: &str = "Cannot configure From email address for default email configuration";

/// The longest value the member admits: `EmailConfigurationType.From` is
/// `@length 0..131072`.
const LONGEST_FROM: usize = 131_072;

/// The `message` of an error body.
fn error_message(payload: &Value) -> &str {
    payload
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// The one-clause validation refusal quoting `value` at `path`.
fn validation_refusal(value: &str, path: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{path}' failed to satisfy constraint: \
         {requirement}"
    )
}

#[tokio::test]
async fn the_from_address_is_read_as_an_address_before_the_sending_account_is_judged() {
    let router = router();

    // (case, the `From` value, the sentence the write is refused with)
    let rows: Vec<(&str, String, String)> = vec![
        (
            "a bare address, which the built-in account may not carry",
            "testuser@example.com".to_string(),
            DEFAULT_SENDER_FROM.to_string(),
        ),
        (
            "a display name with an address, which it may not carry either",
            "Test User <testuser@example.com>".to_string(),
            DEFAULT_SENDER_FROM.to_string(),
        ),
        (
            "text that names no address",
            "not an address".to_string(),
            INVALID_FROM.to_string(),
        ),
        (
            "an address with no domain",
            "testuser@".to_string(),
            INVALID_FROM.to_string(),
        ),
        (
            // At the bound the length holds, so the value is read as an address —
            // and this one is not one.
            "the longest value the member admits, which names no address",
            "x".repeat(LONGEST_FROM),
            INVALID_FROM.to_string(),
        ),
        (
            // Past the bound the value is refused for the bound, so the address
            // is never read.
            "one character past the longest value admitted",
            "x".repeat(LONGEST_FROM + 1),
            validation_refusal(
                &"x".repeat(LONGEST_FROM + 1),
                "emailConfiguration.from",
                &format!("Member must have length less than or equal to {LONGEST_FROM}"),
            ),
        ),
    ];

    for (index, (case, from, expected)) in rows.into_iter().enumerate() {
        // The sending account is named on one half of the rows and left unnamed
        // on the other, since a configuration that names none sends under the
        // built-in account too.
        let names_the_account = index % 2 == 0;
        let mut configuration = json!({ "From": &from });
        if names_the_account {
            configuration["EmailSendingAccount"] = json!("COGNITO_DEFAULT");
        }
        let answered = call(
            &router,
            "CreateUserPool",
            &json!({
                "PoolName": format!("from-address-{index}"),
                "EmailConfiguration": configuration.clone(),
            }),
        )
        .await;
        assert_eq!(
            (
                answered.status,
                error_code(&answered.payload),
                error_message(&answered.payload)
            ),
            (REFUSED, "InvalidParameterException", expected.as_str()),
            "case {case:?}: expected the refusal that reads the value first, got {} with a body \
             of {} bytes",
            answered.status,
            answered.payload.to_string().len()
        );

        // The same value is judged the same way by the pool's UPDATE.
        let created = call(
            &router,
            "CreateUserPool",
            &json!({ "PoolName": format!("from-address-update-{index}") }),
        )
        .await;
        let user_pool_id = created.payload["UserPool"]["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a minted pool id, got {}", created.payload))
            .to_string();
        let answered = call(
            &router,
            "UpdateUserPool",
            &json!({ "UserPoolId": &user_pool_id, "EmailConfiguration": configuration }),
        )
        .await;
        assert_eq!(
            (
                answered.status,
                error_code(&answered.payload),
                error_message(&answered.payload)
            ),
            (REFUSED, "InvalidParameterException", expected.as_str()),
            "case {case:?}: the update must read the value the same way, got {}",
            answered.status
        );
    }
}
