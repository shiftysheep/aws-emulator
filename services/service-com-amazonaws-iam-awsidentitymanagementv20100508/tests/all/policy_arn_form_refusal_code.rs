// SPDX-License-Identifier: CC0-1.0

//! WHICH error code IAM answers a member that must name a MANAGED POLICY with when the value
//! supplied for it is not a managed policy's ARN.
//!
//! The rule under test: a value supplied for a member that must name a managed policy
//! (`PolicyArn`, `PermissionsBoundary`) and that cannot be read as a managed policy's ARN —
//! `arn:<partition>:iam::<account>:policy/<path><name>`, with an empty region segment because
//! IAM is global — is refused HTTP 400 under the class of the READING that rejected it. A
//! value IAM's ARN parser cannot read at all (not an ARN, or an identifier past the length
//! IAM publishes for a policy) never reaches the service's own reading of the member and
//! carries the query protocol's service-common code `ValidationError`; an ARN that READS and
//! names another service or another resource type failed that reading and carries the
//! operation's modelled `InvalidInputException` (`awsQueryError` code `InvalidInput`). The
//! operations that must decide a policy's ATTACHABILITY read the value before anything else
//! can be said about it and answer BOTH readings with the validation fault. The code, not only
//! the sentence, is what a client branches on: an SDK maps the two to different exception
//! types.
//!
//! The table spans what the rule generalises over: the OPERATION the member arrives at (every
//! operation of this service that takes one — the three attaches and the three detaches, the
//! reads, the version calls, the tag calls, the two boundary puts and the two creates that
//! carry a boundary), and the WAY the value misses the form (no `arn:` frame at all, another
//! service's ARN, another IAM resource type, a region segment IAM's ARNs never carry, an
//! empty partition or account field, an empty path segment, and a `policy` resource with no
//! name after its path). No single row is the specification.
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one shared
//! `InMemoryEngine`, exactly as the production router does, so what is under test is the HTTP
//! behaviour (status, awsQuery error code, message) a client on the socket sees. The awsQuery
//! harness (router, call, element, error_code) is the one `tests/all/user_lifecycle.rs` owns
//! and every suite in this crate shares.

use smithy_server_runtime::MultiServiceRouter;

use crate::role_template_acquisition::{
    DEFAULT_MINOR_VERSION, TEMPLATE_ARN, acquire, held_roles, seed, template,
};
use crate::user_lifecycle::{
    account_id, call, element, elements, error_code, router, router_with_engine,
};

/// The code the query protocol answers a request whose value its ARN parser cannot read with,
/// written out here rather than read from the implementation.
const FORM_REFUSAL_CODE: &str = "ValidationError";

/// The code an operation's modelled `InvalidInputException` renders on this wire
/// (`awsQueryError` code `InvalidInput`) — the code an ARN that READS and names another
/// service or resource type carries, outside the attachability family.
const MODELLED_INPUT_CODE: &str = "InvalidInput";

/// A trust policy every role here needs to exist at all.
const TRUST_POLICY: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"glue.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// The document the fixture policy carries, and the one a `CreatePolicyVersion` row sends.
const DOCUMENT: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#;

/// The two fixed halves of AWS's sentence for a value its generic ARN parser cannot read,
/// with the empty reading an unreadable value leaves between them.
const UNPARSEABLE_ARN: &str = "Invalid ARN:  Could not be parsed!";

/// AWS's sentence for a value the attach-side reading cannot use as a policy ARN: fixed text
/// around the value the request supplied.
fn arn_not_valid(value: &str) -> String {
    format!("ARN {value} is not valid.")
}

/// One form parameter, owned.
fn param(name: &str, value: &str) -> (String, String) {
    (name.to_string(), value.to_string())
}

/// The parameters as the harness takes them.
fn borrowed(params: &[(String, String)]) -> Vec<(&str, &str)> {
    params
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect()
}

/// One operation that takes a managed policy's ARN.
struct Member {
    /// The operation name on the wire.
    action: &'static str,
    /// The member the ARN arrives in.
    arn_member: &'static str,
    /// Every parameter besides that member.
    others: Vec<(String, String)>,
    /// Whether the operation is one of those that must decide the policy's ATTACHABILITY —
    /// the ones modelling `PolicyNotAttachableException`, which read the value themselves and
    /// NAME it in the refusal. Every other one hands a value it cannot read as an ARN to
    /// IAM's generic parser, whose sentence quotes nothing of it.
    names_the_value: bool,
    /// Whether an ARN that READS and names another service or another resource type is
    /// answered with this operation's OWN modelled client-input error rather than with the
    /// service-common validation fault. Every operation taking such a member does, but the
    /// attachability family — the ones modelling `PolicyNotAttachableException`, which read
    /// the value before anything else can be said about it and answer both readings as the
    /// fault.
    modelled_code_for_a_read_arn: bool,
}

