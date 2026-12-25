// SPDX-License-Identifier: CC0-1.0

//! What a READ and a LISTING made under a `RoleArn` are carried out with.
//!
//! The rule every case here holds the service to: **a request naming a role is carried out as
//! that role — "the role specified must have the permissions required for this operation"
//! (`GetResource$RoleArn`, `ListResources$RoleArn`) — so the type's read or list handler makes
//! the owning service's call with that role's credentials, and a call the policies in force on
//! the role do not allow is a handler that FAILS rather than an answer from the service's own
//! privileges. The handler PATH classifies the refusal: a read reports the authorization
//! failure it is (`AccessDeniedException`, `HandlerErrorCode` `AccessDenied`) and states the
//! handler's own sentence naming the call that did not happen, while a listing maps it to no
//! verdict of its own (`InvalidRequestException`, `HandlerErrorCode` `InvalidRequest`) and
//! propagates the owning service's own account of the refused call — the principal, the action
//! and the resource, with its client's rendering of the call around them. Either way the
//! answer says nothing about what the account holds.**
//!
//! The rows differ along what the rule generalises over: which of IAM's rules withheld the
//! grant (an explicit `Deny`, no statement at all, a grant scoped to another resource, a role
//! carrying no policy whatsoever), which type's handler would have made the call — and so which
//! downstream action is denied — and whether the resource the read names is even there. The
//! control every refusal is read against is the identical request once the role IS granted the
//! call, which is answered.
//!
//! `role_arn_permissions` holds the same rule for the paths that WRITE, where the refusal is
//! reported on the request's own terminal event; a read and a listing report it inline,
//! because neither starts a resource operation request.

use serde_json::{json, Value};

use service_common::iam_authorization as authz;
use service_common::iam_role::assumed_role_session_arn;

use super::assumed_role_session::session_name_in;
use super::emulator::{code, message, Emulator, SIGNING_REGION};
use super::role_arn_permissions::{allow_but_deny, bare_role, one_statement, role_with};

/// The type whose resources live in the CloudWatch Logs service's own store, read through
/// `logs:DescribeLogGroups`.
const LOG_GROUP: &str = "AWS::Logs::LogGroup";

/// A second such type of the same owning service, read through `logs:DescribeLogStreams` — so
/// what a case pins is the call the handler makes rather than one type.
const LOG_STREAM: &str = "AWS::Logs::LogStream";

/// The owning service's API action each type's read and list handler makes.
const DESCRIBE_GROUPS: &str = "logs:DescribeLogGroups";
const DESCRIBE_STREAMS: &str = "logs:DescribeLogStreams";

// The name of the SESSION this service's handler calls are made under is one minted for the
// REQUEST, so an expectation about a refusal names the session that refusal stated
// (`super::assumed_role_session`, the suite that holds the per-request rule).

/// The name the CloudWatch Logs client those handlers reach that service through carries,
/// which its rendering of an exception names the service by.
const RELAYED_SERVICE: &str = "CloudWatchLogs";

/// The status that service answers a call it refuses with.
const REFUSAL_STATUS: u16 = 400;

/// The fixed text a handler verdict is bracketed by, around the diagnostic it carries.
const WRAPPER_OPENING: &str = " Handler returned status FAILED: ";

/// The fixed text a handler verdict closes with, around the code it failed with and the token
/// of the invocation that failed.
fn wrapper_closing(handler_error_code: &str) -> String {
    format!(" (HandlerErrorCode: {handler_error_code}, RequestToken: ")
}

/// Hold `body` to a handler verdict carrying `detail` under `handler_error_code`, and answer
/// the token of the handler invocation it reported.
fn handler_verdict(case: &str, body: &Value, type_name: &str, code: &str, detail: &str) -> String {
    let stated = message(body);
    let opening = format!("{type_name}{WRAPPER_OPENING}{detail}");
    let rest = stated
        .strip_prefix(&opening)
        .and_then(|rest| rest.strip_prefix(wrapper_closing(code).as_str()))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the handler verdict {opening:?} under {code:?}, got \
                 {stated:?}"
            )
        });
    let token = rest.strip_suffix(')').unwrap_or_else(|| {
        panic!("case {case:?}: expected the message to close on the failing token, got {stated:?}")
    });
    assert!(
        !token.is_empty(),
        "case {case:?}: expected the handler invocation to be identified, got {stated:?}"
    );
    token.to_string()
}

/// The sentence the owning service refuses `action` on `resource` with, for a call made as a
/// session of `role_arn` that no document of the role allows — the tree's one wording of such a
/// refusal, read from there rather than written out here.
///
/// `session` is the session the refusal being read NAMED: the role is assumed per request, so
/// the name is one of that request's own and an expectation carries whatever the message it is
/// compared against stated ([`session_name_in`], which holds it to the domain a session may be
/// named in).
fn unallowed_sentence(role_arn: &str, session: &str, action: &str, resource: &str) -> String {
    let reported = authz::reported_action(action);
    authz::not_authorized_by_identity_policy(
        &assumed_role_session_arn(role_arn, session),
        &reported,
        resource,
        &authz::no_identity_policy_allows(&reported),
    )
}

