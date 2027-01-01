// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets a request to Amazon Polly perform the action it asks for — driven end
//! to end over this service's `restJson1` surface, with the IAM store of the SAME shared
//! engine holding the documents in force on the caller.
//!
//! RULE: every request is authorized at the IAM layer BEFORE the service judges the request
//! or reads and writes anything, as `polly:<OperationName>` on the resource the request
//! ADDRESSES — the ARN of each lexicon or voice it names, and `*` for an action that names
//! no resource — with the condition context the request answers: `aws:ResourceTag/<key>`
//! from the tags the addressed resource holds, and `aws:RequestTag/<key>` with `aws:TagKeys`
//! from the tags the request carries. An explicit `Deny` wins, an `Allow` about the request
//! grants it, and with neither the request falls to IAM's default deny. A refused request
//! performs NOTHING and is answered `AccessDeniedException` with IAM's own sentence: the
//! caller, the action, the resource it addressed where the action has one, and which of
//! IAM's rules refused.
//!
//! The rows span what the rule generalises over: the SHAPE of the grant (none, a wildcard
//! action, one scoped to a resource ARN, an explicit deny), the CONDITION KEY it is narrowed
//! by (a tag the resource holds, a tag the request carries, the key set it names), the
//! operation (a read, a create, a listing, a catalog read, synthesis), and the NUMBER of
//! resources one request names (none, one, several).
//!
//! The user, its access key and its inline policy live in the IAM store of the shared engine
//! — the records `iam:CreateUser`, `iam:CreateAccessKey` and `iam:PutUserPolicy` write — so
//! the documents under test are the ones that service holds and the principal is the one the
//! credential belongs to. Every fixture a row acts on is created by the ACCOUNT's own
//! credential, which holds no policies, so it is not what a row is deciding.

use std::collections::BTreeMap;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;

use crate::lexicons_and_speech::{error_code, json as body_of, pls, Polly, ACCOUNT, ACCOUNT_KEY_ID, REGION};

/// The IAM user every row is judged as, the access key id it signs with, and the name of
/// the inline policy it carries.
const USER_NAME: &str = "polly-operator";
const USER_KEY_ID: &str = "AKIAEXAMPLEPOLLYUSER";
const POLICY_NAME: &str = "inline";

/// The status and the error code an unauthorized request is refused with: the AWS common
/// `AccessDeniedException`, which is what an operation whose own model declares no
/// authorization error answers (`crate::scaffolded::ACCESS_DENIED_STATUS`).
const DENIED: (u16, &str) = (400, "AccessDeniedException");

/// A PLS document every lexicon fixture is stored with; its content is not what a row
/// decides.
fn lexicon_content() -> String {
    pls("ipa", "en-US", 1)
}

/// The IAM user's ARN, as IAM holds it and a refusal names it.
fn user_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:user/{USER_NAME}")
}

/// The ARN of the lexicon `name` in the Region every row signs for.
fn lexicon_arn(name: &str) -> String {
    format!("arn:aws:polly:{REGION}:{ACCOUNT}:lexicon/{name}")
}

/// Record the user and the key record that maps [`USER_KEY_ID`] to it, as `iam:CreateUser`
/// and `iam:CreateAccessKey` record them, and put `document` on it as its one inline policy
/// (`None` for a user carrying no policy at all), as `iam:PutUserPolicy` does.
fn given_user_policy(polly: &Polly, document: Option<&Value>) {
    let minted = ::aws_smithy_types::DateTime::from_secs(0);
    let store = iam::service_state(&**polly.engine()).expect("the IAM store");
    let mut store = store.lock();
    store.users.insert(
        iam::name_key(USER_NAME),
        ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::User {
            path: "/".to_string(),
            user_name: USER_NAME.to_string(),
            user_id: "AIDAEXAMPLEPOLLYUSERID".to_string(),
            arn: user_arn(),
            create_date: minted,
            password_last_used: None,
            permissions_boundary: None,
            tags: None,
        },
    );
    store.access_keys.insert(
        USER_KEY_ID.to_string(),
        iam::AccessKeyRecord {
            user_key: iam::name_key(USER_NAME),
            status: iam::ACCESS_KEY_ACTIVE_STATUS.to_string(),
            create_date: minted,
        },
    );
    store.user_inline_policies.remove(&iam::name_key(USER_NAME));
    if let Some(document) = document {
        store.user_inline_policies.insert(
            iam::name_key(USER_NAME),
            BTreeMap::from([(
                iam::name_key(POLICY_NAME),
                iam::InlinePolicy {
                    policy_name: POLICY_NAME.to_string(),
                    policy_document: document.to_string(),
                },
            )]),
        );
    }
}

