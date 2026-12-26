// SPDX-License-Identifier: CC0-1.0

//! A session policy the mint of a role session passed SCOPES what that credential may do,
//! whether it was passed inline or named by the ARN of a managed policy.
//!
//! RULE: the permissions in force on a temporary credential are the intersection of the
//! identity's own policies and the session policies the mint passed, and a session policy grants
//! nothing of its own — so the service deciding a request signed with that credential refuses an
//! action the identity allows and the session policies do not, at HTTP 403 `AccessDenied`, and
//! refuses one only the session policies allow as if they had allowed nothing. An explicit `Deny`
//! in a session policy refuses whatever any grant says. A managed session policy named by ARN
//! stands for its DEFAULT version as it reads at the instant of the request, so it narrows
//! exactly as an inline document does.
//!
//! Two services have to agree for that to hold — this service mints the session and records the
//! scope it was minted with, the identity service holds the managed policies the ARNs name and is
//! the gate that decides a call against them — so both are mounted on the one shared engine, as
//! the router mounts them. This crate carries both, which is why the suite lives here rather than
//! in the router's own test target, where it would cost the binary that links every service crate
//! a copy of itself.
//!
//! The rows span what the rule generalises over: the FORM the scope was passed in (a managed ARN
//! alone, an inline document alone, several managed ARNs together, a managed ARN beside an inline
//! document, no scope at all), the EFFECT its statements state (an `Allow` naming one action, an
//! `Allow` naming a wildcard over a namespace, an explicit `Deny`), and WHICH of three operations
//! of the deciding service the call asks for. Beside the table: a scope cannot grant past the
//! identity's policies, a managed scope is re-read when its default version moves, a managed ARN
//! whose document this emulator does not hold scopes nothing, and `PackedPolicySize` grows with
//! every managed ARN packed in.
//!
//! What a refusal says BEYOND its sentence is asserted too, exactly: a decision the SCOPE withheld
//! closes with the identity service's pointer at the authorization detail of that decision, naming
//! one id minted for that request twice, while a decision the identity's OWN documents withheld
//! states its sentence alone — so a trailer that appeared where none belongs, or went missing
//! where one does, fails here. The wording of that clause is the identity service's own rule and
//! is tabled in that crate.

use smithy_server_runtime::MultiServiceRouter;

use super::sts_sessions::{
    authorization_id, call, denial_sentence_alone, element, emulator_account, emulator_with_iam,
    iam_fixture, member, query, AUTHORIZATION_DETAILS_API, AUTHORIZATION_DETAILS_CONSOLE,
    IAM_API_VERSION, IAM_SIGNING_NAME, LONG_TERM_KEY,
};

/// The `RoleSessionName` every assume here asks for — the last segment of the assumed-role ARN a
/// refusal names.
const SESSION: &str = "scoped";

/// A trust policy granting the account root permission to assume a role, which every principal
/// of this account is covered by.
fn trust_policy() -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
         \"Principal\":{{\"AWS\":\"arn:aws:iam::{}:root\"}},\"Action\":\"sts:AssumeRole\"}}]}}",
        emulator_account()
    )
}

/// One policy document stating `effect` over `action` and every resource.
fn statement(effect: &str, action: &str) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"{effect}\",\
         \"Action\":\"{action}\",\"Resource\":\"*\"}}]}}"
    )
}

/// One IAM awsQuery call, presenting `access_key_id`.
async fn iam(
    router: &MultiServiceRouter,
    access_key_id: &str,
    action: &str,
    params: &[(&str, String)],
) -> (u16, String) {
    query(
        router,
        access_key_id,
        IAM_SIGNING_NAME,
        IAM_API_VERSION,
        action,
        params,
    )
    .await
}

/// Create a role the account root may assume, as the account's own credential.
async fn create_role(router: &MultiServiceRouter, role_name: &str) {
    iam_fixture(
        router,
        LONG_TERM_KEY,
        role_name,
        "CreateRole",
        &[
            ("RoleName", role_name.to_string()),
            ("AssumeRolePolicyDocument", trust_policy()),
        ],
    )
    .await;
}

/// Embed one inline policy in a role.
async fn put_role_policy(router: &MultiServiceRouter, role_name: &str, document: &str) {
    iam_fixture(
        router,
        LONG_TERM_KEY,
        role_name,
        "PutRolePolicy",
        &[
            ("RoleName", role_name.to_string()),
            ("PolicyName", "role-grant".to_string()),
            ("PolicyDocument", document.to_string()),
        ],
    )
    .await;
}

