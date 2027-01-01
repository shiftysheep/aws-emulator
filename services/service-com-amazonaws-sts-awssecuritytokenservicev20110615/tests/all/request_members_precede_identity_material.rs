// SPDX-License-Identifier: CC0-1.0

//! A member of the REQUEST is judged before the identity material the request presents.
//!
//! RULE: for the two federating exchanges — `AssumeRoleWithSAML` and
//! `AssumeRoleWithWebIdentity` — every member of the request is read against what that member
//! admits BEFORE the presented identity material is resolved: before the SAML provider the
//! request names is looked up, and before the web identity token it presents is parsed. A value
//! outside a member's own reading is HTTP 400 `ValidationError` with the fixed sentence AWS
//! words for that class, so the modelled identity-material errors (`InvalidIdentityToken` and
//! the rest) are left for identity material the exchange really could not act on. The role ARN
//! of a mint earns ONE sentence — `Request ARN is invalid` — whichever way the value fails to
//! name a role, interpolating neither the member it was carried on nor the value.
//!
//! The rows differ along what the rule generalises over: WHICH member carries the bad value
//! (the role ARN, the managed session policy ARNs, their count), WHY the value is outside its
//! member's reading (a value at the length floor that addresses nothing, another resource,
//! another vendor, a region where the form carries none, a name past IAM's own bound, a name
//! outside IAM's own character class, more entries than the cap admits) and WHICH operation
//! carries the member. Every row presents identity material the exchange cannot act on — a
//! provider the account registered nothing for, a token that is no JSON Web Token — so a row
//! answered with its member's refusal is answered ahead of that resolution; the CONTROL of each
//! table is the same request with the member made good, which is answered as the identity
//! material it presents.
//!
//! Each call goes over the awsQuery wire UNSIGNED, as a federating client holding no Amazon Web
//! Services credential makes it.
//!
//! The ARN-valued members of a mint also tell ONE class apart from the rest: a value that
//! addresses a resource of the member's form and is TOO LONG to name one is refused as a defect
//! of that resource (the role's own sentence, and the one `PolicyArns` sentence that quotes the
//! ARN), while every other value that names no such resource is refused as a defect of the
//! request's ARN. Both tables carry rows on each side of that line.

use service_com_amazonaws_sts_awssecuritytokenservicev20110615 as sts;

use super::sts_sessions::{element, emulator, emulator_account, member};
use super::web_identity_federation::unsigned_call;

/// The code and status STS answers a value it refused on the input with.
const VALIDATION_ERROR: &str = "ValidationError";
const CLIENT_ERROR_STATUS: u16 = 400;

/// The modelled error reserved for identity material the exchange could not act on: what each
/// control row earns, and what no row about a request member may earn.
const INVALID_IDENTITY_TOKEN: &str = "InvalidIdentityToken";

/// The fixed sentences AWS words these classes with, each quoting nothing of the request.
const INVALID_REQUEST_ARN: &str = "Request ARN is invalid";
const INVALID_ROLE_ARN: &str = "Role ARN is invalid";
const NOT_A_MANAGED_POLICY: &str =
    "At least one ARN in the request is not an IAM Managed Policy ARN.";

/// How this service words a request naming more managed session policies than a mint accepts:
/// the parameter and the cap, fixed text with nothing of the request in it (the sentence
/// `sts_refusal_wording.rs` pins for the operations that reach it without identity material).
fn over_the_policy_cap() -> String {
    format!(
        "The limit of ARNs for the PolicyArns parameter was exceeded. \
         {MAX_MANAGED_SESSION_POLICIES} ARNs can be requested at most in an API request."
    )
}

/// The length floor of `arnType`, the type every ARN member of these operations targets
/// (`smithy_query(query="shape",shape="arnType",model_path="services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/smithy-model/com-amazonaws-sts-awssecuritytokenservicev20110615.json")`
/// reports `@length` 20..2048): a value below it is the boundary walk's own refusal, so every
/// row here sits inside the bounds and is refused for what the ARN NAMES.
const ARN_MIN_CHARS: usize = 20;

/// The length ceiling of `arnType`; see [`ARN_MIN_CHARS`].
const ARN_MAX_CHARS: usize = 2048;

/// The most managed session policies one mint may name, as this service's own cap states it.
const MAX_MANAGED_SESSION_POLICIES: usize = sts::state::MAX_MANAGED_SESSION_POLICIES;

/// What a row expects of the exchange.
enum Expected {
    /// Refused for the member the row made bad: HTTP 400 `ValidationError` with this sentence.
    Member(String),
    /// Answered as the identity material the request presents — the control of each table.
    IdentityMaterial,
}

