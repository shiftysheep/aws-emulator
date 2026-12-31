// SPDX-License-Identifier: CC0-1.0

//! How a registration reports an attribute the pool's schema REQUIRES and the request carried
//! no value for, over the wire, driven exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.SignUp`).
//!
//! RULE under test: **a registration that would leave a required attribute of the pool's
//! schema without a value is refused `InvalidParameterException` with the schema-conformance
//! sentence, which names the offending attribute — twice, as Amazon Cognito words this
//! finding — by the NAMESPACED path the pool's directory holds it under, and no user is
//! created.** A standard attribute is one of the service's own schema entries, so it is named
//! in Amazon Cognito's system namespace; the prefix is what tells a client parsing the
//! sentence which attribute, and which kind of attribute, its request has to carry.
//!
//! The rows span what the rule generalises over: WHICH standard attribute the schema marks
//! required (`SchemaAttributeType` in this service's model declares `Name`, `Required` and an
//! optional `AttributeDataType`), and whether the entry states a data type at all — an entry
//! that states none declares a required mutable String, so the attribute is required all the
//! same. The boundary in the other direction is asserted too: the same registration CARRYING
//! a value for that attribute is served, and the stored user reads back holding it.
//!
//! The harness is the one `log_delivery_configuration.rs` builds for this service, reached
//! through the test crate root rather than copied.

use serde_json::{json, Value};

use crate::log_delivery_configuration::{call, error_code, error_message, ok, router};

/// The class every refusal of a bad parameter of this service carries.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The class a read of a user no pool holds earns, and the status this endpoint answers
/// every refusal of a caller with (`absent_user_refusal_class.rs` holds that rule).
const USER_NOT_FOUND: &str = "UserNotFoundException";
const REFUSED: u16 = 400;

/// A password satisfying a default pool's password policy.
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// The namespace a standard schema entry is named in by a schema-conformance finding.
const SYSTEM_NAMESPACE: &str = "aws:cognito:system.";

/// The sentence a registration missing the required attribute `name` earns.
fn required_attribute_sentence(name: &str) -> String {
    let path = format!("{SYSTEM_NAMESPACE}{name}");
    format!("Attributes did not conform to the schema: {path}: The attribute {path} is required")
}

/// One row: the case, the schema entry the pool declares, the attribute it requires, and a
/// value of that attribute the served registration carries.
type Row<'r> = (&'r str, Value, &'r str, &'r str);

#[tokio::test]
async fn a_required_attribute_is_named_by_the_path_the_schema_holds_it_under() {
    let router = router();

    let rows: Vec<Row<'_>> = vec![
        (
            "an entry stating no data type at all, which is a required String",
            json!({ "Name": "preferred_username", "Required": true, "Mutable": true }),
            "preferred_username",
            "jane-the-first",
        ),
        (
            "an entry stating its data type",
            json!({
                "Name": "given_name",
                "AttributeDataType": "String",
                "Required": true,
                "Mutable": true,
            }),
            "given_name",
            "Jane",
        ),
        (
            "an entry for another standard attribute",
            json!({
                "Name": "birthdate",
                "AttributeDataType": "String",
                "Required": true,
                "Mutable": true,
            }),
            "birthdate",
            "1990-01-01",
        ),
        (
            "an entry the pool marks immutable as well",
            json!({
                "Name": "family_name",
                "AttributeDataType": "String",
                "Required": true,
                "Mutable": false,
            }),
            "family_name",
            "Doe",
        ),
    ];

    for (index, (case, entry, required, value)) in rows.into_iter().enumerate() {
        let created = ok(
            &router,
            "CreateUserPool",
            &json!({ "PoolName": format!("required-attribute{index}"), "Schema": [entry] }),
        )
        .await;
        let user_pool_id = created["UserPool"]["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a minted pool id: {created}"))
            .to_string();
        let client = ok(
            &router,
            "CreateUserPoolClient",
            &json!({ "UserPoolId": user_pool_id, "ClientName": "app" }),
        )
        .await;
        let client_id = client["UserPoolClient"]["ClientId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a minted client id: {client}"))
            .to_string();

        // The registration that carries no value for the required attribute.
        let username = format!("absent{index}");
        let (status, payload) = call(
            &router,
            "SignUp",
            &json!({
                "ClientId": client_id,
                "Username": username,
                "Password": GOOD_PASSWORD,
                "UserAttributes": [],
            }),
        )
        .await;
        let expected = required_attribute_sentence(required);
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (400, INVALID_PARAMETER, expected.as_str()),
            "case {case:?}: expected 400 {INVALID_PARAMETER} {expected:?}, got {status} with \
             {payload}"
        );
        // No user is created by a refused registration: the account the request named is one
        // this pool does not hold.
        let (read_status, read_back) = call(
            &router,
            "AdminGetUser",
            &json!({ "UserPoolId": user_pool_id, "Username": username }),
        )
        .await;
        assert_eq!(
            (read_status, error_code(&read_back)),
            (REFUSED, USER_NOT_FOUND),
            "case {case:?}: a refused registration creates no user, got {read_status} with \
             {read_back}"
        );

        // The boundary: the same registration CARRYING the attribute is served, and the user
        // reads back holding the value it submitted.
        let carried = format!("carried{index}");
        let (status, payload) = call(
            &router,
            "SignUp",
            &json!({
                "ClientId": client_id,
                "Username": carried,
                "Password": GOOD_PASSWORD,
                "UserAttributes": [{ "Name": required, "Value": value }],
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a registration carrying the required attribute is served, got \
             {status} with {payload}"
        );
        let read_back = ok(
            &router,
            "AdminGetUser",
            &json!({ "UserPoolId": user_pool_id, "Username": carried }),
        )
        .await;
        let stored = read_back["UserAttributes"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: the stored attributes: {read_back}"))
            .iter()
            .find(|attribute| attribute["Name"] == json!(required))
            .and_then(|attribute| attribute["Value"].as_str())
            .map(ToString::to_string);
        assert_eq!(
            stored.as_deref(),
            Some(value),
            "case {case:?}: expected the stored user to hold {value:?}, got {stored:?} in \
             {read_back}"
        );
    }
}
