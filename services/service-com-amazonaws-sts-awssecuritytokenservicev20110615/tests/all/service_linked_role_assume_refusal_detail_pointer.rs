// SPDX-License-Identifier: CC0-1.0

//! Where the `AccessDenied` message of an `AssumeRole` refused on a role the identity service
//! LINKED TO A SERVICE ends: at the pointer to the authorization detail of the decision that
//! refused it.
//!
//! RULE: an assume refused by a trust document the ACCOUNT CANNOT WRITE — the document of a role
//! the identity service linked to a service, filed under the path it reserves for such roles,
//! which names that service alone and which `iam:UpdateAssumeRolePolicy` refuses to replace
//! because such a role is a protected resource "only the service that depends on the
//! service-linked role can modify" (AWS, *Using service-linked roles*) — closes its sentence with
//! AWS's pointer at that decision's authorization detail: `. Go to <the console address of the
//! authorization details> for complete details, or call the GetRequestAuthorizationDetails API
//! with the following authorization id: <authorization id>`. No grant for such a caller can ever
//! be brought within reach: not by amending the trust document, which nothing may amend, and not
//! by granting the caller the action elsewhere, which does not make a resource-based document
//! admit a principal it does not name — so there is a DECISION to read rather than a policy to
//! fix, and the clause hands over the id to read it by, named twice, once in the console address
//! and once as the id the API takes. The pointer is BACKED: that id resolves, through the very
//! API the sentence names, to the record of this decision.
//!
//! The other side of the line is a role of the ACCOUNT'S OWN: whatever its trust document names —
//! the very same service principal included — the account writes that document and may rewrite
//! it, so such a refusal states its sentence and stops there
//! (`tests/all/assume_role_denial_authorization_details.rs` is the table for those).
//!
//! No trait of the model governs the text of an `AccessDenied` — `AssumeRole` models only
//! `ExpiredTokenException`, `InvalidContextAssertionException`, `MalformedPolicyDocumentException`,
//! `PackedPolicyTooLargeException` and `RegionDisabledException`
//! (`smithy_query(query="operation",operation="AssumeRole")`) — so this is recorded behaviour,
//! decided per refusal class.
//!
//! The rows differ along what the rule generalises over: WHICH service the refused role is linked
//! to, WHETHER its name carries a custom suffix, WHICH credential signs the refused assume (the
//! account's own long-term access key, a session whose role's policy SPELLS the assume of every
//! resource, a session carrying no identity-based document at all), and — on the other side of
//! the line — a role of the account's own whose trust names that same service principal.
//!
//! Three crates have to agree for any of it to hold — this service decides the assume, the
//! identity service links the role and composes its trust document, and the authorization-details
//! service serves the record — so they are mounted on one shared engine, as the router mounts
//! them.

use super::assume_role_denial_detail_resolves::{
    authorization_details, emulator_with_authorization_details,
};
use super::sts_sessions::{
    authorization_id, call, element, emulator_account, iam_fixture, member,
    AUTHORIZATION_DETAILS_API, AUTHORIZATION_DETAILS_CONSOLE,
};

/// The access key id the fixtures and the long-term-key rows are signed with: the account's own
/// published credential, which no identity-based document bounds.
const ACCOUNT_KEY: &str = "AKIDEMULATORLINKED001";

/// The session name every assume of this suite carries.
const SESSION_NAME: &str = "linked-role-probe";

/// The action every refusal here is about.
const ASSUME: &str = "sts:AssumeRole";

/// The roles the session-signed rows assume FROM: one whose own inline policy SPELLS the assume
/// of every resource, and one carrying no identity-based document at all.
const GRANTED_CALLER_ROLE: &str = "LinkedPointerGrantedCaller";
const PLAIN_CALLER_ROLE: &str = "LinkedPointerPlainCaller";

/// The inline policy the granted caller role carries.
const SPELLED_ASSUME_GRANT: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"sts:AssumeRole","Resource":"*"}]}"#;

/// The reserved path a role linked to a service is filed under, which is what says the account
/// did not write its trust document. SOURCE: the path the identity service reserves for such
/// roles (`iam:CreateRole` refuses a path beginning with it, and `iam:CreateServiceLinkedRole`
/// files every role it mints under it).
const SERVICE_LINKED_ROLE_PATH: &str = "/aws-service-role/";