/// Assert one row: the status, the code, the whole message and that nothing was vended.
fn assert_answered(case: &str, status: u16, body: &str, expected: &Expected) {
    assert_eq!(
        status, CLIENT_ERROR_STATUS,
        "case {case:?}: expected HTTP {CLIENT_ERROR_STATUS}, got {status} {body}"
    );
    let stated = member(case, body, "Message");
    match expected {
        Expected::Member(sentence) => {
            assert_eq!(
                element(body, "Code").as_deref(),
                Some(VALIDATION_ERROR),
                "case {case:?}: expected the {VALIDATION_ERROR} code, got {body}"
            );
            assert_eq!(
                &stated, sentence,
                "case {case:?}: expected exactly {sentence:?}, got {stated:?}"
            );
        }
        Expected::IdentityMaterial => {
            assert_eq!(
                element(body, "Code").as_deref(),
                Some(INVALID_IDENTITY_TOKEN),
                "case {case:?}: expected the {INVALID_IDENTITY_TOKEN} code, got {body}"
            );
        }
    }
    assert!(
        element(body, "Credentials").is_none(),
        "case {case:?}: a refused exchange must vend no credential, got {body}"
    );
}

/// The `PolicyArns.member.<n>.arn` fields naming `arns`, each field name owned.
fn policy_arn_fields(arns: &[String]) -> Vec<(String, String)> {
    arns.iter()
        .enumerate()
        .map(|(position, arn)| {
            (
                format!("PolicyArns.member.{}.arn", position + 1),
                arn.clone(),
            )
        })
        .collect()
}

/// `fields` as the wire helper takes them.
fn borrowed(fields: &[(String, String)]) -> Vec<(&str, String)> {
    fields
        .iter()
        .map(|(name, value)| (name.as_str(), value.clone()))
        .collect()
}

/// Values inside `arnType`'s own bounds that name no IAM managed policy: the reason each names
/// none, the value, and the sentence AWS refuses it with — the rows every `PolicyArns` table
/// below is driven over.
///
/// Source: `PolicyDescriptorType$arn` ("the Amazon Resource Name (ARN) of the IAM managed
/// policy to use as a session policy") read against IAM's own `policyNameType` (`@length`
/// 1..128 over `^[\w+=,.@-]+$`) and `policyPathType` (`@length` 1..512).
fn not_managed_policy_arns(account: &str) -> Vec<(&'static str, String, String)> {
    let too_long = |arn: &str| {
        format!("The specified ARN in the PolicyArns parameter is not valid: {arn}.")
    };
    let over_the_name_bound = format!("arn:aws:iam::aws:policy/{}", "N".repeat(129));
    let over_the_path_bound = format!(
        "arn:aws:iam::{account}:policy/{}/session-scope",
        "p".repeat(512)
    );
    // A value AT `arnType`'s own ceiling: inside what the member admits, so the boundary walk
    // passes it, and far too long to name a policy.
    let at_the_arn_ceiling = {
        let prefix = format!("arn:aws:iam::{account}:policy/");
        format!(
            "{prefix}{}",
            "z".repeat(ARN_MAX_CHARS - prefix.chars().count())
        )
    };
    vec![
        (
            "an ARN at the length floor that addresses nothing",
            "arn:aws:iam::aws:pol".to_string(),
            NOT_A_MANAGED_POLICY.to_string(),
        ),
        (
            "an IAM role, which is no managed policy",
            format!("arn:aws:iam::{account}:role/demo"),
            NOT_A_MANAGED_POLICY.to_string(),
        ),
        (
            "a policy ARN of another vendor",
            format!("arn:aws:s3:::policy/{account}"),
            NOT_A_MANAGED_POLICY.to_string(),
        ),
        (
            "a policy ARN carrying a region, where the form carries none",
            format!("arn:aws:iam:us-east-1:{account}:policy/session-scope"),
            NOT_A_MANAGED_POLICY.to_string(),
        ),
        (
            "a policy name outside IAM's own character class",
            format!("arn:aws:iam::{account}:policy/session scope"),
            NOT_A_MANAGED_POLICY.to_string(),
        ),
        (
            "a policy ARN whose account segment is no account",
            "arn:aws:iam::nobody:policy/session-scope".to_string(),
            NOT_A_MANAGED_POLICY.to_string(),
        ),
        (
            "a policy name one character past IAM's own maximum",
            over_the_name_bound.clone(),
            too_long(&over_the_name_bound),
        ),
        (
            "a policy path past IAM's own maximum",
            over_the_path_bound.clone(),
            too_long(&over_the_path_bound),
        ),
        (
            "a policy ARN at `arnType`'s own length ceiling",
            at_the_arn_ceiling.clone(),
            too_long(&at_the_arn_ceiling),
        ),
    ]
}