/// Create a managed policy holding `document` and answer its ARN. It is created only and attached
/// to nothing: a managed SESSION policy is named by ARN at mint time, which is a different thing
/// from attaching it to the role.
async fn create_policy(
    router: &MultiServiceRouter,
    policy_name: &str,
    document: &str,
) -> String {
    let body = iam_fixture(
        router,
        LONG_TERM_KEY,
        policy_name,
        "CreatePolicy",
        &[
            ("PolicyName", policy_name.to_string()),
            ("PolicyDocument", document.to_string()),
        ],
    )
    .await;
    member(policy_name, &body, "Arn")
}

/// What one `AssumeRole` reported: the access key id of the session it minted, and the
/// `PackedPolicySize` it measured the request's session state at.
struct Minted {
    access_key_id: String,
    packed_policy_size: i32,
}

/// Assume `role_name`, passing `inline` as the inline session policy and `managed` as the managed
/// session policy ARNs.
async fn assume_role(
    router: &MultiServiceRouter,
    case: &str,
    role_name: &str,
    inline: Option<&str>,
    managed: &[String],
) -> Minted {
    let mut params = vec![
        (
            "RoleArn",
            format!("arn:aws:iam::{}:role/{role_name}", emulator_account()),
        ),
        ("RoleSessionName", SESSION.to_string()),
    ];
    if let Some(policy) = inline {
        params.push(("Policy", policy.to_string()));
    }
    // `PolicyArns.member.<n>.arn` is the wire name of each managed session policy ARN.
    let named: Vec<(String, String)> = managed
        .iter()
        .enumerate()
        .map(|(index, arn)| (format!("PolicyArns.member.{}.arn", index + 1), arn.clone()))
        .collect();
    let mut wire: Vec<(&str, String)> = params;
    for (name, value) in &named {
        wire.push((name.as_str(), value.clone()));
    }
    let (status, body) = call(router, LONG_TERM_KEY, "AssumeRole", &wire).await;
    assert_eq!(
        status, 200,
        "case {case:?}: AssumeRole expected 200, got {status}: {body}"
    );
    Minted {
        access_key_id: member(case, &body, "AccessKeyId"),
        packed_policy_size: member(case, &body, "PackedPolicySize")
            .parse()
            .unwrap_or_else(|why| {
                panic!("case {case:?}: PackedPolicySize is not an integer: {why}")
            }),
    }
}

/// The session ARN an assume reports for `role_name`, which is what a refusal names as the
/// principal.
fn session_arn(role_name: &str) -> String {
    format!(
        "arn:aws:sts::{}:assumed-role/{role_name}/{SESSION}",
        emulator_account()
    )
}

/// The refusal the identity service words for a decision taken on the session of `role_name`.
fn not_authorized(role_name: &str, action: &str, resource: &str, reason: &str) -> String {
    format!(
        "User: {} is not authorized to perform: {action} on resource: {resource} {reason}",
        session_arn(role_name)
    )
}

/// One listing of the deciding service, as a row addresses it: the form action, the `iam:` action
/// name a policy statement names it by, and the resource ARN the decision is made against.
struct Listing {
    action: &'static str,
    iam_action: &'static str,
    resource: String,
}

/// The path prefix every listing asks for, which is what makes the resource of the decision one
/// collection rather than every entity of its type.
const PATH_PREFIX: &str = "/probe/";

/// The three listings the rows ask for — three different operations of the deciding service, each
/// addressing the collection of ONE entity type under the path prefix it lists.
fn listings() -> Vec<Listing> {
    let account = emulator_account();
    vec![
        Listing {
            action: "ListUsers",
            iam_action: "iam:ListUsers",
            resource: format!("arn:aws:iam::{account}:user{PATH_PREFIX}"),
        },
        Listing {
            action: "ListGroups",
            iam_action: "iam:ListGroups",
            resource: format!("arn:aws:iam::{account}:group{PATH_PREFIX}"),
        },
        Listing {
            action: "ListRoles",
            iam_action: "iam:ListRoles",
            resource: format!("arn:aws:iam::{account}:role{PATH_PREFIX}"),
        },
    ]
}

/// Call one listing as `access_key_id`.
async fn list(
    router: &MultiServiceRouter,
    access_key_id: &str,
    listing: &Listing,
) -> (u16, String) {
    iam(
        router,
        access_key_id,
        listing.action,
        &[("PathPrefix", PATH_PREFIX.to_string())],
    )
    .await
}