/// One call signed with [`USER_KEY_ID`] — the principal every row is judged as.
async fn call_as_user(
    polly: &Polly,
    method: &str,
    path: &str,
    body: &Value,
) -> http::Response<Bytes> {
    let payload = if body.is_null() {
        Vec::new()
    } else {
        body.to_string().into_bytes()
    };
    polly
        .call_bytes_as(
            USER_KEY_ID,
            REGION,
            method,
            path,
            &[("content-type", "application/json")],
            payload,
        )
        .await
}

/// A document allowing `actions` on `resource`, optionally only under `condition`.
fn allow(actions: Value, resource: &str, condition: Option<Value>) -> Value {
    statement("Allow", actions, resource, condition)
}

/// One statement of either effect.
fn statement(effect: &str, actions: Value, resource: &str, condition: Option<Value>) -> Value {
    let mut statement = json!({
        "Effect": effect,
        "Action": actions,
        "Resource": resource,
    });
    if let Some(condition) = condition {
        statement["Condition"] = condition;
    }
    json!({ "Version": "2012-10-17", "Statement": [statement] })
}

/// A document carrying several statements, in the order given.
fn document(statements: Vec<Value>) -> Value {
    json!({ "Version": "2012-10-17", "Statement": statements })
}

/// The sentence IAM refuses a request no statement in force allows with: with the resource
/// clause for an action that addresses one, and without it for an action that addresses
/// none.
fn default_deny(action: &str, resource: Option<&str>) -> String {
    refusal(
        action,
        resource,
        &format!("because no identity-based policy allows the {action} action"),
    )
}

/// The sentence IAM refuses a request an explicit `Deny` covers with.
fn explicit_deny(action: &str, resource: Option<&str>) -> String {
    refusal(
        action,
        resource,
        "with an explicit deny in an identity-based policy",
    )
}

/// IAM's sentence: the caller, the action, the resource where the action has one, and which
/// of IAM's rules refused.
fn refusal(action: &str, resource: Option<&str>, reason: &str) -> String {
    let user = user_arn();
    match resource {
        Some(resource) => format!(
            "User: {user} is not authorized to perform: {action} on resource: {resource} {reason}"
        ),
        None => format!("User: {user} is not authorized to perform: {action} {reason}"),
    }
}

/// The `message` an error response carries.
fn error_message(response: &http::Response<Bytes>) -> String {
    let body = body_of(response);
    for key in ["message", "Message"] {
        if let Some(message) = body.get(key).and_then(Value::as_str) {
            return message.to_string();
        }
    }
    format!("<no message in {body:?}>")
}

/// Assert `response` is the unauthorized refusal carrying `expected_message`.
fn assert_refused(case: &str, response: &http::Response<Bytes>, expected_message: &str) {
    assert_eq!(
        (response.status().as_u16(), error_code(response)),
        (DENIED.0, DENIED.1.to_string()),
        "case {case:?}: expected {DENIED:?}, got {} {:?}",
        response.status().as_u16(),
        body_of(response)
    );
    let actual = error_message(response);
    assert_eq!(
        actual, expected_message,
        "case {case:?}: expected IAM's own sentence, got {actual:?}"
    );
}

/// Assert `response` was SERVED: the gate let it through, whatever the handler then said.
fn assert_served(case: &str, response: &http::Response<Bytes>) {
    assert_eq!(
        response.status().as_u16(),
        200,
        "case {case:?}: expected the call to be authorized and served, got {} {:?}",
        response.status().as_u16(),
        String::from_utf8_lossy(&response.body()[..response.body().len().min(200)])
    );
}