/// The resource the owning service authorizes a call naming NO log group or stream on: the ARN
/// that service builds for a call that names neither.
fn enumerated_resource() -> String {
    format!("arn:aws:logs:{SIGNING_REGION}:{}:log-group::log-stream:", ::engine::emulator_account_id())
}

/// One row of the withheld-call table: what it is about, and the policy in force on the role.
struct Withheld {
    case: &'static str,
    /// The document the role carries, or `None` for a role carrying none at all.
    policy: Option<Value>,
}

fn withheld_rows() -> Vec<Withheld> {
    vec![
        Withheld {
            case: "an explicit Deny of the read call",
            policy: Some(allow_but_deny(json!("logs:*"), json!("logs:Describe*"))),
        },
        Withheld {
            case: "no statement of the role allows it",
            policy: Some(one_statement("Allow", json!("s3:*"), json!("*"))),
        },
        Withheld {
            case: "a grant scoped to another resource",
            policy: Some(one_statement(
                "Allow",
                json!("logs:*"),
                json!("arn:aws:logs:us-east-1:000000000000:log-group:another:*"),
            )),
        },
        Withheld {
            case: "a role carrying no policy at all",
            policy: None,
        },
    ]
}

#[tokio::test]
async fn a_read_made_under_a_role_that_may_not_make_the_call_is_refused() {
    let emulator = Emulator::with_cloudwatch_logs_and_iam();
    let group = "role-scoped-read";
    let identifier = emulator
        .provision(LOG_GROUP, &json!({ "LogGroupName": group }))
        .await;

    let mut tokens: Vec<String> = Vec::new();
    for (index, row) in withheld_rows().into_iter().enumerate() {
        let role_name = format!("read-scoped-role-{index}");
        let role = match &row.policy {
            Some(policy) => role_with(&emulator, &role_name, policy).await,
            None => bare_role(&emulator, &role_name).await,
        };
        // The resource the read names makes no difference: the refusal is about the CALL, so a
        // group that is there and one that is not are answered alike — which is what keeps a
        // refused read from telling the caller what the account holds.
        for (reference, named) in [
            (identifier.as_str(), "the group the create made"),
            ("role-scoped-absent", "a group nothing created"),
        ] {
            let case = format!("{} ({named})", row.case);
            let (status, body) = emulator
                .cc(
                    "GetResource",
                    json!({ "TypeName": LOG_GROUP, "Identifier": reference, "RoleArn": &role }),
                )
                .await;
            assert_eq!(
                status, 403,
                "case {case:?}: expected HTTP 403, got {status} with body {body:?}"
            );
            assert!(
                code(&body).contains("AccessDeniedException"),
                "case {case:?}: expected AccessDeniedException, got {:?} with message {:?}",
                code(&body),
                message(&body)
            );
            let token = handler_verdict(
                &case,
                &body,
                LOG_GROUP,
                "AccessDenied",
                &format!("Access denied for operation '{DESCRIBE_GROUPS}'."),
            );
            // Nothing of the policy evaluation travels out: the caller learns which grant the
            // role is missing and nothing about the account or the resource.
            let stated = message(&body);
            assert!(
                !stated.contains(group) && !stated.contains(&role),
                "case {case:?}: expected no resource and no principal in the verdict, got \
                 {stated:?}"
            );
            assert!(
                !tokens.contains(&token),
                "case {case:?}: expected each refusal its own handler invocation, got {token:?} \
                 twice"
            );
            tokens.push(token);
        }
    }

    // The control: the same read, once the role IS granted the call, answers the group.
    let granted = role_with(
        &emulator,
        "read-granted-role",
        &one_statement("Allow", json!("logs:*"), json!("*")),
    )
    .await;
    let answered = emulator
        .cc_ok(
            "GetResource",
            json!({ "TypeName": LOG_GROUP, "Identifier": &identifier, "RoleArn": &granted }),
        )
        .await;
    assert_eq!(
        answered["ResourceDescription"]["Identifier"].as_str(),
        Some(identifier.as_str()),
        "case \"a role granted the read\": expected the resource, got {answered:?}"
    );
}

