// SPDX-License-Identifier: CC0-1.0

//! Where a caller EC2 refuses on the policies in force is told to READ THE DECISION back.
//!
//! THE RULE UNDER TEST: an authorization denial a service decides by evaluating the IAM
//! policies in force closes with a pointer to the authorization details of that one request —
//! the console address those details can be read at and the API to read them from, naming the
//! SAME per-request authorization id in both. "Supported services include an authorization ID
//! in the access denied error message. Pass that ID to this operation to retrieve the details"
//! (`GetRequestAuthorizationDetails`), so the id is how a caller gets from a refusal to WHICH
//! statement withheld the call — and it names a record the service that owns those details
//! serves, read back here over that service's own wire rather than out of a store this suite
//! reached into. The console named is the one of the Region this REGIONAL endpoint decided the
//! call in.
//!
//! The one addition for some of them is the encoded authorization failure message of that very
//! decision ("only certain Amazon Web Services operations return an encoded message",
//! `sts:DecodeAuthorizationMessage`): the refusals of those operations CLOSE with the blob,
//! after the pointer, which the last test of this suite pins.
//!
//! The rows span what the rule generalises over: which document reached the decision (an
//! explicit `Deny` in an identity-based policy, the absence of any allow in one, an explicit
//! `Deny` in a session policy, a scope that allows nothing of the kind), whether the decision
//! was taken on a resource the request ADDRESSES or over every resource, which action was
//! asked for, the Region the call was decided in, and the class of credential that signed it
//! (a role session, an IAM user's long-term access key). No row is the specification: each is
//! one input along the rule.

use std::sync::Arc;

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use super::account_wide_read_authorization::{element, iam_call, statement, ACCOUNT_KEY_ID, REGION};
use super::denied_launch_probe_encoded_message::{assumed, role_with};
use super::ec2_query::{
    assert_refusal_pointer, error_code, error_message, refusal_authorization_id, API_VERSION,
};

/// EC2's error code for a caller that may not perform the action it asked for.
const UNAUTHORIZED_OPERATION: &str = "UnauthorizedOperation";

/// EC2's fixed opening sentence of an authorization refusal.
const NOT_AUTHORIZED_SENTENCE: &str = "You are not authorized to perform this operation.";

/// A second Region, so a row can show that the console the pointer names is the one of the
/// Region the refused call was decided in rather than a fixed one.
const OTHER_REGION: &str = "us-west-2";

/// What a refusal that hands the caller an encoded authorization failure message names before
/// the blob, written out here as AWS words it.
const ENCODED_MESSAGE_MARKER: &str = " Encoded authorization failure message: ";

/// IAM's own signing name, which the authorization-details read is addressed at: the record
/// belongs to the identity surface.
const IAM_SIGNING_NAME: &str = "iam";

/// The `EvaluatedEffect` the record reports for a decision a statement about the request
/// explicitly denied, and for one nothing allowed — the two the model's enum names for a
/// refusal ("`EXPLICIT_DENY` - The action was explicitly denied by a policy", "`IMPLICIT_DENY`
///   - The action was denied because at least one required authorization check had no matching
///     allow statement").
const EXPLICIT_DENY_EFFECT: &str = "EXPLICIT_DENY";
const IMPLICIT_DENY_EFFECT: &str = "IMPLICIT_DENY";

/// The resource an action that supports no resource-level permissions is judged against, as
/// IAM writes it: every resource.
const EVERY_RESOURCE: &str = "*";

/// The emulator the rows drive: EC2, the identity service whose documents the decision is read
/// from, the token service that mints the sessions, and the service that OWNS the authorization
/// details of a refused request — all on ONE engine, as the assembled emulator mounts them.
fn emulator_with_authorization_details() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_ec2_amazonec2::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_iamtoolbox_authrequestservice::EmulatedService::new(engine),
    );
    router
}

/// One EC2 call signed by `akid` for `region`.
async fn ec2_in(
    router: &MultiServiceRouter,
    region: &str,
    akid: &str,
    action: &str,
    params: &[(&str, &str)],
) -> (u16, String) {
    super::ec2_query::query_call_as(router, region, "ec2", API_VERSION, akid, action, params).await
}