/// Store the lexicon `name` with `tags`, as the ACCOUNT — whose own credential carries no
/// identity-based policy, so the fixture is not what a row decides.
async fn given_lexicon(polly: &Polly, name: &str, tags: Option<Value>) {
    let mut request = json!({ "Content": lexicon_content() });
    if let Some(tags) = tags {
        request["Tags"] = tags;
    }
    let response = polly
        .call_bytes_as(
            ACCOUNT_KEY_ID,
            REGION,
            "PUT",
            &format!("/v1/lexicons/{name}"),
            &[("content-type", "application/json")],
            request.to_string().into_bytes(),
        )
        .await;
    assert_eq!(
        response.status().as_u16(),
        200,
        "the fixture lexicon {name} must be stored, got {:?}",
        body_of(&response)
    );
}

/// Whether the ACCOUNT can read the lexicon `name` back: `Some(status)` of the read, so a
/// row can tell a lexicon that was stored from one that was not.
async fn lexicon_read_status(polly: &Polly, name: &str) -> (u16, String) {
    let response = polly
        .call_bytes_as(
            ACCOUNT_KEY_ID,
            REGION,
            "GET",
            &format!("/v1/lexicons/{name}"),
            &[("content-type", "application/json")],
            Vec::new(),
        )
        .await;
    let status = response.status().as_u16();
    if status == 200 {
        return (status, String::new());
    }
    (status, error_code(&response))
}

/// RULE: a request addressing ONE lexicon is decided on that lexicon's own ARN, with the
/// tags the lexicon HOLDS answering `aws:ResourceTag/<key>` — so a grant conditioned on a
/// resource tag admits exactly the lexicons carrying it, and a refused read reports nothing
/// about the lexicon.
///
/// The rows span the resource tag the addressed lexicon carries (the value the grant names,
/// another value, no such tag at all), the operator the clause is written with, and the two
/// rules a refusal can rest on (nothing allows it, an explicit deny covers it).
#[tokio::test]
async fn a_lexicon_read_is_decided_by_the_tags_that_lexicon_holds() {
    let polly = Polly::new();
    given_lexicon(&polly, "Speech", Some(json!({ "team": "speech" }))).await;
    given_lexicon(&polly, "Music", Some(json!({ "team": "music" }))).await;
    given_lexicon(&polly, "Plain", None).await;

    let every_lexicon = lexicon_arn("*");
    let get = "polly:GetLexicon";
    // (case, the document in force, the lexicon read, the expected answer)
    let rows: Vec<(&str, Value, &str, Option<String>)> = vec![
        (
            "the lexicon carries the tag the grant names",
            allow(
                json!(get),
                &every_lexicon,
                Some(json!({ "StringEquals": { "aws:ResourceTag/team": "speech" } })),
            ),
            "Speech",
            None,
        ),
        (
            "the lexicon carries another value for that tag",
            allow(
                json!(get),
                &every_lexicon,
                Some(json!({ "StringEquals": { "aws:ResourceTag/team": "speech" } })),
            ),
            "Music",
            Some(default_deny(get, Some(&lexicon_arn("Music")))),
        ),
        (
            "the lexicon carries no such tag",
            allow(
                json!(get),
                &every_lexicon,
                Some(json!({ "StringEquals": { "aws:ResourceTag/team": "speech" } })),
            ),
            "Plain",
            Some(default_deny(get, Some(&lexicon_arn("Plain")))),
        ),
        (
            "a pattern clause the tag satisfies",
            allow(
                json!(get),
                &every_lexicon,
                Some(json!({ "StringLike": { "aws:ResourceTag/team": "spe*" } })),
            ),
            "Speech",
            None,
        ),
        (
            "an explicit deny on the tag the lexicon carries",
            document(vec![
                json!({ "Effect": "Allow", "Action": get, "Resource": "*" }),
                json!({
                    "Effect": "Deny",
                    "Action": get,
                    "Resource": every_lexicon,
                    "Condition": { "StringEquals": { "aws:ResourceTag/team": "music" } },
                }),
            ]),
            "Music",
            Some(explicit_deny(get, Some(&lexicon_arn("Music")))),
        ),
        (
            "a grant scoped to another lexicon's ARN",
            allow(json!(get), &lexicon_arn("Speech"), None),
            "Music",
            Some(default_deny(get, Some(&lexicon_arn("Music")))),
        ),
        (
            "no document at all",
            json!({ "Version": "2012-10-17", "Statement": [] }),
            "Speech",
            Some(default_deny(get, Some(&lexicon_arn("Speech")))),
        ),
    ];

    for (case, document, name, expected) in rows {
        given_user_policy(&polly, Some(&document));
        let response = call_as_user(&polly, "GET", &format!("/v1/lexicons/{name}"), &Value::Null)
            .await;
        match expected {
            Some(message) => {
                assert_refused(case, &response, &message);
                assert!(
                    !String::from_utf8_lossy(response.body()).contains("LexiconArn"),
                    "case {case:?}: a refused read must report nothing about the lexicon, got \
                     {:?}",
                    body_of(&response)
                );
            }
            None => assert_served(case, &response),
        }
    }
}

