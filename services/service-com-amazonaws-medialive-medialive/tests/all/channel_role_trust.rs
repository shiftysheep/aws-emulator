// SPDX-License-Identifier: CC0-1.0

//! MediaLive's channel-role check and the ATOMICITY of `CreateChannel`, over every form of
//! the role a request can name.
//!
//! RULE: a service that creates a resource which RUNS AS a caller-supplied IAM role resolves
//! that role against this account's IAM — and the role's trust policy — BEFORE it evaluates
//! any precondition on the resources the request references, and before it writes anything; a
//! role this account's IAM holds nothing under, or one whose trust policy does not let the
//! service's own principal assume it, is reported at the member the request spelled it in. For
//! `CreateChannel` (`smithy_query(query="operation", operation="CreateChannel")`: POST
//! /prod/channels, success code 201, modelled errors include BadRequestException 400,
//! ConflictException 409 and UnprocessableEntityException 422) that report is the modelled
//! 422, carrying exactly one `ValidationErrors` entry
//! (`UnprocessableEntityException$ValidationErrors` of `ValidationError{elementPath,
//! errorMessage}`) whose `elementPath` is the member's `jsonName` — and, because the whole
//! request is judged before the first write, a refused create leaves NO channel and takes NO
//! input attachment, so the input stays free and the corrected retry succeeds instead of
//! colliding with a channel that was never created.
//!
//! The rows differ along what the rule generalises over: whether IAM holds the role at all (a
//! name nothing was created under, a name that is a prefix of one that does exist, a name
//! under a path), the form of the trust policy the held role carries (which service principal
//! it names, whether it names several, whether the grant is an `Allow` or a `Deny`, which
//! action it names, whether it names an account principal rather than a service), whether the
//! value is the ARN of an IAM role at all, and whether the request names a role in the first
//! place.
//!
//! The role is created through the real `CreateRole` on the same engine that serves MediaLive
//! ([`crate::request_validation_refusals::medialive_with_iam`]), so what the check reads is
//! the trust document IAM persisted and not a copy. This suite needs this service and IAM and
//! nothing else, which is a pair this crate's own test binary mounts on one engine — the
//! router's test binary, which links every service crate of the workspace, carried it before
//! and is bounded by what the x86-64 release can link.
//!
//! What a refused create leaves behind is asserted here; what a channel's DELETE releases is
//! the rule [`crate::input_attachment_lifecycle`] pins.

use serde_json::{json, Value};
use service_com_amazonaws_medialive_medialive::state::{
    invalid_role_arn_message, CHANNEL_SERVICE_PRINCIPAL,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::request_validation_refusals::medialive_with_iam;
use crate::support::{attachable_input, channel_encoder_settings};
use crate::wire::{call, error_code, error_message, ACCOUNT};

/// A service principal that is not this service, for a trust policy that admits somebody
/// else.
const OTHER_SERVICE: &str = "mediapackage.amazonaws.com";

/// A trust policy naming `principals` in one `Allow` statement of `sts:AssumeRole` — the form
/// a role a service assumes carries.
fn trust_allowing(principals: &[&str]) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": principals },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// A trust policy with one statement written out in full, for the rows whose effect, principal
/// kind or action is what differs.
fn trust_statement(effect: &str, principal: Value, action: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": effect,
            "Principal": principal,
            "Action": action,
        }],
    })
    .to_string()
}

/// Create a role in IAM carrying `document` under `path`, and answer the ARN IAM minted.
async fn role_with_trust(
    iam: &::aws_sdk_iam::Client,
    name: &str,
    path: &str,
    document: &str,
) -> String {
    iam.create_role()
        .role_name(name)
        .path(path)
        .assume_role_policy_document(document)
        .send()
        .await
        .unwrap_or_else(|error| panic!("setup: IAM must create {name} under {path}: {error:?}"))
        .role()
        .map(|role| role.arn().to_string())
        .unwrap_or_else(|| panic!("setup: IAM must report an ARN for {name}"))
}