/// Values inside `arnType`'s own bounds that name no IAM role: the reason each names none, the
/// value, and the sentence AWS refuses it with.
///
/// Source: `AssumeRoleWithWebIdentityRequest$RoleArn` / `AssumeRoleWithSAMLRequest$RoleArn`
/// ("the Amazon Resource Name (ARN) of the role that the caller is assuming") read against
/// IAM's own `roleNameType` (`@length` 1..64 over `^[\w+=,.@-]+$`).
fn not_role_arns(account: &str) -> Vec<(&'static str, String, &'static str)> {
    vec![
        (
            "an ARN at the length floor that addresses nothing",
            "arn:aws:iam::aws:rol".to_string(),
            INVALID_REQUEST_ARN,
        ),
        (
            "an IAM user, which is no role",
            format!("arn:aws:iam::{account}:user/emulator"),
            INVALID_REQUEST_ARN,
        ),
        (
            "a role ARN of another vendor",
            format!("arn:aws:sts::{account}:role/demo"),
            INVALID_REQUEST_ARN,
        ),
        (
            "a role ARN carrying a region, where the form carries none",
            format!("arn:aws:iam:us-east-1:{account}:role/demo"),
            INVALID_REQUEST_ARN,
        ),
        (
            "a role name outside IAM's own character class",
            format!("arn:aws:iam::{account}:role/a role"),
            INVALID_REQUEST_ARN,
        ),
        (
            "a value of the length floor that is no ARN at all",
            "r".repeat(ARN_MIN_CHARS),
            INVALID_REQUEST_ARN,
        ),
        (
            // The one class AWS states as the ROLE's own defect: a value that addresses a
            // role and is too long to name one.
            "a role name one character past IAM's own maximum",
            format!("arn:aws:iam::{account}:role/{}", "R".repeat(65)),
            INVALID_ROLE_ARN,
        ),
        (
            "a role name far past IAM's own maximum",
            format!("arn:aws:iam::{account}:role/{}", "R".repeat(600)),
            INVALID_ROLE_ARN,
        ),
        (
            "a role ARN at `arnType`'s own length ceiling",
            {
                let prefix = format!("arn:aws:iam::{account}:role/");
                format!(
                    "{prefix}{}",
                    "r".repeat(ARN_MAX_CHARS - prefix.chars().count())
                )
            },
            INVALID_ROLE_ARN,
        ),
    ]
}

/// RULE: `AssumeRoleWithSAML` reads the managed session policy ARNs the request names — what
/// each one is, and how many of them there are — BEFORE it looks up the SAML provider the
/// request names, so a caller that named a bad session-policy ARN is told to fix the ARN rather
/// than that its federation does not exist.
#[tokio::test]
async fn the_saml_exchange_reads_its_policy_arns_before_it_resolves_the_provider() {
    let account = emulator_account();
    // The two ARN members of every row name a role and a provider of the right form, so no row
    // is refused for either of them; the account registered NO provider under that name, which
    // is the identity material the control row is answered as.
    let role_arn = format!("arn:aws:iam::{account}:role/demo");
    let provider_arn = format!("arn:aws:iam::{account}:saml-provider/corp");
    // A base64 value that is no SAML response: identity material this exchange cannot act on
    // whichever provider it is presented for.
    let assertion = "dGhlLWFzc2VydGlvbg==";
    // The ARN of a policy IAM really could hold: the control of this table.
    let managed = "arn:aws:iam::aws:policy/ReadOnlyAccess".to_string();

    // (case, the ARNs named as managed session policies, what the rule answers)
    let mut rows: Vec<(String, Vec<String>, Expected)> = vec![
        (
            "a managed policy ARN, with nothing wrong in the request".to_string(),
            vec![managed.clone()],
            Expected::IdentityMaterial,
        ),
        (
            "no managed session policy named at all".to_string(),
            Vec::new(),
            Expected::IdentityMaterial,
        ),
        (
            "as many managed policies as the cap admits".to_string(),
            (0..MAX_MANAGED_SESSION_POLICIES)
                .map(|index| format!("arn:aws:iam::{account}:policy/scope-{index}"))
                .collect(),
            Expected::IdentityMaterial,
        ),
    ];
    for (why, arn, sentence) in not_managed_policy_arns(&account) {
        rows.push((
            format!("{why}, named alone"),
            vec![arn.clone()],
            Expected::Member(sentence.clone()),
        ));
        rows.push((
            format!("{why}, named BESIDE a managed policy"),
            vec![managed.clone(), arn],
            Expected::Member(sentence),
        ));
    }
    // One more than the cap admits, and far past it: the COUNT is a member of the request too.
    for over in [
        MAX_MANAGED_SESSION_POLICIES + 1,
        MAX_MANAGED_SESSION_POLICIES * 3,
    ] {
        rows.push((
            format!("{over} managed policies, past the cap of {MAX_MANAGED_SESSION_POLICIES}"),
            (0..over)
                .map(|index| format!("arn:aws:iam::{account}:policy/scope-{index}"))
                .collect(),
            Expected::Member(over_the_policy_cap()),
        ));
    }

    let (router, _engine) = emulator();
    for (case, arns, expected) in rows {
        let case = case.as_str();
        let fields = policy_arn_fields(&arns);
        let mut params = borrowed(&fields);
        params.push(("RoleArn", role_arn.clone()));
        params.push(("PrincipalArn", provider_arn.clone()));
        params.push(("SAMLAssertion", assertion.to_string()));

        let (status, body) = unsigned_call(&router, "AssumeRoleWithSAML", &params).await;
        assert_answered(case, status, &body, &expected);
    }
}

