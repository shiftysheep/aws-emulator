// SPDX-License-Identifier: CC0-1.0

//! What a request signed by a FEDERATED role session carries about the identity that
//! session speaks for, read through a `Condition` clause and through a policy VARIABLE.
//!
//! The rule under test: a credential a web-identity exchange minted answers for the claims
//! of the identity it federated, each under the `<provider>:<claim>` condition key its
//! provider publishes it as — so a clause over one of them decides a request the credential
//! signs, and a `${<provider>:<claim>}` policy variable anywhere a statement's value is read
//! is substituted with the text that key holds for the request. That is what makes an
//! attribute-based grant written over a federated subject decide: an `Allow` conditioned on
//! `aws:ResourceTag/<key>` equalling `${cognito-identity.amazonaws.com:sub}` permits the
//! identity whose id the target is tagged with and withholds the call from every other
//! identity of the same provider.
//!
//! A credential NO exchange federated answers for none of those keys, which is a key this
//! gate cannot answer for at all: a clause over one stays undecided and a variable naming
//! one stands for nothing, so the grant is withheld — the fail-closed reading every
//! unanswerable key gets here.
//!
//! The rows differ along what the rule generalises over: WHICH claim the statement is
//! written over (the subject, the audience, a claim carrying several values, one the
//! session carries no value for), the case the key is spelled in, which side of the
//! comparison the variable sits on, and what the target is tagged with at the instant of
//! the call. The awsQuery harness is the one `tests/all/user_lifecycle.rs` owns and the
//! other suites in this crate share; the record of a web-identity session is written into
//! this service's own store exactly as `sts:AssumeRoleWithWebIdentity` writes it, that mint
//! not being this service's API.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state::{
    self, RoleSessionRecord, SessionPolicies,
};

use crate::role_lifecycle::borrowed;
use crate::user_lifecycle::{
    account_id, call, call_signed_by, element, error_code, router_with_engine,
};

/// The identity provider every claim below is published under: the service principal Amazon
/// Cognito Identity's tokens are known by, which is the prefix of each condition key an
/// exchange of one publishes.
const PROVIDER: &str = "cognito-identity.amazonaws.com";

/// The tag key the target roles carry the identity that owns them under — the resource
/// attribute an attribute-based grant compares the federated subject with.
const OWNER_TAG: &str = "owner";

/// The identity the session of each row speaks for: a Cognito identity id, `REGION:GUID`.
const SUBJECT: &str = "us-east-1:11111111-1111-4111-8111-111111111111";

/// Another identity of the same provider, whose id the rows tag a target with to show the
/// grant withheld.
const OTHER_SUBJECT: &str = "us-east-1:22222222-2222-4222-8222-222222222222";

/// The identity pool the tokens were issued for: the `aud` claim's value.
const AUDIENCE: &str = "us-east-1:33333333-3333-4333-8333-333333333333";

/// How long the recorded session has left to live, so no row is decided by its expiry.
const SESSION_LIFETIME_SECONDS: i64 = 3_600;

/// The session name the recorded credentials carry.
const SESSION_NAME: &str = "guest-1";

/// A role trust policy that admits this provider's identities, which is the trust anchor a
/// federated session is minted against.
///
/// Narrowed to the identity pool the tokens were issued for ([`AUDIENCE`]) through this
/// provider's audience condition key, which IAM requires of a trust policy that federates it
/// (`state::trust_policy_federation_without_audience`, as
/// `tests/all/cognito_federated_trust_audience.rs` pins it).
fn trust_policy() -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"Federated":"{PROVIDER}"}},"Action":"sts:AssumeRoleWithWebIdentity","Condition":{{"StringEquals":{{"{PROVIDER}:aud":"{AUDIENCE}"}}}}}}]}}"#
    )
}

/// The claims the exchange of an Amazon Cognito Identity token records on the session it
/// mints, as the `(condition key, value)` pairs they answer for: the identity the token
/// names, the pool it was issued for, and the authentication methods it was issued under —
/// a claim carrying SEVERAL values being one pair per value.
fn federated_claims(subject: &str) -> Vec<(String, String)> {
    vec![
        (format!("{PROVIDER}:sub"), subject.to_string()),
        (format!("{PROVIDER}:aud"), AUDIENCE.to_string()),
        (format!("{PROVIDER}:amr"), "authenticated".to_string()),
        (format!("{PROVIDER}:amr"), PROVIDER.to_string()),
    ]
}

/// The ARN of a role of this account named `role_name`.
fn role_arn(role_name: &str) -> String {
    format!("arn:aws:iam::{}:role/{role_name}", account_id())
}