/// A `CreateChannel` request for `name` attaching `input_id` and, where the row names one,
/// running as `role_arn`.
fn create_channel_body(name: &str, input_id: &str, role_arn: Option<&str>) -> Value {
    let mut body = json!({
        "name": name,
        "encoderSettings": channel_encoder_settings(),
        "inputAttachments": [{ "inputAttachmentName": "feed", "inputId": input_id }],
    });
    if let Some(role_arn) = role_arn {
        body["roleArn"] = json!(role_arn);
    }
    body
}

/// `DescribeInput` on `id`, which must answer 200.
async fn describe_input(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let (status, described) = call(router, "GET", &format!("/prod/inputs/{id}"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInput({id}): expected 200, got {status}: {described}"
    );
    described
}

/// Assert that `input_id` is held by no channel: the input a create that was REFUSED must
/// have left exactly as it found it.
async fn assert_input_is_free(router: &MultiServiceRouter, case: &str, input_id: &str) {
    let described = describe_input(router, case, input_id).await;
    assert_eq!(
        described["attachedChannels"],
        json!([]),
        "case {case:?}: a refused create must take no attachment, got {:?}",
        described["attachedChannels"]
    );
}

/// Assert that this account holds no channel named `name`, which is what a refused create
/// leaves behind.
async fn assert_no_channel_named(router: &MultiServiceRouter, case: &str, name: &str) {
    let (status, listed) = call(router, "GET", "/prod/channels", None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListChannels: expected 200, got {status}: {listed}"
    );
    let named: Vec<&Value> = listed["channels"]
        .as_array()
        .map(|channels| {
            channels
                .iter()
                .filter(|channel| channel["name"] == json!(name))
                .collect()
        })
        .unwrap_or_default();
    assert!(
        named.is_empty(),
        "case {case:?}: a refused create must store no channel, got {named:?}"
    );
}

/// The sentence AWS words a channel role it cannot assume with. Fixed text; the only variable
/// part is the role ARN the REQUEST named.
fn role_not_assumable_sentence(role_arn: &str) -> String {
    format!(
        "Make sure the role '{role_arn}' exists in the user account and \
         {CHANNEL_SERVICE_PRINCIPAL} is a trusted service"
    )
}

/// The 422's `message`: the element path the problem was found at, then the sentence — the
/// same two facts the one `ValidationErrors` entry beside it carries.
fn role_not_assumable_message(role_arn: &str) -> String {
    format!("roleArn {}", role_not_assumable_sentence(role_arn))
}

/// What a row's `CreateChannel` must be answered with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// The role is one this service may run the channel under: the channel is created.
    Created,
    /// IAM answered that the role is not one this service may assume: the modelled 422,
    /// reported at `roleArn`.
    NotAssumable,
    /// The value is not the ARN of an IAM role at all, so it names no role IAM could be asked
    /// about: the modelled 400, naming the value.
    MalformedArn,
}

/// How a row addresses the role.
enum Role {
    /// IAM holds a role of this name under this path, carrying this trust document.
    Held {
        name: &'static str,
        path: &'static str,
        document: String,
    },
    /// The request carries this value verbatim; nothing is created for it.
    Verbatim(String),
    /// The request names no role at all.
    None,
}

/// One row: how the role is addressed, and what the create must be answered with.
struct Row {
    case: &'static str,
    role: Role,
    outcome: Outcome,
}