/// The alphabet the modelled `authorizationId` admits
/// (`GetRequestAuthorizationDetailsInput$authorizationId`, pattern
/// `^[0123456789abcdefghijklmnopqrstuvwxyz]+$`), which the id the pointer hands out has to be
/// spelled in for the read the pointer names to accept it.
const AUTHORIZATION_ID_ALPHABET: &str = "0123456789abcdefghijklmnopqrstuvwxyz";

/// Which credential signs a row's assume.
#[derive(Debug, Clone, Copy)]
enum Signer {
    /// The account's own long-term access key.
    LongTermKey,
    /// A session of a role whose own inline policy spells the assume of every resource.
    GrantedRoleSession,
    /// A session of a role carrying no identity-based document.
    PlainRoleSession,
}

/// What a row's assume addresses.
enum Target {
    /// The role the identity service LINKS to `service_principal`, named with `custom_suffix`
    /// where that service publishes support for one — a document the account cannot write.
    ServiceLinked {
        service_principal: &'static str,
        custom_suffix: Option<&'static str>,
    },
    /// A role of the ACCOUNT'S OWN, whose trust document carries the `Principal` element
    /// spelled here — a document the account writes.
    AccountOwn(String),
}

/// What a row expects of its assume.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expect {
    /// The documents in force admit it, so a session is minted.
    Minted,
    /// Refused, with the message closing at the pointer to the decision's authorization detail.
    PointsAtItsDetail,
    /// Refused, with the message stopping at the sentence.
    SentenceAlone,
}

/// One row: what the assume addresses, who signs it and what it answers.
struct Row {
    case: &'static str,
    target: Target,
    signer: Signer,
    expect: Expect,
}

/// A trust policy admitting `principal` — the whole `Principal` element, so a row can name an
/// AWS principal or a service one — to assume the role.
fn trust(principal: &str) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
         \"Principal\":{principal},\"Action\":\"{ASSUME}\"}}]}}"
    )
}

/// The rows the rule runs over.
fn rows(account: &str) -> Vec<Row> {
    vec![
        // The recorded class: a session whose own policy spells the assume, refused on the role
        // linked to a service — the caller WAS granted the call and the document that refused it
        // is one nothing may amend.
        Row {
            case: "a role linked to a service, assumed by a session whose policy spells the \
                   assume",
            target: Target::ServiceLinked {
                service_principal: "autoscaling.amazonaws.com",
                custom_suffix: Some("stsprobeone"),
            },
            signer: Signer::GrantedRoleSession,
            expect: Expect::PointsAtItsDetail,
        },
        // The same role's class reached with the account's own long-term key: the credential's
        // class is not what puts the grant out of reach.
        Row {
            case: "a role linked to a service, assumed with the account's own long-term key",
            target: Target::ServiceLinked {
                service_principal: "autoscaling.amazonaws.com",
                custom_suffix: Some("stsprobetwo"),
            },
            signer: Signer::LongTermKey,
            expect: Expect::PointsAtItsDetail,
        },
        // ... and by a session carrying no identity-based document at all, on a role linked to
        // ANOTHER service, whose name carries no suffix: neither the service nor the name is
        // what the rule turns on.
        Row {
            case: "a role linked to another service, assumed by a session granted nothing",
            target: Target::ServiceLinked {
                service_principal: "batch.amazonaws.com",
                custom_suffix: None,
            },
            signer: Signer::PlainRoleSession,
            expect: Expect::PointsAtItsDetail,
        },
        // ... and a third service's role, signed with the long-term key.
        Row {
            case: "a role linked to a third service, assumed with the long-term key",
            target: Target::ServiceLinked {
                service_principal: "cloudtrail.amazonaws.com",
                custom_suffix: None,
            },
            signer: Signer::LongTermKey,
            expect: Expect::PointsAtItsDetail,
        },
        // THE OTHER SIDE OF THE LINE: a role of the ACCOUNT'S OWN whose trust names the very same
        // service principal. The decision is the same one — a document admitting a service and
        // not this caller — but the account WRITES that document and may rewrite it, so the
        // refusal states its sentence alone.
        Row {
            case: "the account's own role trusting that same service principal, assumed by the \
                   granted session",
            target: Target::AccountOwn("{\"Service\":\"autoscaling.amazonaws.com\"}".to_string()),
            signer: Signer::GrantedRoleSession,
            expect: Expect::SentenceAlone,
        },
        Row {
            case: "the account's own role trusting that same service principal, assumed with the \
                   long-term key",
            target: Target::AccountOwn("{\"Service\":\"autoscaling.amazonaws.com\"}".to_string()),
            signer: Signer::LongTermKey,
            expect: Expect::SentenceAlone,
        },
        // ... and the account's own role naming another principal of the account.
        Row {
            case: "the account's own role trusting another principal of the account",
            target: Target::AccountOwn(format!(
                "{{\"AWS\":\"arn:aws:iam::{account}:user/not-the-caller\"}}"
            )),
            signer: Signer::PlainRoleSession,
            expect: Expect::SentenceAlone,
        },
        // The control: the account's own role admitting every principal of the account, so the
        // rows above are refused by the documents in force and not by the fixture.
        Row {
            case: "the account's own role admitting every principal of the account",
            target: Target::AccountOwn(format!("{{\"AWS\":\"arn:aws:iam::{account}:root\"}}")),
            signer: Signer::GrantedRoleSession,
            expect: Expect::Minted,
        },
    ]
}