/// RULE: an action that names no resource is authorized on `*`, so a grant scoped to a
/// resource ARN is not about it, and its refusal states NO resource clause.
///
/// The rows span every operation of this service that addresses no resource of its own, and
/// both shapes of grant: one scoped to this account's lexicon ARNs, which is about none of
/// them, and one on every resource, which is about all of them.
#[tokio::test]
async fn a_resource_less_action_is_authorized_on_every_resource() {
    let polly = Polly::new();
    let every_lexicon = lexicon_arn("*");
    // (case, the action, the method and path the call is made at)
    let calls: &[(&str, &str, &str, &str)] = &[
        (
            "the voice catalog",
            "polly:DescribeVoices",
            "GET",
            "/v1/voices?LanguageCode=en-US",
        ),
        (
            "the lexicon listing",
            "polly:ListLexicons",
            "GET",
            "/v1/lexicons",
        ),
        (
            "the task listing",
            "polly:ListSpeechSynthesisTasks",
            "GET",
            "/v1/synthesisTasks?MaxResults=1",
        ),
    ];

    for (case, action, method, path) in calls {
        // Scoped to lexicon ARNs: the statement is about no resource-less action at all.
        given_user_policy(
            &polly,
            Some(&allow(json!(action), &every_lexicon, None)),
        );
        let refused = call_as_user(&polly, method, path, &Value::Null).await;
        assert_refused(
            &format!("{case} under a lexicon-scoped grant"),
            &refused,
            &default_deny(action, None),
        );
        // The same action granted on every resource is served.
        given_user_policy(&polly, Some(&allow(json!(action), "*", None)));
        let served = call_as_user(&polly, method, path, &Value::Null).await;
        assert_served(&format!("{case} under a grant on every resource"), &served);
    }
}