/// The rows: the two halves of the question IAM answers (does it hold the role, and does the
/// role's trust policy admit this service), the forms each half takes, the values that name no
/// role at all, and the request that names none.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a role whose trust policy names medialive",
            role: Role::Held {
                name: "medialive-channel-role",
                path: "/",
                document: trust_allowing(&[CHANNEL_SERVICE_PRINCIPAL]),
            },
            outcome: Outcome::Created,
        },
        Row {
            case: "a role whose trust policy names medialive among several services",
            role: Role::Held {
                name: "medialive-channel-role-among-several",
                path: "/",
                document: trust_allowing(&[OTHER_SERVICE, CHANNEL_SERVICE_PRINCIPAL]),
            },
            outcome: Outcome::Created,
        },
        Row {
            case: "a role under a path whose trust policy names medialive",
            role: Role::Held {
                name: "medialive-channel-role-under-a-path",
                path: "/service-role/",
                document: trust_allowing(&[CHANNEL_SERVICE_PRINCIPAL]),
            },
            outcome: Outcome::Created,
        },
        Row {
            case: "a role whose trust policy names another service only",
            role: Role::Held {
                name: "medialive-channel-role-other-service",
                path: "/",
                document: trust_allowing(&[OTHER_SERVICE]),
            },
            outcome: Outcome::NotAssumable,
        },
        Row {
            case: "a role whose trust policy denies medialive",
            role: Role::Held {
                name: "medialive-channel-role-denied",
                path: "/",
                document: trust_statement(
                    "Deny",
                    json!({ "Service": CHANNEL_SERVICE_PRINCIPAL }),
                    "sts:AssumeRole",
                ),
            },
            outcome: Outcome::NotAssumable,
        },
        Row {
            // The statement names medialive, but for an action that is not assuming the role,
            // so it grants nothing: a trust policy governs `sts:AssumeRole`. The other action
            // is one of STS's role-session ones, the only actions a trust policy may name.
            case: "a role that allows medialive an action that is not assuming it",
            role: Role::Held {
                name: "medialive-channel-role-other-action",
                path: "/",
                document: trust_statement(
                    "Allow",
                    json!({ "Service": CHANNEL_SERVICE_PRINCIPAL }),
                    "sts:TagSession",
                ),
            },
            outcome: Outcome::NotAssumable,
        },
        Row {
            // An account principal is not a service principal, so the document admits the
            // account's own principals and not this service.
            case: "a role whose trust policy names an account principal, not the service",
            role: Role::Held {
                name: "medialive-channel-role-account-principal",
                path: "/",
                document: trust_statement(
                    "Allow",
                    json!({ "AWS": format!("arn:aws:iam::{ACCOUNT}:root") }),
                    "sts:AssumeRole",
                ),
            },
            outcome: Outcome::NotAssumable,
        },
        Row {
            case: "a role nothing was created under",
            role: Role::Verbatim(format!("arn:aws:iam::{ACCOUNT}:role/medialive-no-such-role")),
            outcome: Outcome::NotAssumable,
        },
        Row {
            case: "a role name that is a prefix of one that exists",
            role: Role::Verbatim(format!("arn:aws:iam::{ACCOUNT}:role/medialive-channel-rol")),
            outcome: Outcome::NotAssumable,
        },
        Row {
            case: "an ARN naming an IAM user rather than a role",
            role: Role::Verbatim(format!("arn:aws:iam::{ACCOUNT}:user/medialive-channel-role")),
            outcome: Outcome::MalformedArn,
        },
        Row {
            case: "a value that is not an ARN at all",
            role: Role::Verbatim("medialive-channel-role".to_string()),
            outcome: Outcome::MalformedArn,
        },
        Row {
            case: "no role at all",
            role: Role::None,
            outcome: Outcome::Created,
        },
    ]
}

