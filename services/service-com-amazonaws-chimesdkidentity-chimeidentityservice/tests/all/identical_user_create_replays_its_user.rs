// SPDX-License-Identifier: CC0-1.0

//! What `CreateAppInstanceUser` answers for a user it has already created, end to end over
//! HTTP.
//!
//! The RULE pinned here: an `AppInstanceUserArn` is fully determined by the request — its
//! parent's ARN plus the `AppInstanceUserId` the caller chose
//! (`smithy_query(query="operation",operation="CreateAppInstanceUser")`) — so a create can
//! name a user that is already there. When the stored user carries exactly the members this
//! request carries, the resource the caller asked for exists as asked for: the create answers
//! 201 with that user's ARN, whatever `ClientRequestToken` it presents, and adds no second
//! user. Only a create that names the same id with a DIFFERENT member asks for another user
//! under an ARN already taken, and that is refused the modelled `ConflictException` (409)
//! carrying AWS's fixed already-exists sentence, with the stored user left exactly as it was.
//!
//! That is what makes the create idempotent for the retry a client actually makes: the
//! `@idempotencyToken` is minted per ATTEMPT, so a retry after a lost response arrives with a
//! fresh token and never as a token replay.
//!
//! The rows span what the rule generalises over: which members the create carries (`Name`
//! alone, `Metadata`, `ExpirationSettings`, `Tags`), whether the repeat presents the SAME
//! token or a fresh one, and — for the refusal — which single member the repeat changes.

use serde_json::{json, Value};

use crate::app_instance_lifecycle::{uri_encode, Emulator};

/// The `Message` AWS words an already-existing resource with.
const RESOURCE_ALREADY_EXISTS_MESSAGE: &str =
    "The resource that you are trying to create already exists.";

/// `POST /app-instance-users`.
async fn create_user(emulator: &Emulator, body: Value) -> (u16, Value) {
    emulator
        .call("POST", "/app-instance-users", Some(body))
        .await
}

/// Every `AppInstanceUserArn` `ListAppInstanceUsers` reports for `app_instance_arn`.
async fn listed_users(emulator: &Emulator, app_instance_arn: &str) -> Vec<String> {
    let (status, body) = emulator
        .call(
            "GET",
            &format!(
                "/app-instance-users?app-instance-arn={}",
                uri_encode(app_instance_arn)
            ),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "expected ListAppInstanceUsers to answer 200, got {status} {body:?}"
    );
    body["AppInstanceUsers"]
        .as_array()
        .unwrap_or_else(|| panic!("expected a user list, got {body:?}"))
        .iter()
        .filter_map(|user| user["AppInstanceUserArn"].as_str().map(str::to_string))
        .collect()
}

/// `GET /app-instance-users/{AppInstanceUserArn}`, as the members a create persists.
async fn described(emulator: &Emulator, arn: &str) -> (u16, Value) {
    let (status, body) = emulator
        .call(
            "GET",
            &format!("/app-instance-users/{}", uri_encode(arn)),
            None,
        )
        .await;
    (status, body["AppInstanceUser"].clone())
}

/// The request one create made, with every member `CreateAppInstanceUser` takes that the row
/// names.
fn user_body(
    app_instance_arn: &str,
    user_id: &str,
    token: &str,
    name: &str,
    metadata: Option<&str>,
    expiration: Option<(i32, &str)>,
    tags: Option<Value>,
) -> Value {
    let mut body = json!({
        "AppInstanceArn": app_instance_arn,
        "AppInstanceUserId": user_id,
        "Name": name,
        "ClientRequestToken": token,
    });
    if let Some(metadata) = metadata {
        body["Metadata"] = json!(metadata);
    }
    if let Some((days, criterion)) = expiration {
        body["ExpirationSettings"] =
            json!({ "ExpirationDays": days, "ExpirationCriterion": criterion });
    }
    if let Some(tags) = tags {
        body["Tags"] = tags;
    }
    body
}

/// One row of the identical-repeat table: the case's label and the optional members the
/// create carries beside the required `AppInstanceArn`/`AppInstanceUserId`/`Name`.
type CreatedUser = (
    &'static str,
    Option<&'static str>,
    Option<(i32, &'static str)>,
    Option<Value>,
);

/// RULE: a create that names a user already stored with exactly the members the request
/// carries answers 201 with that user's ARN and adds no second user — under the token the
/// first create used and under a FRESH one alike — and leaves the stored user unchanged.
#[tokio::test]
async fn an_identical_create_answers_the_user_it_already_named() {
    let emulator = Emulator::new();
    let instance = emulator
        .app_instance("replayed-create", "tok-replayed-create")
        .await;

    // Rows span the members a create persists: the required three alone, with `Metadata`,
    // with `ExpirationSettings` (`ExpirationDays` range 1..5475, `ExpirationCriterion`
    // `CREATED_TIMESTAMP`), with `Tags`, and with all of them at once.
    let rows: Vec<CreatedUser> = vec![
        ("the required members alone", None, None, None),
        ("with Metadata", Some("replayed-create"), None, None),
        (
            "with ExpirationSettings",
            None,
            Some((7, "CREATED_TIMESTAMP")),
            None,
        ),
        (
            "with Tags",
            None,
            None,
            Some(json!([{ "Key": "env", "Value": "prod" }])),
        ),
        (
            "with every member a create takes",
            Some("replayed-create-all"),
            Some((5475, "CREATED_TIMESTAMP")),
            Some(json!([
                { "Key": "env", "Value": "prod" },
                { "Key": "team", "Value": "identity" },
            ])),
        ),
    ];

    for (index, (case, metadata, expiration, tags)) in rows.into_iter().enumerate() {
        let user_id = format!("replayed{index}");
        let first_token = format!("tok-replayed-first-{index}");
        let request = |token: &str| {
            user_body(
                &instance,
                &user_id,
                token,
                "Mary Major",
                metadata,
                expiration,
                tags.clone(),
            )
        };

        let (status, created) = create_user(&emulator, request(&first_token)).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected the first create to answer 201, got {status} {created:?}"
        );
        let arn = created["AppInstanceUserArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create returned no ARN: {created:?}"))
            .to_string();
        let (status, stored) = described(&emulator, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the created user to describe, got {status} {stored:?}"
        );
        let users_before = listed_users(&emulator, &instance).await;

        // The same request again, under the token the first create used and under tokens no
        // create has spent: every one of them answers the user that is already there.
        for (repeat, token) in [
            ("the token the first create used", first_token.clone()),
            ("a fresh token", format!("tok-replayed-again-{index}")),
            ("another fresh token", format!("tok-replayed-third-{index}")),
        ] {
            let (status, answered) = create_user(&emulator, request(&token)).await;
            assert_eq!(
                (status, answered["AppInstanceUserArn"].as_str()),
                (201, Some(arn.as_str())),
                "case {case:?}/{repeat:?}: expected the identical create to answer 201 with \
                 {arn:?}, got {status} {answered:?}"
            );
            assert_eq!(
                described(&emulator, &arn).await,
                (200, stored.clone()),
                "case {case:?}/{repeat:?}: expected the stored user to be untouched"
            );
            assert_eq!(
                listed_users(&emulator, &instance).await,
                users_before,
                "case {case:?}/{repeat:?}: expected the parent to hold exactly the users it \
                 held"
            );
        }
    }
}

