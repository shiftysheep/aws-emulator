// SPDX-License-Identifier: CC0-1.0

//! The whole confirmation chain of a registration whose address another user already holds,
//! driven by the codes a pool's CUSTOM EMAIL SENDER delivered and by nothing else.
//!
//! The rule pinned here: a `CustomEmailSender` "routes all email notifications from a user pool
//! to a Lambda function" (`LambdaConfigType$CustomEmailSender`, this service's model) and the
//! code travels to it "encrypted with the key that you provided in the `KMSKeyID` parameter"
//! ("Amazon Cognito uses the key to encrypt codes and temporary passwords sent to
//! `CustomEmailSender` and `CustomSMSSender`", `LambdaConfigType$KMSKeyID`) — so on such a pool
//! that function is the ONLY place a code exists, and the code it was handed is the one
//! credential every call that consumes a code accepts. Each stage that issues one hands its own
//! over, under its own `triggerSource`.
//!
//! The chain this drives is the one a registration at an address another user holds as its
//! VERIFIED alias earns, with every code in it coming out of the function's delivery:
//!
//! * a value that was never delivered is refused `CodeMismatchException` ("Invalid verification
//!   code provided, please try again."), and nothing of either account moves;
//! * the delivered code is ACCEPTED and the confirmation it answers is then refused, because
//!   "if your user pool configures the email as an alias and the email already belongs to an
//!   existing alias, this request returns an `AliasExistsException` error" (`ConfirmSignUp` in
//!   this service's model);
//! * that refusal SPENT the code — accepting a code is what spends it — so presenting it again
//!   is `ExpiredCodeException`, even asking for the alias to be migrated;
//! * `ResendConfirmationCode` issues a FRESH code through the same function, under the resend
//!   stage's own `triggerSource`, and answering the confirmation with that one while asking for
//!   the migration ("if `ForceAliasCreation` is `true`, the API call migrates the alias from the
//!   previous user to the newly created user", `ConfirmSignUp.ForceAliasCreation`) completes the
//!   registration and leaves the previous holder's address unverified.
//!
//! Every assertion here is about a code READ OUT OF THE DELIVERY: the function is a
//! `python3.12` forwarder that relays the event's `triggerSource`, `userName` and `request.code`
//! to a queue and decrypts nothing (`crate::custom_email_sender_sign_up_delivery::FORWARDER`),
//! and the code is recovered from the delivered message by a holder of the pool's key
//! (`crate::custom_email_sender_node_handler::opened_code`). The sibling
//! `crate::alias_refusal_spends_the_accepted_code` pins the same chain on a pool that delivers
//! its own messages; what this one adds is that the chain is driven by the custom sender's
//! deliveries from end to end.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::custom_email_sender_node_handler::{
    cognito, create_runtime_function, kms, next_report, ok, opened_code, refusal, router, sqs,
    GOOD_PASSWORD,
};
use crate::custom_email_sender_sign_up_delivery::{forwarder_deployment, FORWARDER};

/// How many decimal digits a sign-up confirmation code carries.
const VERIFICATION_CODE_DIGITS: usize = 6;

/// The `triggerSource` the registration's own code is delivered under.
const SIGN_UP_SOURCE: &str = "CustomEmailSender_SignUp";

/// The `triggerSource` a resent code is delivered under.
const RESEND_SOURCE: &str = "CustomEmailSender_ResendCode";

/// The one sentence a confirmation that would take another user's alias is refused with
/// (`AliasExistsException`).
const ALIAS_TAKEN_MESSAGE: &str = "An account with the email already exists.";

/// The one sentence a code that is not the outstanding one is refused with
/// (`CodeMismatchException`).
const MISMATCH_MESSAGE: &str = "Invalid verification code provided, please try again.";

/// The one sentence a code that is not outstanding ANY MORE is refused with
/// (`ExpiredCodeException`).
const EXPIRED_MESSAGE: &str = "Invalid code provided, please request a code again.";