/// Assert that `message` is `sentence` CLOSED BY the pointer at the authorization detail of the
/// decision: the console address of the record and the API to read it from, naming the id it was
/// filed under twice. The id is minted per refused request, so it is read back out of the message
/// the way a client reads it rather than predicted.
fn assert_points_at_its_detail(case: &str, message: &str, sentence: &str) {
    let id = authorization_id(message).unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected the refusal to close with the pointer at its authorization \
             detail, got {message:?}"
        )
    });
    assert_eq!(
        message,
        format!("{sentence}{AUTHORIZATION_DETAILS_CONSOLE}{id}{AUTHORIZATION_DETAILS_API}{id}"),
        "case {case:?}: expected the sentence closed by the pointer at its detail, got {message:?}"
    );
}

/// Assert that `message` is `sentence` and nothing after it — a pointer that reappeared is
/// compared against the sentence plus a sentinel naming the id it handed out, so the assertion
/// fails and says what was extra ([`denial_sentence_alone`]).
fn assert_states_the_sentence_alone(case: &str, message: &str, sentence: &str) {
    assert_eq!(
        message,
        denial_sentence_alone(sentence, message),
        "case {case:?}: expected the refusal to state its sentence alone, got {message:?}"
    );
}

/// What a row expects of one listing under its scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expect {
    /// The scope allows the call, so it is served.
    Served,
    /// Nothing in the scope allows the call, so the grant the identity holds is withheld.
    NotAllowed,
    /// A statement of the scope explicitly denies the call.
    Denied,
}

/// One row: a form the scope can be passed in, and what each listing then answers.
struct Row {
    case: &'static str,
    /// The inline session policy document the mint passes, if any.
    inline: Option<String>,
    /// The documents of the managed policies the mint names by ARN, in order.
    managed: Vec<String>,
    /// What each listing of [`listings`] answers under that scope, in the same order.
    expected: [Expect; 3],
}

/// The rows: every form a session scope can take, over the three operations.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a managed session policy alone, allowing one action",
            inline: None,
            managed: vec![statement("Allow", "iam:ListUsers")],
            expected: [Expect::Served, Expect::NotAllowed, Expect::NotAllowed],
        },
        Row {
            case: "an inline session policy alone, allowing one action",
            inline: Some(statement("Allow", "iam:ListGroups")),
            managed: Vec::new(),
            expected: [Expect::NotAllowed, Expect::Served, Expect::NotAllowed],
        },
        Row {
            case: "two managed session policies, each allowing one action",
            inline: None,
            managed: vec![
                statement("Allow", "iam:ListUsers"),
                statement("Allow", "iam:ListRoles"),
            ],
            expected: [Expect::Served, Expect::NotAllowed, Expect::Served],
        },
        Row {
            case: "a managed session policy beside an inline one",
            inline: Some(statement("Allow", "iam:ListGroups")),
            managed: vec![statement("Allow", "iam:ListUsers")],
            expected: [Expect::Served, Expect::Served, Expect::NotAllowed],
        },
        Row {
            case: "a managed session policy whose Allow is a wildcard over the namespace",
            inline: None,
            managed: vec![statement("Allow", "iam:List*")],
            expected: [Expect::Served, Expect::Served, Expect::Served],
        },
        Row {
            case: "a managed session policy allowing everything but denying one action",
            inline: None,
            managed: vec![statement("Allow", "*"), statement("Deny", "iam:ListRoles")],
            expected: [Expect::Served, Expect::Served, Expect::Denied],
        },
        Row {
            case: "an inline session policy denying one action beside a managed Allow",
            inline: Some(statement("Deny", "iam:ListUsers")),
            managed: vec![statement("Allow", "*")],
            expected: [Expect::Denied, Expect::Served, Expect::Served],
        },
        Row {
            case: "no session policy at all",
            inline: None,
            managed: Vec::new(),
            expected: [Expect::Served, Expect::Served, Expect::Served],
        },
    ]
}