/// One row of the changed-member table: the case's label and the single change it makes to
/// the request the stored user was created with.
type ChangedMember = (&'static str, Box<dyn Fn(&mut Value)>);

/// RULE: a create that names a stored user's id with any DIFFERENT member is refused the
/// modelled `ConflictException` (409, `Code` `Conflict`) carrying AWS's fixed already-exists
/// sentence, and the stored user is left exactly as it was.
#[tokio::test]
async fn a_create_differing_in_any_member_conflicts_with_the_stored_user() {
    let emulator = Emulator::new();
    let instance = emulator
        .app_instance("conflicting-create", "tok-conflicting-create")
        .await;
    let user_id = "conflicting";
    let created_with = |token: &str| {
        user_body(
            &instance,
            user_id,
            token,
            "Mary Major",
            Some("original-metadata"),
            Some((7, "CREATED_TIMESTAMP")),
            Some(json!([{ "Key": "env", "Value": "prod" }])),
        )
    };
    let (status, created) = create_user(&emulator, created_with("tok-conflicting-first")).await;
    assert_eq!(
        status, 201,
        "expected the first create to answer 201, got {status} {created:?}"
    );
    let arn = created["AppInstanceUserArn"]
        .as_str()
        .expect("the create returned an ARN")
        .to_string();
    let (status, stored) = described(&emulator, &arn).await;
    assert_eq!(
        status, 200,
        "expected the created user to describe, got {status} {stored:?}"
    );
    let users_before = listed_users(&emulator, &instance).await;

    // Rows change exactly ONE member of the request the stored user carries — each a member
    // the create persists.
    let rows: Vec<ChangedMember> = vec![
        (
            "a different Name",
            Box::new(|body: &mut Value| body["Name"] = json!("Richard Roe")),
        ),
        (
            "a different Metadata",
            Box::new(|body: &mut Value| body["Metadata"] = json!("other-metadata")),
        ),
        (
            "no Metadata at all",
            Box::new(|body: &mut Value| {
                body.as_object_mut()
                    .expect("an object body")
                    .remove("Metadata");
            }),
        ),
        (
            "a different ExpirationDays",
            Box::new(|body: &mut Value| body["ExpirationSettings"]["ExpirationDays"] = json!(30)),
        ),
        (
            "no ExpirationSettings at all",
            Box::new(|body: &mut Value| {
                body.as_object_mut()
                    .expect("an object body")
                    .remove("ExpirationSettings");
            }),
        ),
        (
            "a different tag value",
            Box::new(|body: &mut Value| body["Tags"] = json!([{ "Key": "env", "Value": "dev" }])),
        ),
        (
            "an added tag",
            Box::new(|body: &mut Value| {
                body["Tags"] = json!([
                    { "Key": "env", "Value": "prod" },
                    { "Key": "team", "Value": "identity" },
                ]);
            }),
        ),
        (
            "no Tags at all",
            Box::new(|body: &mut Value| {
                body.as_object_mut().expect("an object body").remove("Tags");
            }),
        ),
    ];

    for (index, (case, change)) in rows.into_iter().enumerate() {
        // A FRESH token, so what the refusal answers is the stored resource and not a reused
        // token: the token-reuse refusal has its own sentence, and this is not it.
        let mut body = created_with(&format!("tok-conflicting-{index}"));
        change(&mut body);
        let (status, answered) = create_user(&emulator, body).await;
        assert_eq!(
            (
                status,
                answered["Code"].as_str(),
                answered["Message"].as_str()
            ),
            (
                409,
                Some("Conflict"),
                Some(RESOURCE_ALREADY_EXISTS_MESSAGE)
            ),
            "case {case:?}: expected the modelled already-exists conflict, got {status} \
             {answered:?}"
        );
        assert_eq!(
            described(&emulator, &arn).await,
            (200, stored.clone()),
            "case {case:?}: expected the refused create to leave the stored user as it was"
        );
        assert_eq!(
            listed_users(&emulator, &instance).await,
            users_before,
            "case {case:?}: expected the refused create to add no user"
        );
    }
}