/// The address both accounts of the chain hold.
const SHARED_ADDRESS: &str = "shared-alias@example.test";

/// The account that holds that address as its verified alias before the registration.
const ALIAS_OWNER: &str = "alias-owner";

/// The account that registers at the address the owner already holds.
const REGISTRANT: &str = "alias-twin";

/// WHICH delivered code a step of the chain presents.
#[derive(Clone, Copy, Debug)]
enum Presents {
    /// A well-formed value this pool delivered to nobody.
    AValueNeverDelivered,
    /// The code the registration's own delivery carried.
    TheSignUpCode,
    /// The code the resend's delivery carried.
    TheResentCode,
}

/// One step of the chain: what it presents, whether it asks for the alias to be migrated, and
/// the answer it earns.
struct Step {
    /// The case every assertion of this step names.
    case: &'static str,
    /// The code this step presents.
    presents: Presents,
    /// Whether it asks for the alias to be migrated (`ConfirmSignUp.ForceAliasCreation`).
    forces_the_alias: bool,
    /// The HTTP status it is answered with.
    status: u16,
    /// The error class and sentence it is refused with, or `None` for a step that completes.
    refused: Option<(&'static str, &'static str)>,
    /// What the registrant's status is once this step has been answered.
    registrant_status: &'static str,
    /// What the ALIAS OWNER's `email_verified` reads once this step has been answered: the
    /// alias is still the owner's until a step migrates it.
    owner_email_verified: &'static str,
}