/// Rule, over every form of the role a request can name: `CreateChannel` resolves `RoleArn`
/// against this account's IAM and its trust policy before it stores anything, reports a role
/// this service cannot assume as the modelled 422 at `roleArn`, and a value that is not a role
/// ARN at all as the modelled 400 — and in both cases creates no channel and takes no input
/// attachment.
#[tokio::test]
async fn create_channel_resolves_its_role_against_iam_before_it_stores_a_channel() {
    let (router, iam) = medialive_with_iam();

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        // Each row gets its OWN input, so no row depends on what another row attached.
        let input_id = attachable_input(&router, &format!("feed-{index}")).await;
        let role_arn = match &row.role {
            Role::Held {
                name,
                path,
                document,
            } => Some(role_with_trust(&iam, name, path, document).await),
            Role::Verbatim(value) => Some(value.clone()),
            Role::None => None,
        };
        let channel_name = format!("role-channel-{index}");
        let (status, payload) = call(
            &router,
            "POST",
            "/prod/channels",
            Some(create_channel_body(
                &channel_name,
                &input_id,
                role_arn.as_deref(),
            )),
        )
        .await;

        match row.outcome {
            Outcome::Created => {
                assert_eq!(
                    status, 201,
                    "case {case:?}: a role this service may assume must be accepted, got \
                     {status}: {payload}"
                );
                assert_eq!(
                    payload.pointer("/channel/roleArn").and_then(Value::as_str),
                    role_arn.as_deref(),
                    "case {case:?}: expected the created channel to carry the role it runs as, \
                     got {payload}"
                );
                assert_eq!(
                    payload.pointer("/channel/state").and_then(Value::as_str),
                    Some("CREATING"),
                    "case {case:?}: expected the accepted create to report CREATING, got \
                     {payload}"
                );
                let channel_id = payload
                    .pointer("/channel/id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                // Read back through the service's own reader: what was stored, not what the
                // acknowledgement happened to say.
                let (status, described) =
                    call(&router, "GET", &format!("/prod/channels/{channel_id}"), None).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: DescribeChannel({channel_id}): expected 200, got {status}: \
                     {described}"
                );
                assert_eq!(
                    described["roleArn"].as_str(),
                    role_arn.as_deref(),
                    "case {case:?}: expected the stored channel to run as {role_arn:?}, got \
                     {described}"
                );
                // The accepted create is what takes the attachment.
                let held = describe_input(&router, case, &input_id).await;
                assert_eq!(
                    held["attachedChannels"],
                    json!([channel_id]),
                    "case {case:?}: expected the input to be held by the created channel, got \
                     {:?}",
                    held["attachedChannels"]
                );
            }
            Outcome::NotAssumable => {
                let named = role_arn.clone().unwrap_or_default();
                assert_eq!(
                    status, 422,
                    "case {case:?}: a role IAM says this service cannot assume must be refused \
                     422, got {status}: {payload}"
                );
                assert_eq!(
                    error_code(status, &payload),
                    "UnprocessableEntityException",
                    "case {case:?}: expected the modelled validation refusal, got {payload}"
                );
                assert_eq!(
                    error_message(&payload),
                    role_not_assumable_message(&named),
                    "case {case:?}: expected the element path then the sentence, got {payload}"
                );
                assert_eq!(
                    payload["validationErrors"],
                    json!([{
                        "elementPath": "roleArn",
                        "errorMessage": role_not_assumable_sentence(&named),
                    }]),
                    "case {case:?}: expected exactly one validationErrors entry naming roleArn, \
                     got {:?}",
                    payload["validationErrors"]
                );
                assert_no_channel_named(&router, case, &channel_name).await;
                assert_input_is_free(&router, case, &input_id).await;
            }
            Outcome::MalformedArn => {
                let named = role_arn.clone().unwrap_or_default();
                assert_eq!(
                    status, 400,
                    "case {case:?}: a value that names no IAM role must be refused 400, got \
                     {status}: {payload}"
                );
                assert_eq!(
                    error_code(status, &payload),
                    "BadRequestException",
                    "case {case:?}: expected the modelled malformed-request refusal, got \
                     {payload}"
                );
                assert_eq!(
                    error_message(&payload),
                    invalid_role_arn_message(&named),
                    "case {case:?}: expected the refusal to name the value supplied, got \
                     {payload}"
                );
                assert_no_channel_named(&router, case, &channel_name).await;
                assert_input_is_free(&router, case, &input_id).await;
            }
        }
    }
}