#[tokio::test]
async fn a_listing_made_under_such_a_role_relays_the_denied_call() {
    let emulator = Emulator::with_cloudwatch_logs_and_iam();
    emulator
        .provision(LOG_GROUP, &json!({ "LogGroupName": "role-scoped-listing" }))
        .await;

    for (index, row) in withheld_rows().into_iter().enumerate() {
        let case = row.case;
        let role_name = format!("listing-scoped-role-{index}");
        let role = match &row.policy {
            Some(policy) => role_with(&emulator, &role_name, policy).await,
            None => bare_role(&emulator, &role_name).await,
        };
        let (status, body) = emulator
            .cc(
                "ListResources",
                json!({ "TypeName": LOG_GROUP, "RoleArn": &role }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
        );
        assert!(
            code(&body).contains("InvalidRequestException"),
            "case {case:?}: expected InvalidRequestException, got {:?} with message {:?}",
            code(&body),
            message(&body)
        );
        // The actionable part is the DOWNSTREAM action that was denied, which the relayed
        // sentence names.
        let stated = message(&body);
        assert!(
            stated.contains(DESCRIBE_GROUPS),
            "case {case:?}: expected the denied downstream action in the message, got {stated:?}"
        );
        assert!(
            stated.contains(&format!(
                "(Service: {RELAYED_SERVICE}, Status Code: {REFUSAL_STATUS}, Request ID: "
            )) && stated.contains("(SDK Attempt Count: 1)"),
            "case {case:?}: expected the client's rendering of the refused call, got {stated:?}"
        );
        assert!(
            stated.starts_with(&format!("{LOG_GROUP}{WRAPPER_OPENING}"))
                && stated.contains(wrapper_closing("InvalidRequest").as_str()),
            "case {case:?}: expected the handler envelope around it, got {stated:?}"
        );
    }

    // A role with NO grant at all states the sentence IAM's default deny is worded with, naming
    // the session the call was made as and the resource a call naming no group is taken on.
    let bare = bare_role(&emulator, "listing-bare-role").await;
    let (_, body) = emulator
        .cc(
            "ListResources",
            json!({ "TypeName": LOG_GROUP, "RoleArn": &bare }),
        )
        .await;
    let expected = unallowed_sentence(
        &bare,
        &session_name_in(
            "a role carrying no policy at all",
            &message(&body),
            &bare,
        ),
        DESCRIBE_GROUPS,
        &enumerated_resource(),
    );
    assert!(
        message(&body).contains(&expected),
        "case \"a role carrying no policy at all\": expected the owning service's own sentence \
         {expected:?}, got {:?}",
        message(&body)
    );

    // The control: granted the call, the same listing reports the account's groups.
    let granted = role_with(
        &emulator,
        "listing-granted-role",
        &one_statement("Allow", json!("logs:*"), json!("*")),
    )
    .await;
    let listed = emulator
        .cc_ok(
            "ListResources",
            json!({ "TypeName": LOG_GROUP, "RoleArn": &granted }),
        )
        .await;
    let identifiers: Vec<String> = listed["ResourceDescriptions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|description| description["Identifier"].as_str().unwrap_or_default().to_string())
        .collect();
    assert!(
        identifiers.contains(&"role-scoped-listing".to_string()),
        "case \"a role granted the listing\": expected the group to be listed, got \
         {identifiers:?}"
    );
}

#[tokio::test]
async fn the_call_the_refusal_names_is_the_one_that_types_handler_makes() {
    // The same rule on a SECOND type of the same owning service: its read handler makes another
    // call, so the sentence names that one — which is what says the catalogue of calls is the
    // type's rather than the service's.
    let emulator = Emulator::with_cloudwatch_logs_and_iam();
    let group = "role-scoped-stream-group";
    emulator
        .provision(LOG_GROUP, &json!({ "LogGroupName": group }))
        .await;
    let stream = emulator
        .provision(
            LOG_STREAM,
            &json!({ "LogGroupName": group, "LogStreamName": "role-scoped-stream" }),
        )
        .await;
    let role = role_with(
        &emulator,
        "stream-scoped-role",
        &allow_but_deny(json!("logs:*"), json!("logs:DescribeLogStreams")),
    )
    .await;

    let (status, body) = emulator
        .cc(
            "GetResource",
            json!({ "TypeName": LOG_STREAM, "Identifier": &stream, "RoleArn": &role }),
        )
        .await;
    assert_eq!(
        status, 403,
        "case \"a stream read the role is denied\": expected HTTP 403, got {status} with body \
         {body:?}"
    );
    handler_verdict(
        "a stream read the role is denied",
        &body,
        LOG_STREAM,
        "AccessDenied",
        &format!("Access denied for operation '{DESCRIBE_STREAMS}'."),
    );

    // And a request naming NO role is carried out with the caller's own credentials, which this
    // decision never judges: the same read answers the stream.
    let reported = emulator.properties(LOG_STREAM, &stream).await;
    assert_eq!(
        reported["LogStreamName"].as_str(),
        Some("role-scoped-stream"),
        "case \"a request naming no role\": expected the read to report the stream, got \
         {reported:?}"
    );
}
