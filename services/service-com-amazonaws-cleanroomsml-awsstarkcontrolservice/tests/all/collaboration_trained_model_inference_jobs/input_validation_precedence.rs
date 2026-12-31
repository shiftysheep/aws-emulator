// SPDX-License-Identifier: CC0-1.0

//! What `StartTrainedModelInferenceJob` answers for a request that breaks one of the model's
//! own rules about its input, end to end over HTTP.
//!
//! RULE: a request's modelled input constraints are judged BEFORE the resources it references
//! are resolved or authorized, so a value outside a member's declared bound — or a `@required`
//! member the request does not carry — is answered the modelled `ValidationException` (HTTP
//! 400) naming the member and the rule it broke, whatever the request's references resolve to.
//! Only a request whose other members pass that walk reaches the reference resolution, which is
//! where the modelled `AccessDeniedException` (403) for a reference that resolves to nothing
//! comes from. The members the REFERENCE itself sits at are the exception, because the
//! resolution is what judges those values: a value outside the reference's own pattern names no
//! resource of that kind, which is what the 403 states.
//!
//! The rows differ along what the rule generalises over: which member breaks a rule (a map
//! bound to the body, a member of a nested structure, a top-level string, one bound to the
//! URI's path, one absent altogether), which constraint class it breaks (`@length` on a map,
//! `@length` on a string, `@pattern`, `@range`-free `@required`), and whether the trained
//! model the start names is one this endpoint holds — which is what decides the 403 the same
//! request gets once its own shape is sound.
//!
//! It is a child module of the suite beside it rather than a suite of its own because this
//! crate's `tests/all.rs` declares each suite by hand and the merge gate refuses a fix that
//! edits that file.

use serde_json::{json, Value};

use super::{
    collaboration_with_membership, emulator_with_memberships, start, start_request, ACCOUNT,
    REGION,
};

/// `StartTrainedModelInferenceJobRequest$environment`'s `@length(min: 0, max: 16)`
/// (`smithy_query(query="operation", operation="StartTrainedModelInferenceJob")`), spelled
/// out rather than imported so a wrong bound in the service fails here.
const MAX_ENVIRONMENT_ENTRIES: usize = 16;

/// `InferenceOutputConfiguration$accept`'s `@length(max: 256)` and `@pattern "^.*$"`
/// (`smithy_query(query="shape", shape="InferenceOutputConfiguration")`). The expression is
/// stated in a clause without the anchors a whole-value pattern wraps it in.
const MAX_ACCEPT: usize = 256;
const ACCEPT_PATTERN: &str = ".*";

/// `NameString`'s `@length(min: 1, max: 63)` (`smithy_query(query="shape",
/// shape="NameString")`).
const MAX_NAME: usize = 63;

/// An environment map carrying `entries`, each key inside the key shape's own bounds.
fn environment(entries: usize) -> Value {
    (0..entries)
        .map(|index| (format!("KEY_{index}"), Value::from("v")))
        .collect::<serde_json::Map<String, Value>>()
        .into()
}

/// That request with `member` replaced by `value`.
fn with(mut request: Value, member: &str, value: Value) -> Value {
    request
        .as_object_mut()
        .expect("a JSON object request")
        .insert(member.to_owned(), value);
    request
}