impl Member {
    fn new(action: &'static str, others: Vec<(String, String)>, names_the_value: bool) -> Self {
        Self {
            action,
            arn_member: "PolicyArn",
            others,
            names_the_value,
            // In the `PolicyArn` family the operations that NAME the value are exactly the
            // attachability ones, which answer every reading as the fault.
            modelled_code_for_a_read_arn: !names_the_value,
        }
    }

    /// A member taking the boundary rather than a `PolicyArn`.
    ///
    /// The boundary members name the value whichever reading rejected it, and answer an ARN
    /// that reads and names another resource with the operation's own modelled error — the
    /// code the recorded refusal of such a boundary carries.
    fn boundary(action: &'static str, others: Vec<(String, String)>) -> Self {
        Self {
            action,
            arn_member: "PermissionsBoundary",
            others,
            names_the_value: true,
            modelled_code_for_a_read_arn: true,
        }
    }

    /// The sentence this operation refuses `value` with, which goes by what the operation has
    /// to decide about the ARN and by whether the value reads as an ARN at all.
    fn message(&self, value: &str, is_arn: bool) -> String {
        if self.names_the_value || is_arn {
            arn_not_valid(value)
        } else {
            UNPARSEABLE_ARN.to_string()
        }
    }

    /// The error CODE this operation refuses `value` under: the attachability family answers
    /// every reading of the member with the service-common validation fault, while every
    /// other operation — the boundary members included — answers an ARN that READS and names
    /// another resource with its own modelled client-input error.
    fn code(&self, is_arn: bool) -> &'static str {
        if is_arn && self.modelled_code_for_a_read_arn {
            MODELLED_INPUT_CODE
        } else {
            FORM_REFUSAL_CODE
        }
    }
}

/// Every operation of this service that takes a managed policy's ARN.
///
/// SOURCE: the operations whose input carries `PolicyArn` or `PermissionsBoundary`
/// (`smithy_query(query="digest")` over this service's model), which is why the reads, the
/// version calls, the tag calls, the attach and detach of each identity kind, the two
/// boundary puts and the two creates that carry a boundary are all rows: the rule is about
/// the MEMBER, so every operation taking one is a case.
fn members() -> Vec<Member> {
    vec![
        Member::new("GetPolicy", Vec::new(), false),
        Member::new("GetPolicyVersion", vec![param("VersionId", "v1")], false),
        Member::new("ListPolicyVersions", Vec::new(), false),
        Member::new("ListPolicyTags", Vec::new(), false),
        Member::new("ListEntitiesForPolicy", Vec::new(), false),
        Member::new(
            "CreatePolicyVersion",
            vec![param("PolicyDocument", DOCUMENT)],
            false,
        ),
        Member::new(
            "SetDefaultPolicyVersion",
            vec![param("VersionId", "v1")],
            false,
        ),
        Member::new("DeletePolicyVersion", vec![param("VersionId", "v1")], false),
        Member::new("DeletePolicy", Vec::new(), false),
        Member::new(
            "TagPolicy",
            vec![
                param("Tags.member.1.Key", "team"),
                param("Tags.member.1.Value", "storage"),
            ],
            false,
        ),
        Member::new("UntagPolicy", vec![param("TagKeys.member.1", "team")], false),
        Member::new("AttachUserPolicy", vec![param("UserName", USER)], true),
        Member::new("AttachGroupPolicy", vec![param("GroupName", GROUP)], true),
        Member::new("AttachRolePolicy", vec![param("RoleName", ROLE)], true),
        Member::new("DetachUserPolicy", vec![param("UserName", USER)], false),
        Member::new("DetachGroupPolicy", vec![param("GroupName", GROUP)], false),
        Member::new("DetachRolePolicy", vec![param("RoleName", ROLE)], false),
        Member::boundary(
            "PutUserPermissionsBoundary",
            vec![param("UserName", USER)],
        ),
        Member::boundary(
            "PutRolePermissionsBoundary",
            vec![param("RoleName", ROLE)],
        ),
        Member::boundary("CreateUser", vec![param("UserName", "BoundedUser")]),
        Member::boundary(
            "CreateRole",
            vec![
                param("RoleName", "BoundedRole"),
                param("AssumeRolePolicyDocument", TRUST_POLICY),
            ],
        ),
    ]
}