/// A VPC of the account in `region`, created through this emulator: the resource the rows that
/// address one name, so the ARN a refusal states is the ARN of something the account holds.
async fn vpc_in(router: &MultiServiceRouter, case: &str, region: &str, cidr: &str) -> String {
    let (status, created) = ec2_in(
        router,
        region,
        ACCOUNT_KEY_ID,
        "CreateVpc",
        &[("CidrBlock", cidr)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the VPC must be created in {region}, got {status} {created}"
    );
    element(case, &created, "vpcId")
}

/// The ARN a refusal names a VPC of `region` by.
fn vpc_arn(region: &str, vpc_id: &str) -> String {
    ::engine::emulator_arn("ec2", region, &format!("vpc/{vpc_id}"))
}

/// `GET /authorization-details/{id}`: the read the service that owns those details serves,
/// signed as the account.
async fn authorization_details(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential={ACCOUNT_KEY_ID}/20260101/{REGION}/{IAM_SIGNING_NAME}/\
         aws4_request, SignedHeaders=host, Signature=0"
    );
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("/authorization-details/{id}"))
        .header("host", format!("{IAM_SIGNING_NAME}.amazonaws.com"))
        .header("authorization", authorization)
        .body(bytes::Bytes::new())
        .expect("a well-formed GetRequestAuthorizationDetails request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = response.into_body();
    let parsed = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Assert that the record filed under `id` reports the decision the gate took: the action it
/// was taken on, the resource it was taken against, and the effect it was reached under.
async fn assert_record_of(
    router: &MultiServiceRouter,
    case: &str,
    id: &str,
    action: &str,
    judged: &str,
    effect: &str,
) {
    let (status, detail) = authorization_details(router, id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the authorization id {id:?} the refusal handed out must resolve, got \
         {status} {detail:?}"
    );
    let evaluation = detail
        .get("evaluations")
        .and_then(Value::as_array)
        .and_then(|evaluations| evaluations.first())
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        (
            evaluation.get("action").and_then(Value::as_str),
            evaluation.get("resource").and_then(Value::as_str),
            evaluation.get("evaluatedEffect").and_then(Value::as_str),
        ),
        (Some(action), Some(judged), Some(effect)),
        "case {case:?}: expected the record to report the decision the gate took, got {detail:?}"
    );
}

/// Which document reached a row's decision, which decides both the clause its sentence closes
/// with and the effect the record of it reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DecidedBy {
    /// An explicit `Deny` about the request in an identity-based document.
    IdentityDeny,
    /// No readable identity-based document allows the action at all.
    NoIdentityAllow,
    /// An explicit `Deny` about the request in a session policy the mint passed.
    ScopeDeny,
    /// The session policies in force allow nothing covering the action.
    NoScopeAllow,
}

impl DecidedBy {
    /// The reason clause the sentence closes with, read from the shared wording every service
    /// that reaches the same decision states rather than spelled again here.
    fn reason(self, action: &str) -> String {
        match self {
            Self::IdentityDeny => {
                service_common::iam_authorization::IDENTITY_POLICY_EXPLICIT_DENY.to_string()
            }
            Self::NoIdentityAllow => {
                service_common::iam_authorization::no_identity_policy_allows(action)
            }
            Self::ScopeDeny => {
                service_common::iam_authorization::SESSION_POLICY_EXPLICIT_DENY.to_string()
            }
            Self::NoScopeAllow => service_common::iam_authorization::no_session_policy_allows(action),
        }
    }

    /// The effect the record of that decision reports.
    fn effect(self) -> &'static str {
        match self {
            Self::IdentityDeny | Self::ScopeDeny => EXPLICIT_DENY_EFFECT,
            Self::NoIdentityAllow | Self::NoScopeAllow => IMPLICIT_DENY_EFFECT,
        }
    }
}