/// RULE: a create is decided by the tags the REQUEST carries (`aws:RequestTag/<key>` and
/// `aws:TagKeys`), a create that carries tags performs the TAGGING action as well as its
/// own, and a refused create stores NOTHING — a later read finds no such lexicon.
///
/// The rows span the tags the request carries (the value the grant names, another value,
/// none at all) and the two actions a tagged create performs, granted and withheld.
#[tokio::test]
async fn a_create_is_decided_by_the_tags_it_carries_and_stores_nothing_when_refused() {
    let polly = Polly::new();
    let every_lexicon = lexicon_arn("*");
    let put = "polly:PutLexicon";
    let tag = "polly:TagResource";
    let tag_scoped = allow(
        json!([put, tag]),
        &every_lexicon,
        Some(json!({ "StringEquals": { "aws:RequestTag/team": "speech" } })),
    );
    // One row: the document in force, the lexicon the put names, the tags it carries, and
    // the refusal expected of it (`None` for a put the documents allow).
    struct Row {
        case: &'static str,
        document: Value,
        name: &'static str,
        tags: Option<Value>,
        refusal: Option<String>,
    }
    let row = |case, document, name, tags, refusal| Row {
        case,
        document,
        name,
        tags,
        refusal,
    };
    let rows: Vec<Row> = vec![
        row(
            "the request carries the tag the grant names",
            tag_scoped.clone(),
            "Tagged",
            Some(json!({ "team": "speech" })),
            None,
        ),
        row(
            "the request carries another value for that tag",
            tag_scoped.clone(),
            "Mistagged",
            Some(json!({ "team": "music" })),
            Some(default_deny(put, Some(&lexicon_arn("Mistagged")))),
        ),
        row(
            "the request carries no tag at all",
            tag_scoped.clone(),
            "Untagged",
            None,
            Some(default_deny(put, Some(&lexicon_arn("Untagged")))),
        ),
        row(
            "a tagged create with the tagging action withheld",
            allow(json!(put), &every_lexicon, None),
            "Unlabelled",
            Some(json!({ "team": "speech" })),
            Some(default_deny(tag, Some(&lexicon_arn("Unlabelled")))),
        ),
        row(
            "an untagged create performs no tagging action",
            allow(json!(put), &every_lexicon, None),
            "Bare",
            None,
            None,
        ),
        row(
            "a tagged create with both actions granted",
            allow(json!([put, tag]), &every_lexicon, None),
            "Labelled",
            Some(json!({ "team": "music" })),
            None,
        ),
    ];

    for Row {
        case,
        document,
        name,
        tags,
        refusal,
    } in rows
    {
        given_user_policy(&polly, Some(&document));
        let mut request = json!({ "Content": lexicon_content() });
        if let Some(tags) = &tags {
            request["Tags"] = tags.clone();
        }
        let response =
            call_as_user(&polly, "PUT", &format!("/v1/lexicons/{name}"), &request).await;
        let stored = match refusal {
            Some(message) => {
                assert_refused(case, &response, &message);
                false
            }
            None => {
                assert_served(case, &response);
                true
            }
        };
        let (status, code) = lexicon_read_status(&polly, name).await;
        if stored {
            assert_eq!(
                (status, code.as_str()),
                (200, ""),
                "case {case:?}: an authorized create must store the lexicon"
            );
        } else {
            assert_eq!(
                (status, code.as_str()),
                (404, "LexiconNotFoundException"),
                "case {case:?}: a refused create must store nothing"
            );
        }
    }
}

