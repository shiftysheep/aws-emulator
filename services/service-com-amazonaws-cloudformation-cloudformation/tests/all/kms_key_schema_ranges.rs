// SPDX-License-Identifier: CC0-1.0

//! The numbers an `AWS::KMS::Key` declaration states are held to the closed ranges that type's
//! schema publishes for them — end to end over the awsQuery wire, with AWS KMS mounted beside
//! CloudFormation on the one engine the shared harness builds.
//!
//! RULE under test: **a resource provider validates the declaration it is handed against its
//! type's schema before it calls the service that owns the type, so a property carrying a number
//! outside the closed range that schema states fails THAT resource with the schema validator's
//! own sentence naming the keyword the number broke — nothing is created in the owning service
//! and the stack is rolled back — while a number the range admits, each published bound included,
//! is carried to that service and the key is created.** The sentence is quoted in the envelope
//! every handler refusal is reported in: `Resource handler returned message: "<message>"
//! (RequestToken: <token>, HandlerErrorCode: InvalidRequest)`.
//!
//! Why it matters: neither bounded property of this type is a member of the call that MINTS the
//! key — the waiting period travels only on the call that deletes it — so nothing AWS KMS does
//! could refuse an out-of-range declaration at create time. A client relying on CloudFormation to
//! reject one would otherwise get a green stack holding a key whose deletion window differs from
//! what its template asked for.
//!
//! The rows differ along what the rule generalises over: which property states the bound, which
//! end of the range is broken, by how much (one past it and far past it), the form the number
//! takes (a number and the quoted scalar a YAML template gives one), and the published bounds
//! themselves — plus the controls, each published bound and a value between them, which deploy
//! and whose key is read back by the identity the stack publishes.
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use serde_json::{json, Value};

use service_com_amazonaws_cloudformation_cloudformation::state::template::KMS_KEY;
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

use crate::harness::{
    create_stack, failed_resource_reason, router, settled_stack, settled_stack_status, xml_text,
    REGION,
};
use crate::replaced_resource_minted_identity::outputs_of;

/// The logical id every row declares its key under.
const KEY: &str = "Key";

/// The two bounded properties of the type, each judged at its own bounds.
const PENDING_WINDOW: &str = "PendingWindowInDays";
const ROTATION_PERIOD: &str = "RotationPeriodInDays";

/// The bounds that type's schema publishes for each of them, which are the ranges AWS KMS states
/// on the members they are carried onto: "it must be between 7 and 30, inclusive" for the
/// waiting period (`ScheduleKeyDeletionRequest$PendingWindowInDays`) and `@range(min: 90, max:
/// 2560)` for the rotation period (`EnableKeyRotation$RotationPeriodInDays`). Source: the
/// `Minimum`/`Maximum` the type's entry in the "AWS resource and property types reference"
/// publishes, which the crate's own catalogue carries in
/// `state::provisioning::model_validation::BOUNDED_PROPERTIES`.
const MIN_PENDING_WINDOW: i64 = 7;
const MAX_PENDING_WINDOW: i64 = 30;
const MIN_ROTATION_PERIOD: i64 = 90;
const MAX_ROTATION_PERIOD: i64 = 2_560;

/// The two JSON-schema keywords a numeric range is stated with, which are the names the
/// validator's sentence carries for a value that broke one of them.
const MINIMUM_KEYWORD: &str = "minimum";
const MAXIMUM_KEYWORD: &str = "maximum";

/// The head of the envelope CloudFormation quotes a provider's message in.
const QUOTED_PREFIX: &str = "Resource handler returned message: \"";

/// The tail of that envelope, from the end of the quoted message to the token.
const QUOTED_SUFFIX: &str = "\" (RequestToken: ";

/// The class a refused REQUEST is reported under (`HandlerErrorCode`, whose values the model
/// publishes).
const INVALID_REQUEST: &str = "InvalidRequest";

/// The sentence the schema validator states for a property whose value is outside the bounds its
/// type's schema publishes, at the location of that property in the validated document: the
/// keyword it failed, the validator quoting no part of the value. Source: the recorded
/// `ResourceStatusReason` of a CloudFormation resource whose provider's model validation failed
/// that way (`state::provisioning::model_validation::range_reason`).
fn model_validation_message(property: &str, keyword: &str) -> String {
    format!(
        "Model validation failed (#/{property}: failed validation constraint for keyword \
         [{keyword}])"
    )
}