/// The identities every row addresses, held by the account so the refusal is about the ARN
/// rather than about a missing identity.
const USER: &str = "ArnFormUser";
const GROUP: &str = "ArnFormGroup";
const ROLE: &str = "ArnFormRole";

/// One value that cannot be read as a managed policy's ARN: how it misses the form, the value
/// itself, and whether it is an ARN at all (which decides the SENTENCE, never the code).
struct Malformed {
    how: String,
    value: String,
    is_arn: bool,
}

/// The rows: every way a value can miss the form of a managed policy's ARN, each at least 20
/// characters so `arnType`'s own length constraint (20..2048) is satisfied and the handler is
/// what refuses it.
fn malformed_values() -> Vec<Malformed> {
    let account = account_id();
    let rows: Vec<(&str, String, bool)> = vec![
        ("no `arn:` frame at all", "this-is-not-an-arn-at-all".to_string(), false),
        (
            "the service and resource with no frame",
            "iam::aws:policy/AmazonS3ReadOnlyAccess".to_string(),
            false,
        ),
        (
            "another service's ARN",
            "arn:aws:s3:::a-bucket-named-here".to_string(),
            true,
        ),
        (
            "an IAM ARN naming a role rather than a policy",
            format!("arn:aws:iam::{account}:role/not-a-policy-at-all"),
            true,
        ),
        (
            "an IAM ARN naming a user rather than a policy",
            format!("arn:aws:iam::{account}:user/not-a-policy-at-all"),
            true,
        ),
        (
            "a managed-policy ARN carrying a region, which IAM's never do",
            "arn:aws:iam:us-east-1:aws:policy/AdministratorAccess".to_string(),
            true,
        ),
        (
            "a managed-policy ARN with an empty partition",
            format!("arn::iam::{account}:policy/PartitionIsEmpty"),
            true,
        ),
        (
            "a managed-policy ARN with an empty account",
            "arn:aws:iam:::policy/AccountIsEmptyHere".to_string(),
            true,
        ),
        (
            "a managed-policy ARN with an empty path segment",
            "arn:aws:iam::aws:policy//EmptySegmentHere".to_string(),
            true,
        ),
        (
            "a policy resource with no name after its path",
            format!("arn:aws:iam::{account}:policy/service-role/"),
            true,
        ),
    ];
    rows.into_iter()
        .map(|(how, value, is_arn)| Malformed {
            how: how.to_string(),
            value,
            is_arn,
        })
        .collect()
}

/// The fixtures every row addresses: the three identities and one held managed policy, whose
/// ARN the control assertions use.
async fn fixtures(router: &MultiServiceRouter) -> String {
    let (status, body) = call(router, "CreateUser", &[("UserName", USER)]).await;
    assert_eq!(status, 200, "CreateUser must succeed, got {status}: {body}");
    let (status, body) = call(router, "CreateGroup", &[("GroupName", GROUP)]).await;
    assert_eq!(status, 200, "CreateGroup must succeed, got {status}: {body}");
    let (status, body) = call(
        router,
        "CreateRole",
        &[
            ("RoleName", ROLE),
            ("AssumeRolePolicyDocument", TRUST_POLICY),
        ],
    )
    .await;
    assert_eq!(status, 200, "CreateRole must succeed, got {status}: {body}");
    let (status, body) = call(
        router,
        "CreatePolicy",
        &[("PolicyName", "ArnFormPolicy"), ("PolicyDocument", DOCUMENT)],
    )
    .await;
    assert_eq!(
        status, 200,
        "CreatePolicy must succeed, got {status}: {body}"
    );
    element(&body, "Arn")
}