/// RULE: a request signed with a role session's credential is decided against the intersection of
/// the role's identity-based policies and the session policies the mint passed — whichever form
/// they were passed in — so an action the role allows and the scope omits is refused
/// `AccessDenied`/403 naming the session policies as the document that withheld the grant, an
/// action a session policy explicitly denies is refused naming that deny, and an action both
/// allow is served.
#[tokio::test]
async fn a_session_policy_narrows_the_session_whichever_form_it_was_passed_in() {
    for (index, row) in rows().iter().enumerate() {
        let (router, _engine) = emulator_with_iam();
        let role_name = format!("ScopedRole{index}");
        create_role(&router, &role_name).await;
        // The ROLE allows all three listings, so every refusal below comes from the scope the
        // credential was minted with and from nothing else.
        put_role_policy(&router, &role_name, &statement("Allow", "iam:List*")).await;

        let mut managed_arns = Vec::new();
        for (position, document) in row.managed.iter().enumerate() {
            managed_arns
                .push(create_policy(&router, &format!("ScopePolicy{index}x{position}"), document).await);
        }
        let minted = assume_role(
            &router,
            row.case,
            &role_name,
            row.inline.as_deref(),
            &managed_arns,
        )
        .await;

        for (listing, expected) in listings().iter().zip(row.expected) {
            let case = format!("{} asking for {}", row.case, listing.action);
            let (status, body) = list(&router, &minted.access_key_id, listing).await;
            match expected {
                Expect::Served => assert_eq!(
                    status, 200,
                    "case {case:?}: the scope allows this action, so it must be served, got \
                     {status}: {body}"
                ),
                Expect::NotAllowed | Expect::Denied => {
                    assert_eq!(
                        status, 403,
                        "case {case:?}: expected HTTP 403, got {status}: {body}"
                    );
                    assert_eq!(
                        element(&body, "Code").as_deref(),
                        Some("AccessDenied"),
                        "case {case:?}: expected AccessDenied, got {body}"
                    );
                    let reason = if expected == Expect::Denied {
                        "with an explicit deny in a session policy".to_string()
                    } else {
                        format!(
                            "because no session policy allows the {} action",
                            listing.iam_action
                        )
                    };
                    assert_points_at_its_detail(
                        &case,
                        &member(&case, &body, "Message"),
                        &not_authorized(&role_name, listing.iam_action, &listing.resource, &reason),
                    );
                }
            }
        }
    }
}

/// RULE: "you cannot use session policies to grant more permissions than those allowed by the
/// identity-based policy of the role that is being assumed" — a scope that allows an action the
/// role's own policies do not is refused as if the scope had allowed nothing, and the refusal
/// names the identity-based policies as the document that withheld the grant.
#[tokio::test]
async fn a_session_policy_cannot_grant_past_the_roles_own_policies() {
    for (index, case) in ["a managed session policy", "an inline session policy"]
        .iter()
        .enumerate()
    {
        let (router, _engine) = emulator_with_iam();
        let role_name = format!("NarrowRole{index}");
        create_role(&router, &role_name).await;
        // The role allows exactly ONE of the three listings.
        put_role_policy(&router, &role_name, &statement("Allow", "iam:ListUsers")).await;

        // The scope allows every action, which is more than the role does.
        let broad = statement("Allow", "*");
        let (inline, managed) = if index == 0 {
            (
                None,
                vec![create_policy(&router, &format!("BroadScope{index}"), &broad).await],
            )
        } else {
            (Some(broad.clone()), Vec::new())
        };
        let minted = assume_role(&router, case, &role_name, inline.as_deref(), &managed).await;

        for listing in &listings() {
            let case = format!("{case} asking for {}", listing.action);
            let (status, body) = list(&router, &minted.access_key_id, listing).await;
            if listing.iam_action == "iam:ListUsers" {
                assert_eq!(
                    status, 200,
                    "case {case:?}: the action both the role and the scope allow must be served, \
                     got {status}: {body}"
                );
                continue;
            }
            assert_eq!(
                status, 403,
                "case {case:?}: a scope cannot grant past the role, got {status}: {body}"
            );
            // The scope allows the action WITHOUT spelling it (it allows every one), so the grant
            // the decision read is not about this action and the identity's own documents
            // withheld it.
            assert_states_the_sentence_alone(
                &case,
                &member(&case, &body, "Message"),
                &not_authorized(
                    &role_name,
                    listing.iam_action,
                    &listing.resource,
                    &format!(
                        "because no identity-based policy allows the {} action",
                        listing.iam_action
                    ),
                ),
            );
        }
    }
}