/// One row: the documents in force on the role a session is minted of, the call that session
/// makes, and which document refuses it.
struct Row {
    case: &'static str,
    role: &'static str,
    /// The identity-based document put on that role.
    document: String,
    /// The session policy the mint passes, if any.
    scope: Option<String>,
    /// The EC2 operation the refused call names.
    operation: &'static str,
    /// The Region the refused call is decided in.
    region: &'static str,
    /// Whether the call addresses the Region's VPC, which is then the resource the refusal is
    /// stated ON; a call that addresses none names no resource.
    addresses_the_vpc: bool,
    decided_by: DecidedBy,
}

/// A document allowing `allowed` over every resource and denying `denied`.
fn allow_then_deny(allowed: &str, denied: &str) -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[
         {{"Effect":"Allow","Action":"{allowed}","Resource":"*"}},
         {{"Effect":"Deny","Action":"{denied}","Resource":"*"}}]}}"#
    )
}

/// RULE: see the module docs — every refusal EC2 decides on the policies in force closes with
/// the pointer at the authorization details of that one request, and the id it hands out
/// resolves to the record of the decision the gate took.
#[tokio::test]
async fn every_authorization_denial_points_at_the_detail_of_its_decision() {
    let router = emulator_with_authorization_details();
    let home_vpc = vpc_in(&router, "the Region every row but one is decided in", REGION,
        "10.31.0.0/16")
    .await;
    let other_vpc = vpc_in(&router, "the other Region one row is decided in", OTHER_REGION,
        "10.32.0.0/16")
    .await;

    let rows = vec![
        Row {
            case: "a read no identity-based document allows, judged over every resource",
            role: "detail-pointer-no-grant",
            document: statement("Allow", "secretsmanager:*", "*"),
            scope: None,
            operation: "DescribeVpcs",
            region: REGION,
            addresses_the_vpc: false,
            decided_by: DecidedBy::NoIdentityAllow,
        },
        Row {
            case: "a tagging an identity-based deny refuses, on the VPC it addresses",
            role: "detail-pointer-identity-deny",
            document: allow_then_deny("ec2:*", "ec2:CreateTags"),
            scope: None,
            operation: "CreateTags",
            region: REGION,
            addresses_the_vpc: true,
            decided_by: DecidedBy::IdentityDeny,
        },
        Row {
            case: "a tagging outside the scope the mint passed",
            role: "detail-pointer-scope-silent",
            document: statement("Allow", "ec2:*", "*"),
            scope: Some(statement("Allow", "ec2:Describe*", "*")),
            operation: "CreateTags",
            region: REGION,
            addresses_the_vpc: true,
            decided_by: DecidedBy::NoScopeAllow,
        },
        Row {
            case: "a delete the scope explicitly denies",
            role: "detail-pointer-scope-deny",
            document: statement("Allow", "ec2:*", "*"),
            scope: Some(allow_then_deny("ec2:*", "ec2:DeleteVpc")),
            operation: "DeleteVpc",
            region: REGION,
            addresses_the_vpc: true,
            decided_by: DecidedBy::ScopeDeny,
        },
        Row {
            case: "the same absent grant, decided in another Region",
            role: "detail-pointer-other-region",
            document: statement("Allow", "secretsmanager:*", "*"),
            scope: None,
            operation: "CreateTags",
            region: OTHER_REGION,
            addresses_the_vpc: true,
            decided_by: DecidedBy::NoIdentityAllow,
        },
    ];

    for row in rows {
        let Row {
            case,
            role,
            document,
            scope,
            operation,
            region,
            addresses_the_vpc,
            decided_by,
        } = row;
        role_with(&router, case, role, &document).await;
        let (akid, principal, _) =
            assumed(&router, case, role, "detail-pointer", scope.as_deref()).await;

        let vpc_id = if region == REGION {
            home_vpc.as_str()
        } else {
            other_vpc.as_str()
        };
        let mut params: Vec<(&str, &str)> = Vec::new();
        if addresses_the_vpc {
            match operation {
                "CreateTags" => {
                    params.push(("ResourceId.1", vpc_id));
                    params.push(("Tag.1.Key", "owner"));
                    params.push(("Tag.1.Value", "detail-pointer"));
                }
                _ => params.push(("VpcId", vpc_id)),
            }
        }
        let (status, refused) = ec2_in(&router, region, &akid, operation, &params).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (403, UNAUTHORIZED_OPERATION),
            "case {case:?}: the call must be refused as unauthorized, got {status} {refused}"
        );

        let action = format!("ec2:{operation}");
        let reason = decided_by.reason(&action);
        let sentence = if addresses_the_vpc {
            format!(
                "{NOT_AUTHORIZED_SENTENCE} User: {principal} is not authorized to perform: \
                 {action} on resource: {} {reason}.",
                vpc_arn(region, vpc_id)
            )
        } else {
            format!(
                "{NOT_AUTHORIZED_SENTENCE} User: {principal} is not authorized to perform: \
                 {action} {reason}"
            )
        };
        let message = error_message(&refused);
        // The pointer closes the refusal, in the console of the Region this endpoint decided
        // the call in, naming one id in the console address and again after the API.
        let authorization_id = assert_refusal_pointer(case, &message, &sentence, region);
        // ... and that id resolves, in the service that OWNS the record, to the decision the
        // gate took.
        let judged = if addresses_the_vpc {
            vpc_arn(region, vpc_id)
        } else {
            EVERY_RESOURCE.to_string()
        };
        assert_record_of(
            &router,
            case,
            &authorization_id,
            &action,
            &judged,
            decided_by.effect(),
        )
        .await;
    }
}