/// A request that breaks a modelled rule is refused for THAT, naming the member and the rule,
/// whether or not the trained model it names is one this endpoint holds — and the same request
/// with every member inside its constraints reaches the reference resolution instead, which
/// refuses the absent trained model with the modelled 403.
#[tokio::test]
async fn a_modelled_rule_is_judged_before_the_references_are_resolved() {
    let (router, _engine) = emulator_with_memberships();
    let (_, membership) =
        collaboration_with_membership(&router, REGION, "inference-input-rules").await;
    // A trained model ARN of this membership that no create ever minted: every row below
    // names it, so the 403 the sound request gets is the one the rows must NOT get.
    let absent_model = format!(
        "arn:aws:cleanrooms-ml:{REGION}:{ACCOUNT}:membership/{membership}/trained-model/never"
    );
    let sound = start_request(&membership, REGION, &absent_model, None);

    // (case, the request, the member the clause names, the requirement it states)
    let rows: Vec<(&str, Value, String, String)> = vec![
        (
            "one environment entry more than the map admits",
            with(
                sound.clone(),
                "environment",
                environment(MAX_ENVIRONMENT_ENTRIES + 1),
            ),
            "environment".to_string(),
            format!("Member must have length less than or equal to {MAX_ENVIRONMENT_ENTRIES}"),
        ),
        (
            "an accept type carrying a line feed",
            with(
                sound.clone(),
                "outputConfiguration",
                json!({
                    "accept": "text/csv\napplication/json",
                    "members": [{ "accountId": "123456789012" }],
                }),
            ),
            "outputConfiguration.accept".to_string(),
            format!("Member must satisfy regular expression pattern: {ACCEPT_PATTERN}"),
        ),
        (
            "an accept type longer than the member admits",
            with(
                sound.clone(),
                "outputConfiguration",
                json!({
                    "accept": "a".repeat(MAX_ACCEPT + 1),
                    "members": [{ "accountId": "123456789012" }],
                }),
            ),
            "outputConfiguration.accept".to_string(),
            format!("Member must have length less than or equal to {MAX_ACCEPT}"),
        ),
        (
            "a name longer than the shape admits",
            with(sound.clone(), "name", Value::from("n".repeat(MAX_NAME + 1))),
            "name".to_string(),
            format!("Member must have length less than or equal to {MAX_NAME}"),
        ),
        (
            "no name at all",
            {
                let mut request = sound.clone();
                request
                    .as_object_mut()
                    .expect("a JSON object request")
                    .remove("name");
                request
            },
            "name".to_string(),
            "Member must not be null".to_string(),
        ),
        (
            "no output configuration at all",
            {
                let mut request = sound.clone();
                request
                    .as_object_mut()
                    .expect("a JSON object request")
                    .remove("outputConfiguration");
                request
            },
            "outputConfiguration".to_string(),
            "Member must not be null".to_string(),
        ),
    ];

    for (case, request, member, requirement) in rows {
        let answered = start(&router, REGION, &membership, request).await;
        assert_eq!(
            answered.status, 400,
            "case {case:?}: expected HTTP 400, got {} with {:?}",
            answered.status, answered.body
        );
        assert_eq!(
            answered.error_code(),
            "ValidationException",
            "case {case:?}: expected the modelled input refusal, got {:?}",
            answered.body
        );
        let expected = format!(
            "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
             {requirement}"
        );
        let stated = answered.at("message").as_str().unwrap_or_default().to_string();
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }

    // The same request with every member inside its constraints: the reference is what is
    // wrong with it, so the reference resolution answers it.
    let answered = start(&router, REGION, &membership, sound.clone()).await;
    assert_eq!(
        (answered.status, answered.error_code()),
        (403, "AccessDeniedException"),
        "case \"a sound request naming no held model\": expected the reference refusal, got {} \
         with {:?}",
        answered.status,
        answered.body
    );

    // And a request whose environment is at the bound, not past it, is judged sound too.
    let at_the_bound = with(
        sound.clone(),
        "environment",
        environment(MAX_ENVIRONMENT_ENTRIES),
    );
    let answered = start(&router, REGION, &membership, at_the_bound).await;
    assert_eq!(
        (answered.status, answered.error_code()),
        (403, "AccessDeniedException"),
        "case \"an environment at its bound\": expected the reference refusal, got {} with {:?}",
        answered.status,
        answered.body
    );

    // The REFERENCE member itself is the exception: what a value outside `TrainedModelArn`'s
    // own pattern fails to be is a trained model, which the resolution reports as the
    // reference that did not resolve rather than as a member outside its pattern.
    let names_another_kind = format!(
        "arn:aws:cleanrooms-ml:{REGION}:{ACCOUNT}:membership/{membership}/audience-model/other"
    );
    let answered = start(
        &router,
        REGION,
        &membership,
        with(sound, "trainedModelArn", Value::from(names_another_kind)),
    )
    .await;
    assert_eq!(
        (answered.status, answered.error_code()),
        (403, "AccessDeniedException"),
        "case \"a reference outside its own pattern\": expected the reference refusal, got {} \
         with {:?}",
        answered.status,
        answered.body
    );
}