/// RULE: `AssumeRoleWithWebIdentity` reads the members of the request — its role ARN and the
/// managed session policy ARNs it names — BEFORE it parses the token the request presents, so a
/// caller that sent a bad ARN is told to fix the ARN rather than to fetch another token.
#[tokio::test]
async fn the_web_identity_exchange_reads_its_request_members_before_the_token() {
    let account = emulator_account();
    let role_arn = format!("arn:aws:iam::{account}:role/demo");
    // A value that is no JSON Web Token at all: identity material this exchange cannot act on,
    // presented by every row so that a row answered otherwise was answered first.
    let unreadable_token = "not-a-json-web-token";
    let managed = "arn:aws:iam::aws:policy/ReadOnlyAccess".to_string();

    // (case, the RoleArn, the ARNs named as managed session policies, what the rule answers)
    let mut rows: Vec<(String, String, Vec<String>, Expected)> = vec![
        (
            "a role ARN and a managed policy ARN, with nothing wrong in the request".to_string(),
            role_arn.clone(),
            vec![managed.clone()],
            Expected::IdentityMaterial,
        ),
        (
            "a role ARN alone".to_string(),
            role_arn.clone(),
            Vec::new(),
            Expected::IdentityMaterial,
        ),
    ];
    for (why, arn, sentence) in not_role_arns(&account) {
        rows.push((
            format!("a role ARN: {why}"),
            arn.clone(),
            Vec::new(),
            Expected::Member(sentence.to_string()),
        ));
        // The role ARN is read before the policy ARNs, so a request with both wrong states the
        // ARN's own sentence.
        rows.push((
            format!("a role ARN: {why}, beside a session policy that is no managed policy"),
            arn,
            vec!["arn:aws:iam::aws:pol".to_string()],
            Expected::Member(sentence.to_string()),
        ));
    }
    for (why, arn, sentence) in not_managed_policy_arns(&account) {
        rows.push((
            format!("a session policy: {why}"),
            role_arn.clone(),
            vec![arn],
            Expected::Member(sentence),
        ));
    }

    let (router, _engine) = emulator();
    for (case, role, arns, expected) in rows {
        let case = case.as_str();
        let fields = policy_arn_fields(&arns);
        let mut params = borrowed(&fields);
        params.push(("RoleArn", role));
        params.push(("RoleSessionName", "federated".to_string()));
        params.push(("WebIdentityToken", unreadable_token.to_string()));

        let (status, body) = unsigned_call(&router, "AssumeRoleWithWebIdentity", &params).await;
        assert_answered(case, status, &body, &expected);
    }
}

/// RULE: the sentence a role ARN that names no role earns is the same on every operation
/// carrying the member and depends on the CLASS alone — `Request ARN is invalid` for a value
/// that names no role, `Role ARN is invalid` for one that addresses a role and is too long to
/// name one — and neither sentence interpolates the member name or the value.
#[tokio::test]
async fn a_role_arn_that_names_no_role_earns_the_same_sentence_on_every_operation() {
    let account = emulator_account();
    let provider_arn = format!("arn:aws:iam::{account}:saml-provider/corp");
    let (router, _engine) = emulator();

    for (why, arn, sentence) in not_role_arns(&account) {
        for action in ["AssumeRoleWithSAML", "AssumeRoleWithWebIdentity"] {
            let case = format!("{action}: {why}");
            let case = case.as_str();
            let mut params = vec![("RoleArn", arn.clone())];
            if action == "AssumeRoleWithSAML" {
                params.push(("PrincipalArn", provider_arn.clone()));
                params.push(("SAMLAssertion", "dGhlLWFzc2VydGlvbg==".to_string()));
            } else {
                params.push(("RoleSessionName", "federated".to_string()));
                params.push(("WebIdentityToken", "not-a-json-web-token".to_string()));
            }

            let (status, body) = unsigned_call(&router, action, &params).await;
            assert_answered(case, status, &body, &Expected::Member(sentence.to_string()));
            // Neither sentence interpolates the value the request carried.
            let stated = member(case, &body, "Message");
            assert!(
                !stated.contains(arn.as_str()),
                "case {case:?}: the sentence must interpolate no value, got {stated:?}"
            );
        }
    }
}
