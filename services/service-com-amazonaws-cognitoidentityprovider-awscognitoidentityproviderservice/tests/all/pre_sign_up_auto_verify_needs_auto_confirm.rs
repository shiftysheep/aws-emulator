// SPDX-License-Identifier: CC0-1.0

//! What a pre-sign-up reply that asks for a registrant's value to be taken as verified while
//! leaving that registrant's own confirmation to be answered leaves the registering operation
//! to answer.
//!
//! RULE: a value is taken as verified for a registrant whose account the pool itself vouches
//! for, which is the account the reply also bypassed the confirmation of — a registrant still
//! owing the answer that proves it signed itself up has had nothing proven — so a reply
//! asking for a verification (`autoVerifyEmail`, `autoVerifyPhone`) without the bypass
//! (`autoConfirmUser`) is a reply the registering operation cannot act on: it answers its
//! modelled `InvalidLambdaResponseException` ("Amazon Cognito encounters an invalid Lambda
//! response", this service's model, HTTP 400) with the one fixed sentence that states the
//! combination, and stores no account at all. The reply is read the same way whichever
//! verifiable value it names, and what it asks for is about the REGISTRANT's own registration
//! (`SignUp.ValidationData`: a function "can automatically confirm and verify select users"),
//! so the administrative create drops it and is not refused by it.
//!
//! The rows span what the rule generalises over: WHICH verifiable value the reply names
//! (`email` and `phone_number`, the two values of `VerifiedAttributeType`), how many of them
//! it names at once, whether the bypass travels with them, a reply that asks for the bypass
//! alone and one that asks for nothing (neither of which vouches for a value, so neither is
//! refused), and the stage that drops what the reply asked for. Every refused row also
//! asserts the other half — the pool holds no account the refused registration proposed,
//! reported as `UserNotFoundException` — and every served row reads the account back, so the
//! rule refuses the reply this service cannot act on and still applies the one it can.
//!
//! Every row runs a REAL `python3.12` deployment package through the trigger dispatch, over
//! the fixture the sibling suite `crate::pre_token_generation_overrides` owns, so the reply
//! each row is refused or served for is that function's own return value. Nothing here
//! asserts a value baked into the service: the pool id, the client id and the function ARN
//! all come back from the state the setup calls created.

use serde_json::{json, Value};

use crate::pre_token_generation_overrides::{
    cognito, ok, pool_with_client, router, running_function, GOOD_PASSWORD,
};

/// The modelled error a reply this service cannot act on is reported as.
const INVALID_LAMBDA_RESPONSE: &str = "InvalidLambdaResponseException";

/// The modelled error a read of an account the pool does not hold is reported as, and the one
/// fixed sentence it states — written out here rather than taken from the service's own
/// constant, so the wording has something to be wrong about.
const USER_NOT_FOUND: &str = "UserNotFoundException";
const USER_NOT_FOUND_MESSAGE: &str = "User does not exist.";

/// The one sentence a reply asking for a verification without the bypass is refused with:
/// Amazon Cognito names the two values a pool verifies and the bypass they travel with, and
/// quotes nothing of the reply or of the registration. Written out here rather than taken
/// from the service's own constant, so the wording has something to be wrong about.
const AUTO_VERIFY_NEEDS_AUTO_CONFIRM: &str =
    "Phone or email cannot be auto verified, when user is not being auto confirmed.";

/// A phone number in the E.164 form `phone_number` values take.
const PHONE_NUMBER: &str = "+12065550142";

/// The handler every row runs: it asks for the members the registration's own `ClientMetadata`
/// named, which is the one place a row states what the reply says.
///
/// It imports nothing: every name it uses is the language's own.
const ASKING_HANDLER: &str = r#"
ASKABLE = ("autoConfirmUser", "autoVerifyEmail", "autoVerifyPhone")


def lambda_handler(event, context):
    asked = event["request"].get("clientMetadata") or {}
    for member in ASKABLE:
        if asked.get(member) == "yes":
            event["response"][member] = True
    return event
"#;

/// The error code of a Cognito error body (`__type`), without its namespace, and its message.
fn refusal(body: &Value) -> (String, String) {
    (
        body.get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string(),
        body.get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
    )
}

/// `ClientMetadata` as the wire carries it: one statement per member the reply is to set.
fn client_metadata(asked: &[&str]) -> Value {
    Value::Object(
        asked
            .iter()
            .map(|member| ((*member).to_string(), json!("yes")))
            .collect(),
    )
}

/// The value of the stored attribute `name` of an account a read answered with, or `None`
/// where the account carries none.
fn stored_attribute(read: &Value, name: &str) -> Option<String> {
    read["UserAttributes"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|attribute| attribute["Name"] == json!(name))
        .and_then(|attribute| attribute["Value"].as_str())
        .map(str::to_string)
}