/// RULE: on a pool that routes its email to a `CustomEmailSender`, the codes that function was
/// handed are the only credentials a confirmation is answered with — so the whole chain a
/// registration at another user's verified alias earns (the mismatch, the alias refusal, the
/// code that refusal spent, and the migration a resent code completes) is driven by the
/// deliveries and by nothing else.
#[tokio::test]
async fn the_delivered_codes_drive_the_whole_alias_collision_chain() {
    let router = router();
    let queue = sqs(
        &router,
        "CreateQueue",
        &json!({ "QueueName": "alias-chain-codes" }),
    )
    .await;
    let queue_url = queue["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateQueue must mint a URL, got {queue}"))
        .to_string();
    let created = kms(
        &router,
        "CreateKey",
        &json!({ "Description": "the custom sender's key" }),
    )
    .await;
    let key_arn = created["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateKey must mint a key ARN, got {created}"))
        .to_string();
    let function_arn = create_runtime_function(
        &router,
        "alias-chain-forwarder",
        &forwarder_deployment(&queue_url),
        FORWARDER,
    )
    .await;

    // The pool aliases and auto-verifies the address, and routes that medium's messages to the
    // function, with the key that wraps every code it hands over.
    let pool = ok(
        &router,
        "CreateUserPool",
        &json!({
            "PoolName": "alias-chain-pool",
            "AliasAttributes": ["email"],
            "AutoVerifiedAttributes": ["email"],
            "LambdaConfig": {
                "CustomEmailSender": { "LambdaVersion": "V1_0", "LambdaArn": function_arn },
                "KMSKeyID": key_arn,
            },
        }),
    )
    .await;
    let user_pool_id = pool["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPool must mint an id, got {pool}"))
        .to_string();
    let client = ok(
        &router,
        "CreateUserPoolClient",
        &json!({ "UserPoolId": user_pool_id, "ClientName": "alias-chain-app" }),
    )
    .await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPoolClient must mint a client id, got {client}"))
        .to_string();

    // The address is already the owner's VERIFIED alias: an administrative create, which sends
    // no message of its own.
    ok(
        &router,
        "AdminCreateUser",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": ALIAS_OWNER,
            "MessageAction": "SUPPRESS",
            "UserAttributes": [
                { "Name": "email", "Value": SHARED_ADDRESS },
                { "Name": "email_verified", "Value": "true" },
            ],
        }),
    )
    .await;

    // The registration itself is accepted and reports the delivery of its own code.
    let registered = ok(
        &router,
        "SignUp",
        &json!({
            "ClientId": client_id,
            "Username": REGISTRANT,
            "Password": GOOD_PASSWORD,
            "UserAttributes": [{ "Name": "email", "Value": SHARED_ADDRESS }],
        }),
    )
    .await;
    assert_eq!(
        (
            registered["UserConfirmed"].as_bool(),
            registered["CodeDeliveryDetails"]["DeliveryMedium"].as_str(),
            registered["CodeDeliveryDetails"]["AttributeName"].as_str(),
        ),
        (Some(false), Some("EMAIL"), Some("email")),
        "the registration must owe an emailed confirmation, got {registered}"
    );
    let sign_up_code = delivered_code(
        &router,
        "the registration's own code",
        &queue_url,
        &key_arn,
        SIGN_UP_SOURCE,
    )
    .await;

    // A value this pool delivered to nobody, of the form a delivered code has.
    let never_delivered = match sign_up_code.as_str() {
        "000000" => "111111".to_string(),
        _ => "000000".to_string(),
    };

    let steps = [
        Step {
            case: "a value the pool delivered to nobody",
            presents: Presents::AValueNeverDelivered,
            forces_the_alias: false,
            status: 400,
            refused: Some(("CodeMismatchException", MISMATCH_MESSAGE)),
            registrant_status: "UNCONFIRMED",
            owner_email_verified: "true",
        },
        Step {
            case: "the delivered code, with the alias left where it is",
            presents: Presents::TheSignUpCode,
            forces_the_alias: false,
            status: 400,
            refused: Some(("AliasExistsException", ALIAS_TAKEN_MESSAGE)),
            registrant_status: "UNCONFIRMED",
            owner_email_verified: "true",
        },
        Step {
            case: "the same delivered code again, now asking for the migration",
            presents: Presents::TheSignUpCode,
            forces_the_alias: true,
            status: 400,
            refused: Some(("ExpiredCodeException", EXPIRED_MESSAGE)),
            registrant_status: "UNCONFIRMED",
            owner_email_verified: "true",
        },
        Step {
            case: "the code the resend delivered, asking for the migration",
            presents: Presents::TheResentCode,
            forces_the_alias: true,
            status: 200,
            refused: None,
            registrant_status: "CONFIRMED",
            owner_email_verified: "false",
        },
    ];

    let mut resent_code: Option<String> = None;
    for step in &steps {
        let case = step.case;
        // The resend is made where the chain needs a code issued AFTER the refusal that spent
        // the first one, and it is delivered through the same function under its own stage.
        if matches!(step.presents, Presents::TheResentCode) && resent_code.is_none() {
            let resent = ok(
                &router,
                "ResendConfirmationCode",
                &json!({ "ClientId": client_id, "Username": REGISTRANT }),
            )
            .await;
            assert_eq!(
                (
                    resent["CodeDeliveryDetails"]["DeliveryMedium"].as_str(),
                    resent["CodeDeliveryDetails"]["AttributeName"].as_str(),
                ),
                (Some("EMAIL"), Some("email")),
                "case {case:?}: the resend must report the delivery it made, got {resent}"
            );
            let code = delivered_code(&router, case, &queue_url, &key_arn, RESEND_SOURCE).await;
            assert_ne!(
                code, sign_up_code,
                "case {case:?}: the resend must deliver a code of its own, got the registration's"
            );
            resent_code = Some(code);
        }

        let presented = match step.presents {
            Presents::AValueNeverDelivered => never_delivered.clone(),
            Presents::TheSignUpCode => sign_up_code.clone(),
            Presents::TheResentCode => resent_code
                .clone()
                .unwrap_or_else(|| panic!("case {case:?}: the resend's code was not read")),
        };
        let (status, answered) = cognito(
            &router,
            "ConfirmSignUp",
            &json!({
                "ClientId": client_id,
                "Username": REGISTRANT,
                "ConfirmationCode": presented,
                "ForceAliasCreation": step.forces_the_alias,
            }),
        )
        .await;
        match step.refused {
            None => assert_eq!(
                status, step.status,
                "case {case:?}: expected {}, got {status} with {answered}",
                step.status
            ),
            Some((class, sentence)) => assert_eq!(
                (status, refusal(&answered)),
                (step.status, (class.to_string(), sentence.to_string())),
                "case {case:?}: expected {} {class}, got {status} with {answered}",
                step.status
            ),
        }

        // What the two accounts hold once this step has been answered: the alias stays with its
        // owner until a step migrates it, and the registration stays unconfirmed until one
        // completes it.
        assert_eq!(
            status_of(&router, &user_pool_id, REGISTRANT).await,
            step.registrant_status,
            "case {case:?}: expected the registrant to be {}",
            step.registrant_status
        );
        assert_eq!(
            attribute_of(&router, &user_pool_id, ALIAS_OWNER, "email_verified").await,
            step.owner_email_verified,
            "case {case:?}: expected the previous holder's email_verified to read {}",
            step.owner_email_verified
        );
        assert_eq!(
            attribute_of(&router, &user_pool_id, ALIAS_OWNER, "email").await,
            SHARED_ADDRESS,
            "case {case:?}: the previous holder keeps its own address whatever the step did"
        );
    }

    // The completed registration holds the alias: its own address is verified, and the account
    // is reachable under the value the pool aliases.
    assert_eq!(
        attribute_of(&router, &user_pool_id, REGISTRANT, "email_verified").await,
        "true",
        "the completed confirmation must verify the registrant's address"
    );
    let by_alias = ok(
        &router,
        "AdminGetUser",
        &json!({ "UserPoolId": user_pool_id, "Username": SHARED_ADDRESS }),
    )
    .await;
    assert_eq!(
        by_alias["Username"].as_str(),
        Some(REGISTRANT),
        "the migrated alias must resolve to the account that took it, got {by_alias}"
    );
}