/// RULE: a value supplied for a member that must name a managed policy and that cannot be
/// read as a managed policy's ARN is refused HTTP 400, under the class of the reading that
/// rejected it — the query protocol's service-common `ValidationError` for a value IAM's ARN
/// parser cannot read at all, and the operation's own modelled `InvalidInput` for an ARN that
/// reads and names another service or resource type — for every operation taking such a
/// member and every way the value misses the form. The operations deciding ATTACHABILITY read
/// the value first and answer both readings with the validation fault. The SENTENCE still
/// goes by the operation and the reading: those same operations and the boundary members name
/// the value, and every other one states IAM's generic parse failure for a value that is no
/// ARN at all.
#[tokio::test]
async fn a_value_that_is_no_managed_policy_arn_is_refused_as_a_validation_fault() {
    let router = router();
    let held = fixtures(&router).await;

    for member in members() {
        for malformed in malformed_values() {
            let mut params = vec![param(member.arn_member, &malformed.value)];
            params.extend(member.others.iter().cloned());
            let (status, body) = call(&router, member.action, &borrowed(&params)).await;
            let case = format!("{} with {} ({:?})", member.action, malformed.how, malformed.value);
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status}: {body}"
            );
            let code = error_code(&body);
            let expected_code = member.code(malformed.is_arn);
            assert_eq!(
                code, expected_code,
                "case {case:?}: expected {expected_code}, got {code:?}: {body}"
            );
            let expected = member.message(&malformed.value, malformed.is_arn);
            let message = element(&body, "Message");
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    // Every call above was refused before anything was read or written: the held policy is
    // still there, still carries its first version as the operative one, and no identity
    // carries an attachment or a boundary.
    let (status, body) = call(&router, "GetPolicy", &[("PolicyArn", held.as_str())]).await;
    assert_eq!(
        status, 200,
        "the held policy must survive every refused call, got {status}: {body}"
    );
    assert_eq!(
        element(&body, "DefaultVersionId"),
        "v1",
        "a refused call must move no version, got {body}"
    );
    for (action, parameter, name) in [
        ("ListAttachedUserPolicies", "UserName", USER),
        ("ListAttachedGroupPolicies", "GroupName", GROUP),
        ("ListAttachedRolePolicies", "RoleName", ROLE),
    ] {
        let (status, body) = call(&router, action, &[(parameter, name)]).await;
        assert_eq!(
            status, 200,
            "case {action}: the listing must answer 200, got {status}: {body}"
        );
        assert!(
            elements(&body, "PolicyArn").is_empty(),
            "case {action}: a refused attach must leave the identity carrying nothing, got {body}"
        );
    }
    for (action, parameter, name) in [
        ("GetUser", "UserName", USER),
        ("GetRole", "RoleName", ROLE),
    ] {
        let (status, body) = call(&router, action, &[(parameter, name)]).await;
        assert_eq!(
            status, 200,
            "case {action}: the read must answer 200, got {status}: {body}"
        );
        assert!(
            elements(&body, "PermissionsBoundaryArn").is_empty(),
            "case {action}: a refused put must leave the identity unbounded, got {body}"
        );
    }

    // And the identity the two creates would have minted was never created, because the
    // boundary they carried bounds nothing.
    for (action, parameter, name) in [
        ("GetUser", "UserName", "BoundedUser"),
        ("GetRole", "RoleName", "BoundedRole"),
    ] {
        let (status, body) = call(&router, action, &[(parameter, name)]).await;
        assert_eq!(
            status, 404,
            "case {action}: a refused create must leave {name} absent, got {status}: {body}"
        );
    }
}

/// RULE, over the identifier the ARN carries: a managed-policy ARN states a path and a
/// friendly name, each inside the length IAM publishes for one, so a value past either is an
/// ARN IAM's parser cannot read — the FIRST of the readings, shared by every member of the
/// family, and refused with the same code and IAM's generic parse sentence, which quotes
/// nothing of the value.
#[tokio::test]
async fn an_identifier_past_its_published_length_is_unreadable_for_every_member() {
    let router = router();
    let held = fixtures(&router).await;

    // SOURCE for the length: `PolicyName` is `policyNameType`, len 1..128
    // (`smithy_query(query="shape", shape="policyNameType")`), and the ARN's last segment is
    // that name — so a name one character past it names no policy that could exist.
    const MAX_POLICY_NAME_CHARACTERS: usize = 128;
    let over_long = format!(
        "arn:aws:iam::{}:policy/{}",
        account_id(),
        "n".repeat(MAX_POLICY_NAME_CHARACTERS + 1)
    );

    for member in members() {
        let mut params = vec![param(member.arn_member, &over_long)];
        params.extend(member.others.iter().cloned());
        let (status, body) = call(&router, member.action, &borrowed(&params)).await;
        let case = format!("{} with an over-long policy name", member.action);
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status}: {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, FORM_REFUSAL_CODE,
            "case {case:?}: expected {FORM_REFUSAL_CODE}, got {code:?}: {body}"
        );
        let message = element(&body, "Message");
        assert_eq!(
            message, UNPARSEABLE_ARN,
            "case {case:?}: expected {UNPARSEABLE_ARN:?}, got {message:?}"
        );
    }

    // The name AT the published maximum is readable, so it reaches the resolution and is
    // answered about the POLICY rather than about the ARN: the account holds none under it.
    let at_the_maximum = format!(
        "arn:aws:iam::{}:policy/{}",
        account_id(),
        "n".repeat(MAX_POLICY_NAME_CHARACTERS)
    );
    let (status, body) = call(&router, "GetPolicy", &[("PolicyArn", &at_the_maximum)]).await;
    assert_eq!(
        status, 404,
        "a name at the published maximum must be read and resolved, got {status}: {body}"
    );
    assert_eq!(
        error_code(&body),
        "NoSuchEntity",
        "a name at the published maximum must answer about the policy, got {body}"
    );
    let (status, body) = call(&router, "GetPolicy", &[("PolicyArn", held.as_str())]).await;
    assert_eq!(
        status, 200,
        "the held policy must survive every refused call, got {status}: {body}"
    );
}