/// One provider message in the envelope CloudFormation quotes it in, with `token` as this
/// resource request's own.
fn quoted(message: &str, token: &str) -> String {
    format!("{QUOTED_PREFIX}{message}{QUOTED_SUFFIX}{token}, HandlerErrorCode: {INVALID_REQUEST})")
}

/// The request token a served reason carries, read back out of it — the value is this request's
/// own, so it is read rather than expected.
fn served_token(case: &str, reason: &str) -> String {
    let after = reason
        .split_once(QUOTED_SUFFIX)
        .unwrap_or_else(|| panic!("case {case:?}: expected the handler envelope, got {reason:?}"))
        .1;
    after
        .split_once(',')
        .unwrap_or_else(|| panic!("case {case:?}: expected a token in {reason:?}"))
        .0
        .to_string()
}

/// A minimal key policy, as a template states one: every row carries it, so the rows differ only
/// in the NUMBER they are about.
fn root_key_policy() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "Enable IAM User Permissions",
            "Effect": "Allow",
            "Principal": {"AWS": format!("arn:aws:iam::{}:root", engine::emulator_account_id())},
            "Action": "kms:*",
            "Resource": "*",
        }],
    })
}

/// What the stage must make of one declared number: the verdict the schema's range owes it.
enum Verdict {
    /// The range admits the value, so the key is created.
    Admitted,
    /// The value broke one of the two bound keywords, which is what the validator names.
    Broke(&'static str),
}

/// One row: which property the declaration states, the value it states for it as the template
/// spells it, and the verdict the published range owes that value.
struct Row {
    case: &'static str,
    stack: &'static str,
    property: &'static str,
    declared: Value,
    verdict: Verdict,
}

/// A row stating its number as a JSON number, which is how a template usually spells one.
fn numeric(
    case: &'static str,
    stack: &'static str,
    property: &'static str,
    value: i64,
    verdict: Verdict,
) -> Row {
    Row {
        case,
        stack,
        property,
        declared: Value::from(value),
        verdict,
    }
}

fn rows() -> Vec<Row> {
    vec![
        // The reported shape: a waiting period far above the ceiling the schema states.
        numeric(
            "a waiting period far above the ceiling the schema states",
            "kms-window-far-above",
            PENDING_WINDOW,
            MAX_PENDING_WINDOW + 10,
            Verdict::Broke(MAXIMUM_KEYWORD),
        ),
        numeric(
            "a waiting period one past that ceiling",
            "kms-window-one-above",
            PENDING_WINDOW,
            MAX_PENDING_WINDOW + 1,
            Verdict::Broke(MAXIMUM_KEYWORD),
        ),
        numeric(
            "a waiting period that IS the ceiling",
            "kms-window-at-ceiling",
            PENDING_WINDOW,
            MAX_PENDING_WINDOW,
            Verdict::Admitted,
        ),
        numeric(
            "a waiting period one below the floor the schema states",
            "kms-window-one-below",
            PENDING_WINDOW,
            MIN_PENDING_WINDOW - 1,
            Verdict::Broke(MINIMUM_KEYWORD),
        ),
        numeric(
            "a waiting period far below that floor",
            "kms-window-far-below",
            PENDING_WINDOW,
            0,
            Verdict::Broke(MINIMUM_KEYWORD),
        ),
        numeric(
            "a waiting period that IS the floor",
            "kms-window-at-floor",
            PENDING_WINDOW,
            MIN_PENDING_WINDOW,
            Verdict::Admitted,
        ),
        numeric(
            "a waiting period well inside the range",
            "kms-window-inside",
            PENDING_WINDOW,
            (MIN_PENDING_WINDOW + MAX_PENDING_WINDOW) / 2,
            Verdict::Admitted,
        ),
        // The quoted scalar a YAML template gives a number, which is the other form the property
        // reaches the provider in.
        Row {
            case: "a waiting period past the ceiling written as a quoted scalar",
            stack: "kms-window-text-above",
            property: PENDING_WINDOW,
            declared: Value::from((MAX_PENDING_WINDOW + 1).to_string()),
            verdict: Verdict::Broke(MAXIMUM_KEYWORD),
        },
        Row {
            case: "a waiting period the range admits written as a quoted scalar",
            stack: "kms-window-text-inside",
            property: PENDING_WINDOW,
            declared: Value::from(MAX_PENDING_WINDOW.to_string()),
            verdict: Verdict::Admitted,
        },
        // The OTHER bounded property of the same type, which the report that led here did not
        // cite: judged at its own property and against its own bounds.
        numeric(
            "a rotation period one past its own ceiling",
            "kms-rotation-one-above",
            ROTATION_PERIOD,
            MAX_ROTATION_PERIOD + 1,
            Verdict::Broke(MAXIMUM_KEYWORD),
        ),
        numeric(
            "a rotation period that IS its own ceiling",
            "kms-rotation-at-ceiling",
            ROTATION_PERIOD,
            MAX_ROTATION_PERIOD,
            Verdict::Admitted,
        ),
        numeric(
            "a rotation period one below its own floor",
            "kms-rotation-one-below",
            ROTATION_PERIOD,
            MIN_ROTATION_PERIOD - 1,
            Verdict::Broke(MINIMUM_KEYWORD),
        ),
        numeric(
            "a rotation period that IS its own floor",
            "kms-rotation-at-floor",
            ROTATION_PERIOD,
            MIN_ROTATION_PERIOD,
            Verdict::Admitted,
        ),
    ]
}

/// The template one row deploys: one key declaring the row's number, publishing the identity AWS
/// KMS minted for it so an admitted row can be read back by it.
///
/// A rotation period only means anything beside the switch that turns rotation on, so a row about
/// it declares that switch too.
fn template(row: &Row) -> String {
    let mut properties = json!({"KeyPolicy": root_key_policy()});
    let members = properties
        .as_object_mut()
        .expect("the declared properties are an object");
    members.insert(row.property.to_string(), row.declared.clone());
    if row.property == ROTATION_PERIOD {
        members.insert("EnableKeyRotation".to_string(), json!(true));
    }
    json!({
        "Resources": {"Key": {"Type": KMS_KEY, "Properties": properties}},
        "Outputs": {
            "KeyId": {"Value": {"Ref": "Key"}},
            "KeyArn": {"Value": {"Fn::GetAtt": ["Key", "Arn"]}},
        },
    })
    .to_string()
}

#[tokio::test]
async fn a_key_number_outside_its_schemas_range_fails_the_resource() {
    for row in rows() {
        let case = row.case;
        let router = router();
        let (code, created) = create_stack(&router, row.stack, &template(&row), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the request is valid and the stack \
             exists — got {code} with body {created}"
        );

        let Verdict::Broke(keyword) = row.verdict else {
            // A number the range admits reaches AWS KMS, which creates the key: the stack
            // completes and publishes the identity that service minted for it.
            let described = settled_stack(case, &router, REGION, row.stack).await;
            assert_eq!(
                xml_text(&described, "StackStatus").as_deref(),
                Some(status::CREATE_COMPLETE),
                "case {case:?}: expected a number the range admits to deploy, got {described}"
            );
            let outputs = outputs_of(case, &described);
            let key_id = outputs.get("KeyId").map(String::as_str).unwrap_or_default();
            let key_arn = outputs.get("KeyArn").map(String::as_str).unwrap_or_default();
            assert!(
                !key_id.is_empty() && key_arn.ends_with(&format!(":key/{key_id}")),
                "case {case:?}: expected the key AWS KMS minted to be published, got \
                 {outputs:?}"
            );
            continue;
        };

        let settled = settled_stack_status(case, &router, REGION, row.stack).await;
        assert_eq!(
            settled,
            status::ROLLBACK_COMPLETE,
            "case {case:?}: expected a number outside the schema's range to roll the create \
             back, got {settled:?}"
        );
        // The resource's own event carries the provider's sentence, quoted in the handler
        // envelope: the token is this request's own, so it is read back out of the reason, and
        // everything around it is fixed text, the property and the keyword it broke.
        let reason = failed_resource_reason(
            case,
            &router,
            REGION,
            row.stack,
            KEY,
            resource_status::CREATE_FAILED,
        )
        .await;
        let expected = quoted(
            &model_validation_message(row.property, keyword),
            &served_token(case, &reason),
        );
        assert_eq!(
            reason, expected,
            "case {case:?}: expected the reason {expected:?}, got {reason:?}"
        );
    }
}