/// Create `role_name` and answer its ARN.
async fn create_role(router: &MultiServiceRouter, case: &str, role_name: &str) -> String {
    let policy = trust_policy();
    let (status, created) = call(
        router,
        "CreateRole",
        &[
            ("RoleName", role_name),
            ("AssumeRolePolicyDocument", &policy),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the fixture CreateRole {role_name:?} must succeed, got {status}: \
         {created}"
    );
    element(&created, "Arn")
}

/// Put `document` on `role_name` as its one inline policy.
async fn put_role_policy(
    router: &MultiServiceRouter,
    case: &str,
    role_name: &str,
    document: &str,
) {
    let (status, put) = call(
        router,
        "PutRolePolicy",
        &[
            ("RoleName", role_name),
            ("PolicyName", "abac-grant"),
            ("PolicyDocument", document),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the fixture PutRolePolicy must succeed, got {status}: {put}"
    );
}

/// Tag `role_name` with `tags`, replacing nothing else it carries.
async fn tag_role(
    router: &MultiServiceRouter,
    case: &str,
    role_name: &str,
    tags: &[(&str, &str)],
) {
    let mut params: Vec<(String, String)> = vec![("RoleName".to_string(), role_name.to_string())];
    for (position, (key, value)) in tags.iter().enumerate() {
        params.push((format!("Tags.member.{}.Key", position + 1), (*key).to_string()));
        params.push((
            format!("Tags.member.{}.Value", position + 1),
            (*value).to_string(),
        ));
    }
    let (status, tagged) = call(router, "TagRole", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the fixture TagRole {role_name:?} must succeed, got {status}: {tagged}"
    );
}

/// Record a session of `role_name` carrying `claims`, and answer the access key id a request
/// signs with to speak for it.
///
/// The credential of a federated role session is minted by `sts:AssumeRoleWithWebIdentity`,
/// which is not this service's API, so what that mint records about the identity it
/// federated is written into this service's own store — the store the gate reads the signing
/// principal out of — exactly as the minting operation writes it.
fn record_session(
    held: &engine::InMemoryEngine,
    access_key_id: &str,
    role_name: &str,
    claims: Vec<(String, String)>,
) {
    let minted = state::now();
    let store = state::service_state(held).expect("the IAM store");
    store.lock().record_role_session(
        access_key_id,
        RoleSessionRecord {
            session_arn: format!(
                "arn:aws:sts::{}:assumed-role/{role_name}/{SESSION_NAME}",
                account_id()
            ),
            role_arn: role_arn(role_name),
            expires: ::aws_smithy_types::DateTime::from_secs(
                minted.secs() + SESSION_LIFETIME_SECONDS,
            ),
            scope: SessionPolicies::default(),
            tags: Vec::new(),
            federated_claims: claims,
        },
        minted,
    );
}

/// `GetRole` on `role_name`, signed by `access_key_id`.
async fn get_role(
    router: &MultiServiceRouter,
    access_key_id: &str,
    role_name: &str,
) -> (u16, String) {
    call_signed_by(
        router,
        Some(access_key_id),
        "GetRole",
        &[("RoleName", role_name)],
    )
    .await
}

/// Assert `GetRole` on `role_name` is served or refused `AccessDenied` as `served` requires,
/// twice — a decision read off the request's context is the same both times, and neither
/// answer consumes anything.
async fn assert_get_role(
    router: &MultiServiceRouter,
    case: &str,
    access_key_id: &str,
    role_name: &str,
    served: bool,
) {
    for attempt in 1..=2 {
        let (status, body) = get_role(router, access_key_id, role_name).await;
        let expected = if served { 200 } else { 403 };
        assert_eq!(
            status, expected,
            "case {case:?} attempt {attempt}: iam:GetRole on {role_name:?} expected HTTP \
             {expected}, got {status}: {body}"
        );
        if served {
            assert_eq!(
                element(&body, "RoleName"),
                role_name,
                "case {case:?} attempt {attempt}: expected the role {role_name:?} to be \
                 reported, got {body}"
            );
        } else {
            assert_eq!(
                error_code(&body),
                "AccessDenied",
                "case {case:?} attempt {attempt}: expected the error code AccessDenied, got \
                 {:?}",
                error_code(&body)
            );
        }
    }
}

/// One row: the `Condition` the single `Allow` carries, and whether the federated session
/// and the plain one may then read a target tagged with the federated session's own subject.
struct Row {
    case: &'static str,
    /// The `Condition` object of the statement, as policy JSON.
    condition: String,
    /// Whether the session a web-identity exchange minted may read the target.
    federated_reads: bool,
    /// Whether that same session may read the target tagged with ANOTHER identity of the
    /// same provider — true only for a clause that is not about the target's own attributes
    /// at all.
    foreign_reads: bool,
}

/// The rows. Every one of them is the SAME grant over the same action and resource, differing
/// only in the clause the statement is conditioned by.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the subject, substituted into the resource-tag comparison",
            condition: format!(
                r#"{{"StringEquals":{{"aws:ResourceTag/{OWNER_TAG}":"${{{PROVIDER}:sub}}"}}}}"#
            ),
            federated_reads: true,
            foreign_reads: false,
        },
        Row {
            // "Condition key names are not case-sensitive", and a variable names a
            // condition key.
            case: "the same key spelled in another case",
            condition: format!(
                r#"{{"StringEquals":{{"aws:ResourceTag/{OWNER_TAG}":"${{COGNITO-IDENTITY.AMAZONAWS.COM:SUB}}"}}}}"#
            ),
            federated_reads: true,
            foreign_reads: false,
        },
        Row {
            // The variable sits on the KEY side's value with text around it, which is still
            // one value the request's context supplies the middle of.
            case: "the subject inside a longer value, compared with a tag holding the same",
            condition: format!(
                r#"{{"StringEquals":{{"aws:ResourceTag/tenant":"tenant-${{{PROVIDER}:sub}}"}}}}"#
            ),
            federated_reads: true,
            foreign_reads: false,
        },
        Row {
            case: "the audience the token was issued for",
            condition: format!(
                r#"{{"StringEquals":{{"aws:ResourceTag/pool":"${{{PROVIDER}:aud}}"}}}}"#
            ),
            federated_reads: true,
            foreign_reads: false,
        },
        Row {
            // The key itself, tested rather than substituted: it is published for a
            // federated session, so the clause decides.
            case: "a clause over the subject key itself, naming this identity",
            condition: format!(r#"{{"StringEquals":{{"{PROVIDER}:sub":"{SUBJECT}"}}}}"#),
            federated_reads: true,
            // The clause is about the CALLER alone, so it reaches every role the statement's
            // `Resource` names, whatever that role is tagged with.
            foreign_reads: true,
        },
        Row {
            case: "a clause over the subject key itself, naming another identity",
            condition: format!(r#"{{"StringEquals":{{"{PROVIDER}:sub":"{OTHER_SUBJECT}"}}}}"#),
            federated_reads: false,
            foreign_reads: false,
        },
        Row {
            // The target's tag names another identity of the same provider: the ABAC grant
            // is exactly what keeps one identity out of another's resources.
            case: "the subject, compared with a tag naming another identity",
            condition: format!(
                r#"{{"StringEquals":{{"aws:ResourceTag/{OWNER_TAG}":"${{{PROVIDER}:aud}}"}}}}"#
            ),
            federated_reads: false,
            foreign_reads: false,
        },
        Row {
            // A claim the token carries SEVERAL values for names no single text, so the
            // variable stands for nothing and nothing matches it.
            case: "a claim carrying several values",
            condition: format!(
                r#"{{"StringEquals":{{"aws:ResourceTag/{OWNER_TAG}":"${{{PROVIDER}:amr}}"}}}}"#
            ),
            federated_reads: false,
            foreign_reads: false,
        },
        Row {
            case: "a claim of this provider the token carried no value for",
            condition: format!(
                r#"{{"StringEquals":{{"aws:ResourceTag/{OWNER_TAG}":"${{{PROVIDER}:email}}"}}}}"#
            ),
            federated_reads: false,
            foreign_reads: false,
        },
        Row {
            // ANOTHER provider's key, which this session answers for no more than an
            // unfederated one does: a clause written for one provider never decides another's
            // session.
            case: "the same claim of another provider",
            condition: format!(
                r#"{{"StringEquals":{{"aws:ResourceTag/{OWNER_TAG}":"${{accounts.google.com:sub}}"}}}}"#
            ),
            federated_reads: false,
            foreign_reads: false,
        },
    ]
}

/// RULE: a statement in force on a federated session is decided — through a `Condition`
/// clause or through a policy variable in a clause's value — from the claims of the web
/// identity the exchange that minted the credential established, while a session no exchange
/// federated answers for none of those keys and is granted nothing by such a statement.
#[tokio::test]
async fn a_federated_sessions_claims_decide_the_statements_in_force_on_it() {
    let (router, engine) = router_with_engine();

    for (number, row) in rows().into_iter().enumerate() {
        let case = row.case;
        // The target the grant is written over, tagged with the federated session's own
        // subject, the pool its token was issued for and a tenant name built from that
        // subject — the attributes the rows compare against.
        let target = format!("fedvar-target-{number:02}");
        create_role(&router, case, &target).await;
        tag_role(
            &router,
            case,
            &target,
            &[
                (OWNER_TAG, SUBJECT),
                ("pool", AUDIENCE),
                ("tenant", &format!("tenant-{SUBJECT}")),
            ],
        )
        .await;
        // The target no row may read: tagged with ANOTHER identity of the same provider, so
        // a grant that resolved the variable to this session's subject withholds it.
        let foreign = format!("fedvar-foreign-{number:02}");
        create_role(&router, case, &foreign).await;
        tag_role(&router, case, &foreign, &[(OWNER_TAG, OTHER_SUBJECT)]).await;

        // One document, put on both roles: the only difference between the two callers is
        // what their credential was minted by.
        let document = format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"iam:GetRole","Resource":"{}","Condition":{}}}]}}"#,
            role_arn("fedvar-*"),
            row.condition
        );
        assert!(
            !document.contains(SUBJECT) || row.case.contains("key itself"),
            "case {case:?}: the document must not name the identity itself, got {document}"
        );

        let federated_role = format!("fedvar-guest-{number:02}");
        create_role(&router, case, &federated_role).await;
        put_role_policy(&router, case, &federated_role, &document).await;
        let federated_key = format!("ASIAFEDVARGUEST{number:02}");
        record_session(
            &engine,
            &federated_key,
            &federated_role,
            federated_claims(SUBJECT),
        );

        let plain_role = format!("fedvar-plain-{number:02}");
        create_role(&router, case, &plain_role).await;
        put_role_policy(&router, case, &plain_role, &document).await;
        let plain_key = format!("ASIAFEDVARPLAIN{number:02}");
        record_session(&engine, &plain_key, &plain_role, Vec::new());

        assert_get_role(&router, case, &federated_key, &target, row.federated_reads).await;
        // The same session, the same document, a target tagged with another identity: the
        // grant reaches exactly what the claims resolve it to.
        assert_get_role(
            &router,
            &format!("{case} (the target of another identity)"),
            &federated_key,
            &foreign,
            row.foreign_reads,
        )
        .await;
        // The unfederated session answers for no claim of any provider, so a statement
        // written over one grants it nothing — whichever claim the row names.
        assert_get_role(
            &router,
            &format!("{case} (signed by a session no exchange federated)"),
            &plain_key,
            &target,
            false,
        )
        .await;
    }
}