/// Rule, at the ordering this turns on: the role is resolved BEFORE any precondition on the
/// resources the request references, so a request that both names a role this service cannot
/// assume AND attaches an input another channel already holds is answered the role's 422 — not
/// the attachment's conflict.
///
/// The rows differ in WHY IAM says the role cannot be assumed — it holds no such role, and it
/// holds one whose trust policy admits another service — because the ordering must not depend
/// on which half of the question answered.
#[tokio::test]
async fn the_role_refusal_precedes_the_attachment_conflict() {
    let (router, iam) = medialive_with_iam();
    let good_role = role_with_trust(
        &iam,
        "medialive-ordering-role",
        "/",
        &trust_allowing(&[CHANNEL_SERVICE_PRINCIPAL]),
    )
    .await;

    let unusable = [
        (
            "a role nothing was created under",
            format!("arn:aws:iam::{ACCOUNT}:role/medialive-ordering-absent"),
        ),
        (
            "a role whose trust policy names another service",
            role_with_trust(
                &iam,
                "medialive-ordering-other-service",
                "/",
                &trust_allowing(&[OTHER_SERVICE]),
            )
            .await,
        ),
    ];

    for (index, (case, role_arn)) in unusable.into_iter().enumerate() {
        let input_id = attachable_input(&router, &format!("ordered-feed-{index}")).await;
        // The input is first taken by a channel this service DID create, so the request below
        // is one the attachment rule would refuse on its own.
        let (status, holder) = call(
            &router,
            "POST",
            "/prod/channels",
            Some(create_channel_body(
                &format!("ordered-holder-{index}"),
                &input_id,
                Some(&good_role),
            )),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: the holding channel must be created, got {status}: {holder}"
        );

        let contender = format!("ordered-contender-{index}");
        let (status, payload) = call(
            &router,
            "POST",
            "/prod/channels",
            Some(create_channel_body(&contender, &input_id, Some(&role_arn))),
        )
        .await;
        assert_eq!(
            status, 422,
            "case {case:?}: the role must be judged before the attachment, got {status}: \
             {payload}"
        );
        assert_eq!(
            error_code(status, &payload),
            "UnprocessableEntityException",
            "case {case:?}: expected the role's modelled refusal rather than the attachment's \
             conflict, got {payload}"
        );
        assert_eq!(
            error_message(&payload),
            role_not_assumable_message(&role_arn),
            "case {case:?}: expected the refusal to name roleArn, got {payload}"
        );
        assert_no_channel_named(&router, case, &contender).await;
        // The holding channel still holds exactly one attachment: the refused create neither
        // added nor released one.
        let held = describe_input(&router, case, &input_id).await;
        assert_eq!(
            held["attachedChannels"].as_array().map(Vec::len),
            Some(1),
            "case {case:?}: expected the input to stay held by the one channel that was \
             created, got {:?}",
            held["attachedChannels"]
        );
    }
}

/// Rule, over the trajectory a client recovers along: because the refused creates stored
/// nothing, the input they named is still free, so the corrected create succeeds instead of
/// colliding with a channel that was never created.
#[tokio::test]
async fn a_create_corrected_after_a_role_refusal_succeeds() {
    let (router, iam) = medialive_with_iam();
    let case = "corrected after two role refusals";
    let input_id = attachable_input(&router, "recovered-feed").await;

    // Both halves of the role question, refused in turn on the SAME input.
    let refused = [
        format!("arn:aws:iam::{ACCOUNT}:role/medialive-recovery-absent"),
        role_with_trust(
            &iam,
            "medialive-recovery-other-service",
            "/",
            &trust_allowing(&[OTHER_SERVICE]),
        )
        .await,
    ];
    for (attempt, role_arn) in refused.iter().enumerate() {
        let channel_name = format!("recovered-channel-refused-{attempt}");
        let (status, payload) = call(
            &router,
            "POST",
            "/prod/channels",
            Some(create_channel_body(&channel_name, &input_id, Some(role_arn))),
        )
        .await;
        assert_eq!(
            status, 422,
            "case {case:?} attempt {attempt}: expected the role refusal, got {status}: {payload}"
        );
        assert_input_is_free(&router, case, &input_id).await;
        assert_no_channel_named(&router, case, &channel_name).await;
    }

    // The retry with a role this service may assume: the input was never taken, so this is a
    // create and not a conflict.
    let good_role = role_with_trust(
        &iam,
        "medialive-recovery-role",
        "/",
        &trust_allowing(&[CHANNEL_SERVICE_PRINCIPAL]),
    )
    .await;
    let (status, created) = call(
        &router,
        "POST",
        "/prod/channels",
        Some(create_channel_body(
            "recovered-channel",
            &input_id,
            Some(&good_role),
        )),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: the corrected create must succeed, got {status}: {created}"
    );
    assert_eq!(
        created.pointer("/channel/state").and_then(Value::as_str),
        Some("CREATING"),
        "case {case:?}: expected the created channel in CREATING, got {created}"
    );
    assert_eq!(
        created
            .pointer("/channel/pipelinesRunningCount")
            .and_then(Value::as_u64),
        Some(0),
        "case {case:?}: expected no pipeline running on a channel just created, got {created}"
    );
    let channel_id = created
        .pointer("/channel/id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let held = describe_input(&router, case, &input_id).await;
    assert_eq!(
        held["attachedChannels"],
        json!([channel_id]),
        "case {case:?}: expected the corrected create to be what takes the attachment, got {:?}",
        held["attachedChannels"]
    );
}
