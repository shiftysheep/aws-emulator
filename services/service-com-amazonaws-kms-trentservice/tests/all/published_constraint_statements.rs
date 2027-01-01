// SPDX-License-Identifier: CC0-1.0

//! What a constraint refusal of this service SAYS the rule was, driven end-to-end over the
//! awsJson1_1 wire: the expression a `@pattern` clause quotes, the value set an enumerated
//! member's clause offers, the order the clauses about one member are stated in, and the
//! envelope an omitted member is refused in.
//!
//! The rules under test, each about the refusal's text rather than about one request:
//!
//! * a `@pattern` clause quotes the expression this service PUBLISHES for the member's SHAPE
//!   — the model's own text, anchors included, for the shapes published that way, and without
//!   the whole-value pair Smithy wraps an expression in for every other
//!   (`crate::service::submitted_collections`);
//! * an enumerated member's clause lists the values the front door publishes for that type,
//!   which may hold FEWER than the model declares, and the values the member ADMITS are still
//!   the model's (`crate::service::enum_value_sets`);
//! * the clauses about ONE member are stated in that MEMBER's own order — the BOUND the value
//!   broke before the expression at the members whose refusals carry it that way, whichever
//!   bound it was, and the expression before both bounds at every other member
//!   (`crate::service::stated_clause_order`);
//! * a member this service enforces the presence of, though the model leaves it optional, is
//!   refused in the same aggregate envelope with the `Member must not be null` clause
//!   (`crate::service::enforced_non_null_members`).
//!
//! The rows differ along what the rules generalise over: the operation, the member and the
//! shape it targets, which of the two published expression forms that shape carries, which
//! bound the value broke (a floor and a ceiling), whether the broken expression is one the
//! model declares or a character class the front door publishes, and whether the value the
//! clause is about was carried or omitted.

use serde_json::{json, Value};

use super::harness::{
    b64, call, create_key, error_code, error_message, one_violation, router, text, REGION,
};

/// A custom key store id of a legal length naming no store this account holds: every row
/// using it is refused by the boundary before any store is looked up.
const STORE_ID: &str = "cks-1234567890abcdef0";

/// A key id of the form KMS issues that names no key of this account — ASCII, so the only
/// rule a row carrying it tests is the one the row is about.
const ABSENT_KEY_ID: &str = "00000000-0000-4000-8000-000000000000";

/// The clause a refusal states for a value outside an expression.
fn pattern_clause(value: &str, member: &str, expression: &str) -> String {
    format!(
        "Value '{value}' at '{member}' failed to satisfy constraint: Member must satisfy \
         regular expression pattern: {expression}"
    )
}

/// The clause a refusal states for a value shorter or longer than a bound.
fn length_clause(value: &str, member: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{member}' failed to satisfy constraint: Member must have {requirement}")
}