/// RULE, the other side of the same substitution: retagging the TARGET changes what the one
/// unchanged document and the one unchanged credential decide, because the variable's value
/// is read from the request's context at the instant of the call and compared with the tags
/// the target holds then.
#[tokio::test]
async fn retagging_the_target_moves_the_federated_grant_with_it() {
    let (router, engine) = router_with_engine();
    let target = "fedvar-retag-target";
    create_role(&router, "retagging", target).await;

    let guest_role = "fedvar-retag-guest";
    create_role(&router, "retagging", guest_role).await;
    put_role_policy(
        &router,
        "retagging",
        guest_role,
        &format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"iam:GetRole","Resource":"{}","Condition":{{"StringEquals":{{"aws:ResourceTag/{OWNER_TAG}":"${{{PROVIDER}:sub}}"}}}}}}]}}"#,
            role_arn("fedvar-*")
        ),
    )
    .await;
    let access_key_id = "ASIAFEDVARRETAG";
    record_session(
        &engine,
        access_key_id,
        guest_role,
        federated_claims(SUBJECT),
    );

    // The states the target's owner tag is moved through, each by a call that touches no
    // policy and no credential: untagged, the session's own subject, another identity's, and
    // back. Twice around, because neither the refusal nor its lifting is a one-shot.
    enum Retag {
        To(&'static str),
        Removed,
    }
    let transitions = [
        ("carrying no owner tag at all", Retag::Removed, false),
        ("tagged with this identity", Retag::To(SUBJECT), true),
        ("retagged to another identity", Retag::To(OTHER_SUBJECT), false),
        ("tagged with this identity again", Retag::To(SUBJECT), true),
        ("untagged again", Retag::Removed, false),
    ];
    for round in 1..=2 {
        for (case, retag, served) in &transitions {
            let case = format!("round {round}: {case}");
            match retag {
                Retag::To(value) => tag_role(&router, &case, target, &[(OWNER_TAG, value)]).await,
                Retag::Removed => {
                    let (status, untagged) = call(
                        &router,
                        "UntagRole",
                        &[("RoleName", target), ("TagKeys.member.1", OWNER_TAG)],
                    )
                    .await;
                    assert_eq!(
                        status, 200,
                        "case {case:?}: UntagRole must succeed, got {status}: {untagged}"
                    );
                }
            }
            assert_get_role(&router, &case, access_key_id, target, *served).await;
        }
    }
}