/// RULE: synthesis is authorized once per lexicon the request NAMES — so a request naming a
/// lexicon the caller may not use is refused whichever other lexicons it names beside it,
/// and the refusal names THAT lexicon — and on the resource-less form when it names none.
///
/// The rows span the number of lexicons one request names (none, one, two), which of them
/// the documents cover, and both rules a refusal can rest on.
#[tokio::test]
async fn synthesis_is_authorized_once_per_lexicon_it_names() {
    let polly = Polly::new();
    given_lexicon(&polly, "Allowed", None).await;
    given_lexicon(&polly, "Denied", None).await;
    let synthesize = "polly:SynthesizeSpeech";
    let denied_arn = lexicon_arn("Denied");

    // A grant on every resource with one lexicon explicitly denied.
    let with_explicit_deny = document(vec![
        json!({ "Effect": "Allow", "Action": synthesize, "Resource": "*" }),
        json!({ "Effect": "Deny", "Action": synthesize, "Resource": denied_arn }),
    ]);
    // A grant scoped to ONE lexicon's ARN, which is about no other resource.
    let one_lexicon_only = allow(json!(synthesize), &lexicon_arn("Allowed"), None);

    // (case, the document, the lexicons the request names, the expected answer)
    let rows: Vec<(&str, Value, Vec<&str>, Option<String>)> = vec![
        (
            "the denied lexicon alone",
            with_explicit_deny.clone(),
            vec!["Denied"],
            Some(explicit_deny(synthesize, Some(&denied_arn))),
        ),
        (
            "the denied lexicon beside an allowed one",
            with_explicit_deny.clone(),
            vec!["Allowed", "Denied"],
            Some(explicit_deny(synthesize, Some(&denied_arn))),
        ),
        (
            "only the allowed lexicon",
            with_explicit_deny.clone(),
            vec!["Allowed"],
            None,
        ),
        (
            "no lexicon at all, under a grant on every resource",
            with_explicit_deny.clone(),
            Vec::new(),
            None,
        ),
        (
            "no lexicon at all, under a grant scoped to one lexicon",
            one_lexicon_only.clone(),
            Vec::new(),
            Some(default_deny(synthesize, None)),
        ),
        (
            "another lexicon, under a grant scoped to one lexicon",
            one_lexicon_only.clone(),
            vec!["Denied"],
            Some(default_deny(synthesize, Some(&denied_arn))),
        ),
        (
            "the lexicon that grant names",
            one_lexicon_only.clone(),
            vec!["Allowed"],
            None,
        ),
    ];

    for (case, document, lexicons, expected) in rows {
        given_user_policy(&polly, Some(&document));
        let request = json!({
            "Text": "the rain in spain",
            "VoiceId": "Joanna",
            "OutputFormat": "pcm",
            "SampleRate": "8000",
            "LexiconNames": lexicons,
        });
        let response = call_as_user(&polly, "POST", "/v1/speech", &request).await;
        match expected {
            Some(message) => {
                assert_refused(case, &response, &message);
                // Nothing was rendered: a served synthesis answers the audio content type
                // and the billed character count, and a refused one carries neither.
                let content_type = response
                    .headers()
                    .get("content-type")
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or_default()
                    .to_string();
                assert!(
                    !content_type.starts_with("audio/"),
                    "case {case:?}: a refused synthesis must render no audio, got \
                     content-type {content_type:?}"
                );
                assert!(
                    response.headers().get("x-amzn-RequestCharacters").is_none(),
                    "case {case:?}: a refused synthesis must bill no characters, got {:?}",
                    response.headers()
                );
            }
            None => assert_served(case, &response),
        }
    }
}

/// RULE: the decision is taken BEFORE the handler judges the request's own input, so a
/// caller no document allows is told it is not authorized whatever it supplied — never that
/// the lexicon it named was unreadable or that the resource it addressed does not exist.
///
/// The rows span the refusals the handlers would otherwise answer for these inputs: a
/// document that is not a lexicon, and a resource ARN naming no resource this service tags.
/// (A request the MODEL itself rejects — a value outside an enumerated member — is refused
/// by the request boundary, which runs before any handler and so before this gate.)
#[tokio::test]
async fn the_decision_precedes_what_the_request_supplied() {
    let polly = Polly::new();
    // A document granting an unrelated action: nothing it states is about these calls.
    given_user_policy(
        &polly,
        Some(&allow(json!("polly:DescribeVoices"), "*", None)),
    );
    // One row: the action the call performs, the resource it addresses, and how the call is
    // made.
    struct Row {
        case: &'static str,
        action: &'static str,
        resource: String,
        method: &'static str,
        path: &'static str,
        body: Value,
    }
    let rows: Vec<Row> = vec![
        Row {
            case: "a document that is not a PLS lexicon",
            action: "polly:PutLexicon",
            resource: lexicon_arn("Broken"),
            method: "PUT",
            path: "/v1/lexicons/Broken",
            body: json!({ "Content": "not a lexicon" }),
        },
        Row {
            case: "a resource ARN of no resource this service tags",
            action: "polly:ListTagsForResource",
            resource: "arn:aws:polly:::nonsense".to_string(),
            method: "GET",
            path: "/v1/listTagsForResource?arn=arn%3Aaws%3Apolly%3A%3A%3Anonsense",
            body: Value::Null,
        },
        Row {
            case: "a lexicon this account does not hold",
            action: "polly:GetLexicon",
            resource: lexicon_arn("Absent"),
            method: "GET",
            path: "/v1/lexicons/Absent",
            body: Value::Null,
        },
    ];

    for Row {
        case,
        action,
        resource,
        method,
        path,
        body,
    } in &rows
    {
        let response = call_as_user(&polly, method, path, body).await;
        assert_refused(case, &response, &default_deny(action, Some(resource)));
    }
}