/// A value outside a member's expression earns one clause quoting the expression this
/// service publishes for that member's shape: the model's own text for the shapes published
/// as declared, and the text without the whole-value pair for the others.
#[tokio::test]
async fn a_pattern_clause_quotes_the_expression_the_shape_publishes() {
    let router = router();
    let key = create_key(&router, &json!({"Description": "published expressions"})).await;
    let key_id = text("setup", &key, "KeyId");

    // (case, the operation, the request, the member, the value, the expression quoted)
    // Every expression is the one its shape declares (`smithy_query(query="shape",
    // shape="BackingKeyIdType,RegionType,XksProxyUriEndpointType,PrincipalIdType,\
    // XksKeyIdType,CloudHsmClusterIdType,PolicyNameType,AliasNameType")`).
    let rows: Vec<(&str, &str, Value, &str, String, &str)> = vec![
        (
            "a key material id outside the hex class it is published with",
            "ImportKeyMaterial",
            json!({"KeyId": key_id, "ImportToken": b64(b"a token"),
                   "EncryptedKeyMaterial": b64(b"wrapped"),
                   "KeyMaterialId": "A".repeat(64)}),
            "keyMaterialId",
            "A".repeat(64),
            "^[a-f0-9]+$",
        ),
        (
            "a replica region that is no region name",
            "ReplicateKey",
            json!({"KeyId": key_id, "ReplicaRegion": "useast-1",
                   "BypassPolicyLockoutSafetyCheck": false}),
            "replicaRegion",
            "useast-1".to_string(),
            r"^([a-z]+-){2,3}\d+$",
        ),
        (
            "a primary region carrying one group too many",
            "UpdatePrimaryRegion",
            json!({"KeyId": key_id, "PrimaryRegion": "ab-cd-ef-gh-4"}),
            "primaryRegion",
            "ab-cd-ef-gh-4".to_string(),
            r"^([a-z]+-){2,3}\d+$",
        ),
        (
            "an external key store endpoint that is not https",
            "UpdateCustomKeyStore",
            json!({"CustomKeyStoreId": STORE_ID,
                   "XksProxyUriEndpoint": "http://xks.example.com"}),
            "xksProxyUriEndpoint",
            "http://xks.example.com".to_string(),
            "^https://[a-zA-Z0-9.-]+$",
        ),
        (
            "a retiring principal carrying a character no principal id holds",
            "ListRetirableGrants",
            json!({"RetiringPrincipal": "arn:aws:iam::111122223333:role/retirer#"}),
            "retiringPrincipal",
            "arn:aws:iam::111122223333:role/retirer#".to_string(),
            r"^[\w+=,.@:/-]+$",
        ),
        (
            "an alias name carrying a space",
            "CreateAlias",
            json!({"AliasName": "alias/two words", "TargetKeyId": key_id}),
            "aliasName",
            "alias/two words".to_string(),
            "^[a-zA-Z0-9:/_-]+$",
        ),
        (
            // Another shape published WITH its anchors, at a member only a key create
            // carries: the external key an external key store's proxy holds.
            "an external key id carrying a character no external key id holds",
            "CreateKey",
            json!({"Origin": "EXTERNAL_KEY_STORE", "CustomKeyStoreId": STORE_ID,
                   "XksKeyId": "external key/1"}),
            "xksKeyId",
            "external key/1".to_string(),
            "^[a-zA-Z0-9-_.]+$",
        ),
        (
            // Published WITHOUT the pair: the contrast row, so the rendering is shown to be
            // the shape's and not one spelling for every shape.
            "a cluster id of a legal length outside its class",
            "UpdateCustomKeyStore",
            json!({"CustomKeyStoreId": STORE_ID,
                   "CloudHsmClusterId": "cluster-ABCDEFGHIJK0"}),
            "cloudHsmClusterId",
            "cluster-ABCDEFGHIJK0".to_string(),
            "cluster-[2-7a-zA-Z]{11,16}",
        ),
        (
            "a policy name of a legal length outside its class",
            "GetKeyPolicy",
            json!({"KeyId": key_id, "PolicyName": "not a name"}),
            "policyName",
            "not a name".to_string(),
            r"[\w]+",
        ),
    ];

    for (case, operation, request, member, value, expression) in rows {
        let (status, payload) = call(&router, REGION, operation, &request).await;
        assert_eq!(
            (status, error_code(&payload).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {payload}"
        );
        let expected = one_violation(&pattern_clause(&value, member, expression));
        assert_eq!(
            error_message(&payload),
            expected,
            "case {case:?}: expected {expected:?}, got {payload}"
        );
    }
}

/// An enumerated member's clause lists the values the front door offers for that type —
/// which is not the set the model declares on it — while the values the member ADMITS stay
/// the model's own.
#[tokio::test]
async fn an_enumerated_clause_lists_the_values_the_front_door_offers() {
    let router = router();
    let key = create_key(
        &router,
        &json!({"Origin": "EXTERNAL", "KeySpec": "SYMMETRIC_DEFAULT"}),
    )
    .await;
    let key_id = text("setup", &key, "KeyId");

    // The wrapping key specs an import's parameters are offered, in the order the clause
    // lists them.
    let offered = "[RSA_2048, RSA_3072, RSA_4096]";
    for spec in ["RSA_1024", "RSA_8192", "AES_256"] {
        let (status, payload) = call(
            &router,
            REGION,
            "GetParametersForImport",
            &json!({"KeyId": key_id, "WrappingAlgorithm": "RSAES_OAEP_SHA_256",
                    "WrappingKeySpec": spec}),
        )
        .await;
        let expected = one_violation(&format!(
            "Value '{spec}' at 'wrappingKeySpec' failed to satisfy constraint: Member must \
             satisfy enum value set: {offered}"
        ));
        assert_eq!(
            (status, error_code(&payload).as_str()),
            (400, "ValidationException"),
            "case {spec:?}: expected 400 ValidationException, got {status} with {payload}"
        );
        assert_eq!(
            error_message(&payload),
            expected,
            "case {spec:?}: expected {expected:?}, got {payload}"
        );
    }

    // Every value the model declares is still admitted — the one the clause does not offer
    // included — so the listing decides what the refusal SAYS and never what is accepted.
    for spec in ["RSA_2048", "RSA_3072", "RSA_4096", "SM2"] {
        let (_, payload) = call(
            &router,
            REGION,
            "GetParametersForImport",
            &json!({"KeyId": key_id, "WrappingAlgorithm": "RSAES_OAEP_SHA_256",
                    "WrappingKeySpec": spec}),
        )
        .await;
        assert!(
            !error_message(&payload).contains("wrappingKeySpec"),
            "case {spec:?}: a modelled value must earn no clause about that member, got \
             {payload}"
        );
    }
}

/// A value that breaks a BOUND and an expression at once is one refusal of two clauses, stated
/// in the order the MEMBER a clause names is stated in — the expression first at most members,
/// the bound first at an alias's target key and at a key policy's name — whichever bound it
/// broke, at whichever operation carries the member, and whether the expression is one the
/// model declares or a class the front door publishes.
#[tokio::test]
async fn a_bound_and_an_expression_are_stated_in_the_members_own_order() {
    let router = router();
    let key = create_key(&router, &json!({"Description": "clause order"})).await;
    let key_id = text("setup", &key, "KeyId");

    // A cluster id one character past the 24 its shape admits, every character of which is
    // outside its class too.
    let long_cluster_id = format!("cluster-{}", "1".repeat(17));
    // A key identifier past the 2048 its shape admits, carrying a character outside ASCII.
    let long_key_id = "\u{f6}".repeat(2049);
    // A policy name one character past the 128 its shape admits
    // (`smithy_query(query="shape",shape="PolicyNameType")`: `@length(1..128)`,
    // `@pattern("^[\\w]+$")`), every character of which is outside that expression too, so it
    // breaks the ceiling and the expression at once.
    let long_policy_name = "-".repeat(129);

    // (case, the operation, the request, the clauses in the order the refusal states them)
    let rows: Vec<(&str, &str, Value, Vec<String>)> = vec![
        (
            "an empty policy name: the floor, then the modelled expression",
            "GetKeyPolicy",
            json!({"KeyId": key_id, "PolicyName": ""}),
            vec![
                length_clause("", "policyName", "length greater than or equal to 1"),
                pattern_clause("", "policyName", r"[\w]+"),
            ],
        ),
        (
            // The SAME member at the OTHER operation that carries it, which is what shows the
            // order belongs to the member and not to one operation.
            "an empty policy name on a policy put: the floor, then the modelled expression",
            "PutKeyPolicy",
            json!({"KeyId": key_id, "PolicyName": "", "Policy": "{}"}),
            vec![
                length_clause("", "policyName", "length greater than or equal to 1"),
                pattern_clause("", "policyName", r"[\w]+"),
            ],
        ),
        (
            // ... and the CEILING of that member falls ahead of the expression as well, so the
            // order is the member's and not the bound's.
            "a policy name past its maximum: the ceiling, then the modelled expression",
            "GetKeyPolicy",
            json!({"KeyId": key_id, "PolicyName": &long_policy_name}),
            vec![
                length_clause(
                    &long_policy_name,
                    "policyName",
                    "length less than or equal to 128",
                ),
                pattern_clause(&long_policy_name, "policyName", r"[\w]+"),
            ],
        ),
        (
            "an empty target key id: the floor, then the published class",
            "CreateAlias",
            json!({"AliasName": "alias/empty-target", "TargetKeyId": ""}),
            vec![
                length_clause("", "targetKeyId", "length greater than or equal to 1"),
                pattern_clause("", "targetKeyId", r"^\p{ASCII}+$"),
            ],
        ),
        (
            "an empty new store name: the published class, then the floor",
            "UpdateCustomKeyStore",
            json!({"CustomKeyStoreId": STORE_ID, "NewCustomKeyStoreName": ""}),
            vec![
                pattern_clause("", "newCustomKeyStoreName", "[ -~]+"),
                length_clause("", "newCustomKeyStoreName", "length greater than or equal to 1"),
            ],
        ),
        (
            "a cluster id past its maximum: the ceiling, then the modelled expression",
            "UpdateCustomKeyStore",
            json!({"CustomKeyStoreId": STORE_ID, "CloudHsmClusterId": &long_cluster_id}),
            vec![
                length_clause(
                    &long_cluster_id,
                    "cloudHsmClusterId",
                    "length less than or equal to 24",
                ),
                pattern_clause(
                    &long_cluster_id,
                    "cloudHsmClusterId",
                    "cluster-[2-7a-zA-Z]{11,16}",
                ),
            ],
        ),
        (
            "a key id past its maximum and outside ASCII: the class, then the ceiling",
            "DescribeKey",
            json!({"KeyId": &long_key_id}),
            vec![
                pattern_clause(&long_key_id, "keyId", r"^\p{ASCII}+$"),
                length_clause(&long_key_id, "keyId", "length less than or equal to 2048"),
            ],
        ),
    ];

    for (case, operation, request, clauses) in rows {
        let (status, payload) = call(&router, REGION, operation, &request).await;
        assert_eq!(
            (status, error_code(&payload).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {payload}"
        );
        let expected = format!(
            "{} validation errors detected: {}",
            clauses.len(),
            clauses.join("; ")
        );
        assert_eq!(
            error_message(&payload),
            expected,
            "case {case:?}: expected {expected:?}, got {payload}"
        );
    }
}

/// A member this service enforces the presence of, which its model leaves optional, is
/// refused in the aggregate validation envelope naming that member — not in prose of the
/// emulator's own.
#[tokio::test]
async fn an_omitted_enforced_member_is_refused_in_the_validation_envelope() {
    let router = router();
    let key = create_key(&router, &json!({"Description": "omitted ciphertext"})).await;
    let key_id = text("setup", &key, "KeyId");

    let expected = one_violation(
        "Value null at 'ciphertextBlob' failed to satisfy constraint: Member must not be null",
    );

    // (case, the operation, the request that omits the ciphertext)
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "a decrypt naming a key of this account",
            "Decrypt",
            json!({"KeyId": key_id}),
        ),
        (
            // The member is judged before the key the request names is looked up, so a key
            // this account does not hold earns the same refusal.
            "a decrypt naming no key of this account",
            "Decrypt",
            json!({"KeyId": ABSENT_KEY_ID}),
        ),
        (
            "a re-encryption, which takes the same member",
            "ReEncrypt",
            json!({"DestinationKeyId": key_id}),
        ),
    ];

    for (case, operation, request) in rows {
        let (status, payload) = call(&router, REGION, operation, &request).await;
        assert_eq!(
            (status, error_code(&payload).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {payload}"
        );
        assert_eq!(
            error_message(&payload),
            expected,
            "case {case:?}: expected {expected:?}, got {payload}"
        );
    }

    // A request that DOES carry the member gets past it: whatever it is then answered for,
    // no clause about that member is stated.
    let (_, answered) = call(
        &router,
        REGION,
        "Decrypt",
        &json!({"KeyId": key_id, "CiphertextBlob": b64(b"not a ciphertext of this endpoint")}),
    )
    .await;
    assert!(
        !error_message(&answered).contains("ciphertextBlob"),
        "case a carried ciphertext: expected no clause about that member, got {answered}"
    );
}