/// RULE: a managed session policy stands for the version that is IN FORCE — "the one that is in
/// effect for the IAM users, groups, and roles to which the policy is attached" — read at the
/// instant of the request, so moving the policy's default version changes what the same unchanged
/// session may do.
#[tokio::test]
async fn a_managed_session_policy_is_read_at_the_instant_of_the_request() {
    let (router, _engine) = emulator_with_iam();
    let role_name = "RereadRole";
    create_role(&router, role_name).await;
    put_role_policy(&router, role_name, &statement("Allow", "iam:List*")).await;
    let policy_arn =
        create_policy(&router, "MovingScope", &statement("Allow", "iam:ListUsers")).await;
    let minted = assume_role(
        &router,
        "a managed scope whose default version moves",
        role_name,
        None,
        ::std::slice::from_ref(&policy_arn),
    )
    .await;

    let held = listings();
    let (users, groups) = (&held[0], &held[1]);
    for (case, listing, expected) in [
        ("the first version allows ListUsers", users, 200),
        ("the first version omits ListGroups", groups, 403),
    ] {
        let (status, body) = list(&router, &minted.access_key_id, listing).await;
        assert_eq!(
            status, expected,
            "case {case:?}: expected HTTP {expected}, got {status}: {body}"
        );
    }

    // A SECOND version of the same policy, made the default: what the scope says changes for the
    // session already minted, because the ARN is what the mint recorded.
    iam_fixture(
        &router,
        LONG_TERM_KEY,
        "the moved default version",
        "CreatePolicyVersion",
        &[
            ("PolicyArn", policy_arn.clone()),
            ("SetAsDefault", "true".to_string()),
            ("PolicyDocument", statement("Allow", "iam:ListGroups")),
        ],
    )
    .await;

    for (case, listing, expected) in [
        ("the new default version omits ListUsers", users, 403),
        ("the new default version allows ListGroups", groups, 200),
    ] {
        let (status, body) = list(&router, &minted.access_key_id, listing).await;
        assert_eq!(
            status, expected,
            "case {case:?}: expected HTTP {expected}, got {status}: {body}"
        );
    }
}

/// RULE: a managed session policy whose document this emulator does not hold — an entry of AWS's
/// own catalog, owned by AWS rather than by the account — is a scope that cannot be read, and
/// refusing on evidence that does not exist would deny access AWS permits, so such a credential is
/// scoped by nothing.
#[tokio::test]
async fn a_managed_session_policy_whose_document_is_not_held_scopes_nothing() {
    let (router, _engine) = emulator_with_iam();
    let role_name = "UnreadableScopeRole";
    create_role(&router, role_name).await;
    put_role_policy(&router, role_name, &statement("Allow", "iam:List*")).await;
    // An AWS-managed policy ARN: the account holds no document for it.
    let minted = assume_role(
        &router,
        "an AWS-managed session policy",
        role_name,
        None,
        &["arn:aws:iam::aws:policy/ReadOnlyAccess".to_string()],
    )
    .await;

    for listing in &listings() {
        let (status, body) = list(&router, &minted.access_key_id, listing).await;
        assert_eq!(
            status, 200,
            "case {:?}: a scope this emulator cannot read must not withhold a grant, got \
             {status}: {body}",
            listing.action
        );
    }
}

/// RULE: `PackedPolicySize` "indicates by percentage how close the policies and tags for your
/// request are to the upper size limit", and the managed policy ARNs are among the things packed
/// into that form — so a mint carrying managed session policy ARNs reports a strictly larger
/// percentage than the same mint carrying none, and each further ARN strictly larger again. A
/// mint carrying none still reports a percentage inside the 1..100 band, because the packed
/// session state always carries the token's own header.
#[tokio::test]
async fn packed_policy_size_grows_with_every_managed_session_policy_packed_in() {
    let (router, _engine) = emulator_with_iam();
    let role_name = "PackedRole";
    create_role(&router, role_name).await;
    put_role_policy(&router, role_name, &statement("Allow", "iam:List*")).await;

    let mut arns = Vec::new();
    for position in 0..3 {
        arns.push(
            create_policy(
                &router,
                &format!("PackedScope{position}"),
                &statement("Allow", "iam:List*"),
            )
            .await,
        );
    }

    let mut previous: Option<i32> = None;
    for count in 0..=arns.len() {
        let case = format!("{count} managed session policy ARNs");
        let minted = assume_role(&router, &case, role_name, None, &arns[..count]).await;
        let packed = minted.packed_policy_size;
        assert!(
            (1..=100).contains(&packed),
            "case {case:?}: PackedPolicySize must be a percentage of the budget, got {packed}"
        );
        if let Some(before) = previous {
            assert!(
                packed > before,
                "case {case:?}: expected a packed size strictly greater than {before}, got {packed}"
            );
        }
        previous = Some(packed);
    }
}