/// RULE, over the one place a managed policy's ARN arrives in a TEMPLATE rather than in the
/// request: `AcquireRole` reads the policies its role template attaches through the same
/// decision, so a template carrying a value that is no managed policy's ARN is refused 400
/// `ValidationError` naming that value — this operation decides the policies' attachability —
/// and no role is created.
#[tokio::test]
async fn a_template_attaching_a_value_that_is_no_policy_arn_is_refused_the_same_way() {
    for malformed in malformed_values() {
        let (router, engine) = router_with_engine();
        let mut version = template(DEFAULT_MINOR_VERSION);
        version.managed_policy_arns = Some(vec![malformed.value.clone()]);
        seed(&engine, TEMPLATE_ARN, &version);
        // The account's own roles before the call: the store opens with the service-linked
        // roles AWS holds in every account, so what a refused acquisition must leave is the
        // set it found rather than an empty one.
        let before = held_roles(&engine);
        let (status, body) = acquire(&router, None, TEMPLATE_ARN, None, &[("Team", &["Alpha"])])
            .await;
        let case = format!("AcquireRole with {} ({:?})", malformed.how, malformed.value);
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status}: {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, FORM_REFUSAL_CODE,
            "case {case:?}: expected {FORM_REFUSAL_CODE}, got {code:?}: {body}"
        );
        assert_ne!(
            code, MODELLED_INPUT_CODE,
            "case {case:?}: a wrong ARN form is not the operation's modelled client-input \
             error, got {code:?}: {body}"
        );
        let expected = arn_not_valid(&malformed.value);
        let message = element(&body, "Message");
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        let held = held_roles(&engine);
        assert_eq!(
            held, before,
            "case {case:?}: a refused acquisition must create no role, got {held:?}"
        );
    }
}

/// RULE, bounded on the other side: it is the value's FORM that is refused above, so the ARN
/// of a policy the account HOLDS is served by the same members — the refusals are not a
/// blanket rejection of the member.
#[tokio::test]
async fn the_held_policys_own_arn_is_served_by_the_members_that_refuse_a_wrong_form() {
    let router = router();
    let held = fixtures(&router).await;

    for (action, parameter, name) in [
        ("AttachUserPolicy", "UserName", USER),
        ("AttachGroupPolicy", "GroupName", GROUP),
        ("AttachRolePolicy", "RoleName", ROLE),
    ] {
        let (status, body) = call(
            &router,
            action,
            &[(parameter, name), ("PolicyArn", held.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {action}: the held policy's own ARN must be attached, got {status}: {body}"
        );
    }
    for (action, parameter, name) in [
        ("PutUserPermissionsBoundary", "UserName", USER),
        ("PutRolePermissionsBoundary", "RoleName", ROLE),
    ] {
        let (status, body) = call(
            &router,
            action,
            &[(parameter, name), ("PermissionsBoundary", held.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {action}: the held policy's own ARN must bound the identity, got {status}: \
             {body}"
        );
    }
    let (status, body) = call(&router, "ListPolicyTags", &[("PolicyArn", held.as_str())]).await;
    assert_eq!(
        status, 200,
        "the held policy's tags must be reported, got {status}: {body}"
    );
}