/// One row: what the reply asks for, whether the registration is the administrative create
/// that drops it, and what the registering operation then answers.
struct Row {
    case: &'static str,
    /// The response members the function sets.
    asked: &'static [&'static str],
    /// Whether the registration is the ADMINISTRATIVE create, which drops what the reply
    /// asked for.
    administrative: bool,
    /// Whether the account is stored at all.
    served: bool,
    /// The status the stored account reads back in, for a row that is served.
    stored_status: &'static str,
    /// The verified flags the stored account must then carry, for a row that is served.
    flags: &'static [&'static str],
}

/// RULE: a reply asking for a value to be taken as verified without bypassing the registrant's
/// own confirmation registers nobody and is reported as an invalid Lambda response; the same
/// reply carrying the bypass is served and the values it vouched for read back verified.
#[tokio::test]
async fn a_reply_verifying_a_value_without_the_bypass_registers_nobody() {
    let router = router();
    let function = running_function(&router, "pre-sign-up-auto-confirm", ASKING_HANDLER).await;
    let (user_pool_id, client_id) =
        pool_with_client(&router, "auto-confirm", json!({ "PreSignUp": function })).await;

    let rows: &[Row] = &[
        Row {
            case: "a reply verifying the email without bypassing the confirmation",
            asked: &["autoVerifyEmail"],
            administrative: false,
            served: false,
            stored_status: "",
            flags: &[],
        },
        Row {
            case: "a reply verifying the phone number without bypassing the confirmation",
            asked: &["autoVerifyPhone"],
            administrative: false,
            served: false,
            stored_status: "",
            flags: &[],
        },
        Row {
            case: "a reply verifying both values without bypassing the confirmation",
            asked: &["autoVerifyEmail", "autoVerifyPhone"],
            administrative: false,
            served: false,
            stored_status: "",
            flags: &[],
        },
        Row {
            case: "a reply verifying the email and bypassing the confirmation",
            asked: &["autoConfirmUser", "autoVerifyEmail"],
            administrative: false,
            served: true,
            stored_status: "CONFIRMED",
            flags: &["email_verified"],
        },
        Row {
            case: "a reply verifying the phone number and bypassing the confirmation",
            asked: &["autoConfirmUser", "autoVerifyPhone"],
            administrative: false,
            served: true,
            stored_status: "CONFIRMED",
            flags: &["phone_number_verified"],
        },
        Row {
            case: "a reply verifying both values and bypassing the confirmation",
            asked: &["autoConfirmUser", "autoVerifyEmail", "autoVerifyPhone"],
            administrative: false,
            served: true,
            stored_status: "CONFIRMED",
            flags: &["email_verified", "phone_number_verified"],
        },
        Row {
            case: "a reply bypassing the confirmation alone, which vouches for no value",
            asked: &["autoConfirmUser"],
            administrative: false,
            served: true,
            stored_status: "CONFIRMED",
            flags: &[],
        },
        Row {
            case: "a reply that asks for nothing at all",
            asked: &[],
            administrative: false,
            served: true,
            stored_status: "UNCONFIRMED",
            flags: &[],
        },
        Row {
            case: "the administrative create, which drops what the reply asked for",
            asked: &["autoVerifyEmail"],
            administrative: true,
            served: true,
            stored_status: "FORCE_CHANGE_PASSWORD",
            flags: &[],
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let username = format!("registrant{index}");
        let email = format!("{username}@example.test");
        // Every registration carries BOTH verifiable values, so no row is refused for a value
        // the registration failed to submit: what each row varies is the reply alone.
        let attributes = json!([
            { "Name": "email", "Value": email },
            { "Name": "phone_number", "Value": PHONE_NUMBER },
        ]);
        let request = if row.administrative {
            json!({
                "UserPoolId": user_pool_id,
                "Username": username,
                "MessageAction": "SUPPRESS",
                "UserAttributes": attributes,
                "ClientMetadata": client_metadata(row.asked),
            })
        } else {
            json!({
                "ClientId": client_id,
                "Username": username,
                "Password": GOOD_PASSWORD,
                "UserAttributes": attributes,
                "ClientMetadata": client_metadata(row.asked),
            })
        };
        let operation = if row.administrative {
            "AdminCreateUser"
        } else {
            "SignUp"
        };
        let (status, answered) = cognito(&router, operation, &request).await;

        if row.served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the registration to be served, got {status} with \
                 {answered}"
            );
        } else {
            let (code, message) = refusal(&answered);
            assert_eq!(
                (status, code.as_str(), message.as_str()),
                (400, INVALID_LAMBDA_RESPONSE, AUTO_VERIFY_NEEDS_AUTO_CONFIRM),
                "case {case:?}: expected the reply to be reported as one this service cannot \
                 act on, got {status} {code:?} {message:?} with {answered}"
            );
            assert!(
                answered.get("UserSub").is_none(),
                "case {case:?}: expected no registration to be reported, got {answered}"
            );
        }

        // The other half: a refused registration stored no account at all, so a read of the
        // username it proposed reports the pool holding none.
        let (read_status, read) = cognito(
            &router,
            "AdminGetUser",
            &json!({ "UserPoolId": user_pool_id, "Username": username }),
        )
        .await;
        if !row.served {
            let (code, message) = refusal(&read);
            assert_eq!(
                (read_status, code.as_str(), message.as_str()),
                (400, USER_NOT_FOUND, USER_NOT_FOUND_MESSAGE),
                "case {case:?}: expected the pool to hold no such account, got {read_status} \
                 {code:?} {message:?} with {read}"
            );
            continue;
        }
        assert_eq!(
            read_status, 200,
            "case {case:?}: expected the pool to hold the account, got {read_status} with {read}"
        );
        assert_eq!(
            read["UserStatus"],
            json!(row.stored_status),
            "case {case:?}: expected the stored account to read back {:?}, got {read}",
            row.stored_status
        );
        // A served row carries exactly the flags its reply vouched for: a flag the reply did
        // not ask for vouches for nothing.
        for flag in ["email_verified", "phone_number_verified"] {
            let held = stored_attribute(&read, flag);
            let vouched = row.flags.contains(&flag);
            let actual = held.as_deref() == Some("true");
            assert_eq!(
                actual, vouched,
                "case {case:?}: expected {flag} vouched for={vouched}, got {held:?} in {read}"
            );
        }
    }
}