/// RULE: see the module docs.
#[tokio::test]
async fn an_assume_refused_by_a_trust_document_the_account_cannot_write_points_at_its_detail() {
    let router = emulator_with_authorization_details();
    let setup = "the roles these assumes are decided on";
    let account = emulator_account();
    let root = format!("{{\"AWS\":\"arn:aws:iam::{account}:root\"}}");

    // The caller the long-term-key rows are refused as, read back from this emulator rather than
    // written down here.
    let (status, identity) = call(&router, ACCOUNT_KEY, "GetCallerIdentity", &[]).await;
    assert_eq!(
        status, 200,
        "case {setup:?}: GetCallerIdentity must answer, got {status}: {identity}"
    );
    let key_arn = member(setup, &identity, "Arn");

    // A user of the account, so the row whose role trusts ANOTHER principal names one the account
    // holds: a trust policy naming a principal the account does not hold is refused as malformed.
    iam_fixture(
        &router,
        ACCOUNT_KEY,
        setup,
        "CreateUser",
        &[("UserName", "not-the-caller".to_string())],
    )
    .await;

    // The sessions the session-signed rows sign with: one of a role whose own policy spells the
    // assume, one of a role carrying no identity-based document.
    let mut sessions = Vec::new();
    for (role_name, grant) in [
        (GRANTED_CALLER_ROLE, Some(SPELLED_ASSUME_GRANT)),
        (PLAIN_CALLER_ROLE, None),
    ] {
        let created = iam_fixture(
            &router,
            ACCOUNT_KEY,
            setup,
            "CreateRole",
            &[
                ("RoleName", role_name.to_string()),
                ("AssumeRolePolicyDocument", trust(&root)),
            ],
        )
        .await;
        let caller_role_arn = member(setup, &created, "Arn");
        if let Some(grant) = grant {
            iam_fixture(
                &router,
                ACCOUNT_KEY,
                setup,
                "PutRolePolicy",
                &[
                    ("RoleName", role_name.to_string()),
                    ("PolicyName", "spelled-assume".to_string()),
                    ("PolicyDocument", grant.to_string()),
                ],
            )
            .await;
        }
        let (status, body) = call(
            &router,
            ACCOUNT_KEY,
            "AssumeRole",
            &[
                ("RoleArn", caller_role_arn),
                ("RoleSessionName", SESSION_NAME.to_string()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {setup:?}: the session {role_name} signs with must be minted, got {status}: \
             {body}"
        );
        sessions.push((
            member(setup, &body, "AccessKeyId"),
            member(setup, &body, "Arn"),
        ));
    }
    let [granted_session, plain_session] =
        <[(String, String); 2]>::try_from(sessions).expect("two caller sessions were minted");

    let mut handed_out: Vec<String> = Vec::new();
    for (index, row) in rows(&account).into_iter().enumerate() {
        let case = row.case;
        let role_arn = match &row.target {
            Target::ServiceLinked {
                service_principal,
                custom_suffix,
            } => {
                let mut params = vec![("AWSServiceName", (*service_principal).to_string())];
                if let Some(suffix) = custom_suffix {
                    params.push(("CustomSuffix", (*suffix).to_string()));
                }
                let created =
                    iam_fixture(&router, ACCOUNT_KEY, case, "CreateServiceLinkedRole", &params)
                        .await;
                // The role the identity service linked to that service is filed under the path it
                // reserves for such roles, which is the fact the rule turns on — read back out of
                // the record that create stored rather than assumed.
                let path = member(case, &created, "Path");
                assert!(
                    path.starts_with(SERVICE_LINKED_ROLE_PATH),
                    "case {case:?}: expected the linked role under {SERVICE_LINKED_ROLE_PATH}, \
                     got {path:?}"
                );
                member(case, &created, "Arn")
            }
            Target::AccountOwn(principal) => {
                let created = iam_fixture(
                    &router,
                    ACCOUNT_KEY,
                    case,
                    "CreateRole",
                    &[
                        ("RoleName", format!("LinkedPointerOwn{index}")),
                        ("AssumeRolePolicyDocument", trust(principal)),
                    ],
                )
                .await;
                member(case, &created, "Arn")
            }
        };
        let (signing_key, principal) = match row.signer {
            Signer::LongTermKey => (ACCOUNT_KEY, key_arn.as_str()),
            Signer::GrantedRoleSession => (granted_session.0.as_str(), granted_session.1.as_str()),
            Signer::PlainRoleSession => (plain_session.0.as_str(), plain_session.1.as_str()),
        };

        let (status, body) = call(
            &router,
            signing_key,
            "AssumeRole",
            &[
                ("RoleArn", role_arn.clone()),
                ("RoleSessionName", SESSION_NAME.to_string()),
            ],
        )
        .await;

        if row.expect == Expect::Minted {
            assert_eq!(
                status, 200,
                "case {case:?}: the admitting document must admit the assume, got {status}: {body}"
            );
            assert!(
                element(&body, "AccessKeyId").is_some_and(|key| !key.is_empty()),
                "case {case:?}: an admitted assume must mint a credential, got {body}"
            );
            continue;
        }
        assert_eq!(
            status, 403,
            "case {case:?}: the assume must be refused, got {status}: {body}"
        );
        assert_eq!(
            element(&body, "Code").as_deref(),
            Some("AccessDenied"),
            "case {case:?}: expected the AccessDenied code, got {body}"
        );
        assert!(
            element(&body, "AccessKeyId").is_none(),
            "case {case:?}: a refused assume must mint nothing, got {body}"
        );
        let message = member(case, &body, "Message");
        let sentence =
            format!("User: {principal} is not authorized to perform: {ASSUME} on resource: {role_arn}");

        if row.expect == Expect::SentenceAlone {
            assert_eq!(
                message, sentence,
                "case {case:?}: expected the refusal to state its sentence alone, got {message:?}"
            );
            continue;
        }

        // The id the pointer hands out, read back out of the message the way a client reads it.
        let id = authorization_id(&message).unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the refusal to close with the pointer at its \
                 authorization detail, got {message:?}"
            )
        });
        assert!(
            !id.is_empty() && id.chars().all(|spelled| AUTHORIZATION_ID_ALPHABET.contains(spelled)),
            "case {case:?}: expected an authorization id in the alphabet the read admits, got \
             {id:?}"
        );
        assert_eq!(
            message,
            format!("{sentence}{AUTHORIZATION_DETAILS_CONSOLE}{id}{AUTHORIZATION_DETAILS_API}{id}"),
            "case {case:?}: expected the sentence closed by the pointer at its detail, got \
             {message:?}"
        );

        // ... and it RESOLVES, through the API the sentence names, to the record of this very
        // decision.
        let (status, detail) = authorization_details(&router, &id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the authorization id {id:?} the refusal handed out must resolve, got \
             {status}: {detail:?}"
        );
        let evaluation = &detail["evaluations"][0];
        assert_eq!(
            (
                evaluation["action"].as_str(),
                evaluation["resource"].as_str(),
            ),
            (Some(ASSUME), Some(role_arn.as_str())),
            "case {case:?}: expected the record of this decision, got {detail:?}"
        );
        handed_out.push(id);
    }

    let distinct: ::std::collections::BTreeSet<&String> = handed_out.iter().collect();
    assert_eq!(
        distinct.len(),
        handed_out.len(),
        "expected each refusal to name its own authorization id, got {handed_out:?}"
    );
}