/// RULE: the pointer is about the DECISION and not about the kind of credential that was
/// refused, so a call signed with an IAM user's long-term access key closes with it too — and
/// the record it names reports the decision taken on that user's own documents.
#[tokio::test]
async fn a_long_term_key_is_pointed_at_its_detail_too() {
    let router = emulator_with_authorization_details();
    let case = "an IAM user whose own documents allow another service only";
    let user = "detail-pointer-user";
    let (status, created) = iam_call(&router, "CreateUser", &[("UserName", user)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the user must be created, got {status} {created}"
    );
    let user_arn = element(case, &created, "Arn");
    let document = statement("Allow", "s3:*", "*");
    let (status, put) = iam_call(
        &router,
        "PutUserPolicy",
        &[
            ("UserName", user),
            ("PolicyName", "another-service"),
            ("PolicyDocument", &document),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the document must be stored, got {status} {put}"
    );
    let (status, minted) = iam_call(&router, "CreateAccessKey", &[("UserName", user)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the access key must be minted, got {status} {minted}"
    );
    let akid = element(case, &minted, "AccessKeyId");

    let (status, refused) = ec2_in(&router, REGION, &akid, "DescribeVpcs", &[]).await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (403, UNAUTHORIZED_OPERATION),
        "case {case:?}: the read must be refused as unauthorized, got {status} {refused}"
    );
    let action = "ec2:DescribeVpcs";
    let sentence = format!(
        "{NOT_AUTHORIZED_SENTENCE} User: {user_arn} is not authorized to perform: {action} {}",
        service_common::iam_authorization::no_identity_policy_allows(action)
    );
    let message = error_message(&refused);
    let authorization_id = assert_refusal_pointer(case, &message, &sentence, REGION);
    assert_record_of(
        &router,
        case,
        &authorization_id,
        action,
        EVERY_RESOURCE,
        IMPLICIT_DENY_EFFECT,
    )
    .await;
}

/// RULE: the id names the authorization details of ONE refused request, so the same call
/// refused twice is pointed at two records — and an id no refusal handed out names none.
#[tokio::test]
async fn each_refused_request_is_pointed_at_a_record_of_its_own() {
    let router = emulator_with_authorization_details();
    let case = "the same refused read, made three times";
    let role = "detail-pointer-repeated";
    role_with(&router, case, role, &statement("Allow", "sqs:*", "*")).await;
    let (akid, _, _) = assumed(&router, case, role, "repeated", None).await;

    let mut minted: Vec<String> = Vec::new();
    for _ in 0..3 {
        let (status, refused) = ec2_in(&router, REGION, &akid, "DescribeSubnets", &[]).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (403, UNAUTHORIZED_OPERATION),
            "case {case:?}: each read must be refused, got {status} {refused}"
        );
        let message = error_message(&refused);
        let authorization_id = refusal_authorization_id(&message).unwrap_or_else(|| {
            panic!("case {case:?}: expected a pointer at the detail, got {message:?}")
        });
        minted.push(authorization_id.to_string());
    }
    let distinct: std::collections::BTreeSet<&String> = minted.iter().collect();
    assert_eq!(
        distinct.len(),
        minted.len(),
        "case {case:?}: expected each refusal to name a record of its own, got {minted:?}"
    );
    for id in &minted {
        assert_record_of(
            &router,
            case,
            id,
            "ec2:DescribeSubnets",
            EVERY_RESOURCE,
            IMPLICIT_DENY_EFFECT,
        )
        .await;
    }

    // An id of the shape the record service admits that no refusal handed out names nothing.
    let case = "an authorization id no refusal minted";
    let (status, detail) = authorization_details(&router, "nosuchrecordwasfiledatall").await;
    assert_eq!(
        status, 404,
        "case {case:?}: expected the read to find no record, got {status} {detail:?}"
    );
}

/// One row of the table below: the operation refused, the parameters its call carries, and
/// whether its refusal hands the caller the encoded authorization failure message rather than
/// the pointer at the record of the decision.
struct BlobRow {
    operation: &'static str,
    params: &'static [(&'static str, &'static str)],
    carries_the_blob: bool,
}

/// RULE: every refusal closes the sentence stating the decision with the pointer at the record
/// of it, and the refusal of an operation whose recorded contract hands the caller the encoded
/// authorization failure message carries that blob after the pointer — so a caller of such an
/// operation is handed both readings of the one decision, and a caller of every other operation
/// the pointer alone.
#[tokio::test]
async fn a_refusal_carrying_the_encoded_message_also_points_at_its_detail() {
    let router = emulator_with_authorization_details();
    let case = "a session whose role allows nothing of this service";
    let role = "detail-pointer-launcher";
    role_with(&router, case, role, &statement("Allow", "sns:*", "*")).await;
    let (akid, _, _) = assumed(&router, case, role, "launcher", None).await;

    let rows: &[BlobRow] = &[
        BlobRow {
            operation: "RunInstances",
            params: &[("MinCount", "1"), ("MaxCount", "1")],
            carries_the_blob: true,
        },
        BlobRow {
            operation: "CreateVolume",
            params: &[("AvailabilityZone", "us-east-1a")],
            carries_the_blob: true,
        },
        BlobRow {
            operation: "CreateVpc",
            params: &[("CidrBlock", "10.33.0.0/16")],
            carries_the_blob: false,
        },
        BlobRow {
            operation: "DescribeVpcs",
            params: &[],
            carries_the_blob: false,
        },
    ];
    for BlobRow {
        operation,
        params,
        carries_the_blob,
    } in rows
    {
        let (status, refused) = ec2_in(&router, REGION, &akid, operation, params).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (403, UNAUTHORIZED_OPERATION),
            "case {operation:?}: the call must be refused as unauthorized, got {status} {refused}"
        );
        let message = error_message(&refused);
        assert_eq!(
            message.contains(ENCODED_MESSAGE_MARKER),
            *carries_the_blob,
            "case {operation:?}: expected the encoded authorization failure message: \
             {carries_the_blob}, got {message:?}"
        );
        // The pointer at the record of the decision closes the statement of EVERY refusal,
        // whether or not the blob follows it.
        let stated = match *carries_the_blob {
            true => {
                super::denied_launch_probe_encoded_message::sentence_and_blob(operation, &message).0
            }
            false => message.clone(),
        };
        assert!(
            refusal_authorization_id(&stated).is_some(),
            "case {operation:?}: expected a pointer at the authorization details, got {message:?}"
        );
        // Whichever closes it, the sentence it closes is the one refusal sentence.
        assert!(
            message.starts_with(NOT_AUTHORIZED_SENTENCE),
            "case {operation:?}: expected EC2's own opening sentence, got {message:?}"
        );
    }
}