/// The code the next delivery on `queue_url` carried, with the trigger source and the account
/// it names asserted: the function relays the message as this service wrote it, so the code is
/// recovered from that message by a holder of the pool's key and from nothing else.
async fn delivered_code(
    router: &MultiServiceRouter,
    case: &str,
    queue_url: &str,
    key_arn: &str,
    source: &str,
) -> String {
    let report = next_report(router, case, queue_url).await;
    assert_eq!(
        (report["source"].as_str(), report["user"].as_str()),
        (Some(source), Some(REGISTRANT)),
        "case {case:?}: expected this stage's own delivery for the registrant, got {report}"
    );
    let encrypted = report["code"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a code in the delivery, got {report}"));
    let code = opened_code(router, case, encrypted, key_arn).await;
    assert!(
        code.len() == VERIFICATION_CODE_DIGITS && code.chars().all(|digit| digit.is_ascii_digit()),
        "case {case:?}: expected the {VERIFICATION_CODE_DIGITS} digits a confirmation code \
         carries, got {code:?}"
    );
    code
}

/// What `AdminGetUser` reports `attribute` as for `username`, or `<absent>`.
async fn attribute_of(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    username: &str,
    attribute: &str,
) -> String {
    let read = ok(
        router,
        "AdminGetUser",
        &json!({ "UserPoolId": user_pool_id, "Username": username }),
    )
    .await;
    read["UserAttributes"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|held| held["Name"].as_str() == Some(attribute))
        .and_then(|held| held["Value"].as_str())
        .unwrap_or("<absent>")
        .to_string()
}

/// What `AdminGetUser` reports as `username`'s status.
async fn status_of(router: &MultiServiceRouter, user_pool_id: &str, username: &str) -> String {
    let read = ok(
        router,
        "AdminGetUser",
        &json!({ "UserPoolId": user_pool_id, "Username": username }),
    )
    .await;
    read["UserStatus"]
        .as_str()
        .unwrap_or("<absent>")
        .to_string()
}