/// RULE: the refusal is decided BEFORE anything is stored, so the username a refused
/// registration proposed is still free — the SAME registration, whose reply now bypasses the
/// confirmation as well, is served under that very username and reads back confirmed with the
/// value it vouched for verified.
#[tokio::test]
async fn a_refused_registration_leaves_its_username_free_for_one_whose_reply_bypasses() {
    let router = router();
    let function =
        running_function(&router, "pre-sign-up-auto-confirm-retry", ASKING_HANDLER).await;
    let (user_pool_id, client_id) = pool_with_client(
        &router,
        "auto-confirm-retry",
        json!({ "PreSignUp": function }),
    )
    .await;

    // The rows differ along WHICH verifiable value the reply vouches for and how many of them
    // it names.
    let rows: &[(&str, &[&str], &[&str])] = &[
        (
            "a reply vouching for the email",
            &["autoVerifyEmail"],
            &["email_verified"],
        ),
        (
            "a reply vouching for the phone number",
            &["autoVerifyPhone"],
            &["phone_number_verified"],
        ),
        (
            "a reply vouching for both values",
            &["autoVerifyEmail", "autoVerifyPhone"],
            &["email_verified", "phone_number_verified"],
        ),
    ];

    for (index, (case, asked, flags)) in rows.iter().enumerate() {
        let username = format!("retrying{index}");
        let email = format!("{username}@example.test");
        let registration = json!({
            "ClientId": client_id,
            "Username": username,
            "Password": GOOD_PASSWORD,
            "UserAttributes": [
                { "Name": "email", "Value": email },
                { "Name": "phone_number", "Value": PHONE_NUMBER },
            ],
            "ClientMetadata": client_metadata(asked),
        });

        // The registration the reply cannot be acted on for.
        let (status, answered) = cognito(&router, "SignUp", &registration).await;
        let (code, message) = refusal(&answered);
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, INVALID_LAMBDA_RESPONSE, AUTO_VERIFY_NEEDS_AUTO_CONFIRM),
            "case {case:?}: expected the reply to be reported as one this service cannot act \
             on, got {status} {code:?} {message:?} with {answered}"
        );

        // The SAME registration, whose reply now bypasses the confirmation too, is served
        // under the username the refused one proposed.
        let mut retried = registration.clone();
        let mut bypassing: Vec<&str> = vec!["autoConfirmUser"];
        bypassing.extend_from_slice(asked);
        retried["ClientMetadata"] = client_metadata(&bypassing);
        let served = ok(&router, "SignUp", &retried).await;
        assert_eq!(
            served["UserConfirmed"],
            json!(true),
            "case {case:?}: expected the bypassed confirmation to be reported, got {served}"
        );

        let stored = ok(
            &router,
            "AdminGetUser",
            &json!({ "UserPoolId": user_pool_id, "Username": username }),
        )
        .await;
        assert_eq!(
            stored["UserStatus"],
            json!("CONFIRMED"),
            "case {case:?}: expected the stored account to owe no confirmation, got {stored}"
        );
        for flag in *flags {
            let held = stored_attribute(&stored, flag);
            assert_eq!(
                held.as_deref(),
                Some("true"),
                "case {case:?}: expected {flag} to vouch for the submitted value, got {stored}"
            );
        }
    }
}
