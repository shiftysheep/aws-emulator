// SPDX-License-Identifier: CC0-1.0

//! The CREDENTIAL a build's own calls to another service are made with: a SESSION of the
//! project's service role.
//!
//! # The rule this module implements
//!
//! `Project$serviceRole` is "the ARN of the IAM role that enables CodeBuild to interact with
//! dependent Amazon Web Services services on behalf of the Amazon Web Services account", and
//! CodeBuild interacts with them by ASSUMING that role for the build: every call made for a
//! build is a call made BY an assumed-role session of it
//! ([`super::role_session_arn`] names that session), so the service serving the call judges it
//! against the policies in force on the role AND against its own resource policy, exactly as
//! it judges any other signed request. That is what makes a bucket policy naming the build's
//! role as its principal a policy the build's own write satisfies, and a bucket policy that
//! admits only that role one every other principal is refused by.
//!
//! So this module mints that session, through the TOKEN SERVICE's own role-session mint
//! ([`sts_store::mint_role_session`]): the credential is one the emulator's own request
//! verifier accepts, `sts:GetCallerIdentity` under it reports the session, and every service
//! that authorizes a request resolves it to the role. Nothing here constructs an access key
//! id or a secret.
//!
//! The session belongs to ONE BUILD: it is named for the build it was opened for, which is how
//! a refusal says which build was refused, and it is minted once per run of that build — the
//! run is claimed out of the store exactly once ([`super::build_run`]), so no two calls mint a
//! second session for one build.
//!
//! Where nothing can be SHOWN about the role — this account's IAM holds no record of it (a
//! service role is routinely provisioned out of band, and a role of another account is no role
//! this emulator can be asked about), its record states no policy at all, or the emulator
//! carries no token service to mint with —
//! no session is minted and the build's calls are signed with the credential the framework
//! hands this emulator's handlers, which is what every other in-process call between two
//! emulated services presents. Refusing a build's write on a role this emulator knows nothing
//! about would deny what AWS performs.
//!
//! # What travels with the calls made under it
//!
//! A call a build makes carries the project that build belongs to in its request context, which
//! is what a grant on the service role scoped to that project is decided against
//! ([`super::build_tools::build_request_context`]). The service SERVING such a call holds no
//! record of the project, so the pairs are recorded under the credential the calls are signed
//! with ([`::service_common::supplied_request_context`]) and read there by whoever authorizes
//! them — for exactly as long as the session lives.

use ::std::time::SystemTime;

use ::emulator_server::CredentialStore;
use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;

/// How long a session minted for a build lasts.
///
/// `sts:AssumeRole` documents 3600 seconds as the default duration of a role session
/// ("`DurationSeconds` … Default: 3600 seconds"), capped by the role's own
/// `Role$MaxSessionDuration` where it states one.
const SESSION_SECONDS: i32 = 3600;

/// The range AWS admits for `Role$MaxSessionDuration` ("`MaxSessionDuration` … Valid Range:
/// Minimum value of 3600. Maximum value of 43200"), so a record carrying a value outside it
/// caps nothing.
const MAX_SESSION_DURATION_RANGE: ::std::ops::RangeInclusive<i32> = 3600..=43200;

/// The credential ONE build's calls are signed with — the session of its project's service
/// role.
///
/// Its `Debug` states WHICH session it is and none of its material: a credential that reaches
/// a log is one anybody holding that log can sign with.
#[derive(Clone)]
pub struct BuildRoleSession {
    /// The access key id the session is presented under, which is what a service resolves the
    /// principal from.
    pub access_key_id: String,
    /// The secret the request is signed with.
    pub secret_access_key: String,
    /// The session token the request carries beside the key id.
    pub session_token: String,
}

impl ::std::fmt::Debug for BuildRoleSession {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("BuildRoleSession")
            .field("access_key_id", &self.access_key_id)
            .finish_non_exhaustive()
    }
}

/// What the account's IAM holds about one service role, as a session of it is minted from.
struct ResolvedRole {
    /// The role's ARN, exactly as IAM holds it.
    arn: String,
    /// Its name, which the session's own ARN carries.
    name: String,
    /// Its unique id, which the session's assumed-role id is built from — and which ties the
    /// session to the principal it was minted for.
    id: String,
    /// The account whose IAM holds it, read off its ARN.
    account: String,
    /// The partition that ARN names, so the session is named in that partition.
    partition: String,
    /// The ceiling the role's own record puts on a session of it
    /// ([`MAX_SESSION_DURATION_RANGE`]).
    max_session_duration: i32,
}

/// The role `role_arn` names, when the IAM store of this engine holds one under it AND that
/// record STATES what the role may do.
///
/// A role stating no policy at all is one this emulator can establish nothing about: a build's
/// service role is routinely provisioned out of band, so a call made as such a role — which
/// every service would then refuse for want of an identity-based grant — would deny what AWS
/// performs. That is the same convention every other decision about a build's role follows
/// ([`super::build_tools::withholds`], which withholds nothing on evidence this emulator does
/// not have), so the calls of such a build keep the emulator's own credential.
fn held_role<Eng: Send + Sync + 'static>(engine: &Eng, role_arn: &str) -> Option<ResolvedRole> {
    let parsed = ::service_common::arn::parse(role_arn)?;
    let iam = iam_store::service_state(engine)?;
    let held = iam.lock();
    let role = held.roles.values().find(|role| role.arn == role_arn)?;
    // What the account holds in force on it: the documents it carries, and the attachments
    // whose documents this emulator does not carry — a role stating either states permissions.
    let policies = held.principal_policies(&role.arn)?;
    if policies.documents.is_empty() && policies.uncarried.is_empty() {
        return None;
    }
    Some(ResolvedRole {
        arn: role.arn.clone(),
        name: role.role_name.clone(),
        id: role.role_id.clone(),
        account: parsed.account.to_string(),
        partition: parsed.partition.to_string(),
        max_session_duration: role
            .max_session_duration
            .filter(|duration| MAX_SESSION_DURATION_RANGE.contains(duration))
            .unwrap_or(SESSION_SECONDS),
    })
}

/// The credential the calls of the build `build_id` are signed with: a session of `role_arn`
/// opened under the name CodeBuild opens a build's session with
/// ([`super::role_session_arn`], which names the same session).
///
/// `project_arn` is the project that build belongs to, which travels with every call made under
/// the session ([`super::build_tools::build_request_context`]).
///
/// `None` where no session can be minted — a build that names no role, a role this account's
/// IAM holds no record of or holds no policies for ([`held_role`]), or an emulator with no
/// token service — in which case the build's calls are signed with the emulator's own
/// credential (see this module's header).
///
/// Call it with NO state guard of this service held: it takes the IAM store's guard, the token
/// service's registry and the shared context directory, in that order, and never this service's
/// own.
#[must_use]
pub fn build_role_session<Eng: Send + Sync + 'static>(
    engine: &Eng,
    store: &CredentialStore,
    role_arn: Option<&str>,
    build_id: &str,
    project_arn: &str,
    now: SystemTime,
) -> Option<BuildRoleSession> {
    let role_arn = role_arn?;
    // The session this build acts in, named exactly as every refusal of its calls names it.
    let session_arn = super::role_session_arn(role_arn, build_id)?;
    let session_name = ::service_common::iam_role::assumed_role_session_name(&session_arn)?;
    let role = held_role(engine, role_arn)?;
    let registry = sts_store::service_state(engine)?;
    let identity = sts_store::Identity {
        user_id: format!("{}:{session_name}", role.id),
        account: role.account.clone(),
        arn: format!(
            "arn:{}:sts::{}:assumed-role/{}/{session_name}",
            role.partition, role.account, role.name
        ),
    };
    let minted = sts_store::mint_role_session(
        engine,
        store,
        &registry,
        now,
        sts_store::NewSession {
            role_arn: Some(role.arn.clone()),
            // The id the account's IAM holds the role under, so the session speaks for THAT
            // principal: a role deleted — or created again under the same name, which is a new
            // id behind the same ARN — takes the session with it.
            role_id: Some(role.id.clone()),
            ..sts_store::NewSession::new(
                identity,
                sts_store::SessionKind::AssumedRole,
                SESSION_SECONDS.min(role.max_session_duration),
            )
        },
    )
    .ok()?;
    // What the calls made under this credential carry beyond the request itself: the project
    // whose build is making them, recorded where the service serving one reads it. Best effort,
    // like every other shared directory in this tree — a call carrying no project key is
    // decided without it.
    remember_build_context(
        engine,
        &minted.credentials.access_key_id,
        project_arn,
        minted.session.expires_at,
        now,
    );
    Some(BuildRoleSession {
        access_key_id: minted.credentials.access_key_id,
        secret_access_key: minted.credentials.secret_access_key,
        session_token: minted.credentials.session_token,
    })
}

/// Record, under `access_key_id`, the condition context every call signed with that credential
/// carries: the project the build belongs to.
///
/// The record decides nothing past `expires_at`, which is the session's own expiry: a record
/// never outlives the credential a caller could present.
fn remember_build_context<Eng: Send + Sync + 'static>(
    engine: &Eng,
    access_key_id: &str,
    project_arn: &str,
    expires_at: SystemTime,
    now: SystemTime,
) {
    let Some(directory) = (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(
            ::engine::InMemoryEngine::state::<
                ::service_common::supplied_request_context::SuppliedRequestContexts,
            >,
        )
    else {
        return;
    };
    let remembered = directory.lock().remember(
        access_key_id,
        ::service_common::supplied_request_context::SuppliedContext {
            pairs: super::build_tools::build_request_context(project_arn),
            expires_at,
        },
        now,
    );
    if !remembered {
        ::tracing::debug!(
            %project_arn,
            "the shared request-context directory is full, so this build's calls carry no \
             project key"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A role held where IAM holds the account's roles — the record `iam:CreateRole` writes,
    /// planted through IAM's OWN state type and key rule rather than a second copy of it, with
    /// an inline policy when `states_permissions` so the account holds what the role may do.
    fn held(
        engine: &::engine::InMemoryEngine,
        role_name: &str,
        states_permissions: bool,
    ) -> String {
        let arn = format!(
            "arn:aws:iam::{}:role/{role_name}",
            ::engine::emulator_account_id()
        );
        let role = ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role {
            path: "/".to_string(),
            role_name: role_name.to_string(),
            role_id: format!("AROA{}", role_name.to_uppercase()),
            arn: arn.clone(),
            create_date: ::aws_smithy_types::DateTime::from_secs(0),
            assume_role_policy_document: None,
            description: None,
            max_session_duration: None,
            max_signin_session_duration: None,
            permissions_boundary: None,
            tags: None,
            role_last_used: None,
            source_role_template: None,
        };
        let iam = iam_store::service_state(engine).expect("the engine carries an IAM store");
        let mut held = iam.lock();
        held.roles.insert(iam_store::name_key(role_name), role);
        if states_permissions {
            held.role_inline_policies.insert(
                iam_store::name_key(role_name),
                [(
                    iam_store::name_key("build-permissions"),
                    iam_store::InlinePolicy {
                        policy_name: "build-permissions".to_string(),
                        policy_document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:PutObject","Resource":"*"}]}"#
                            .to_string(),
                    },
                )]
                .into_iter()
                .collect(),
            );
        }
        arn
    }

    /// RULE: a build's calls are signed with a session of its project's service role, which the
    /// token service resolves to the assumed-role session the build acts in, and carry the
    /// project that build belongs to in their request context — and nothing is minted where this
    /// emulator can establish nothing about the role.
    ///
    /// The rows differ along what the rule generalises over: a role this account holds policies
    /// for, one it holds no policy for, a role it holds no record of, a value that is no role
    /// ARN at all, and a build that names no role.
    #[test]
    fn a_builds_calls_are_signed_as_a_session_of_its_service_role() {
        let engine = ::engine::InMemoryEngine::new();
        let store = CredentialStore::default();
        let role_arn = held(&engine, "codebuild-session-probe", true);
        let bare_role_arn = held(&engine, "codebuild-session-bare", false);
        let build_id = "a-project:11111111-2222-3333-4444-555555555555";
        let project_arn = "arn:aws:codebuild:us-west-2:000000000000:project/a-project";
        let now = SystemTime::UNIX_EPOCH + ::std::time::Duration::from_secs(1_000_000);
        // (case, the role the build names, whether a session is minted for it)
        let rows: Vec<(&str, Option<String>, bool)> = vec![
            (
                "a role this account holds policies for",
                Some(role_arn.clone()),
                true,
            ),
            (
                "a role this account holds no policy for, which it can establish nothing about",
                Some(bare_role_arn),
                false,
            ),
            (
                "a role of another account, which this emulator holds no record of",
                Some("arn:aws:iam::123456789012:role/elsewhere".to_string()),
                false,
            ),
            ("a value that is no role ARN", Some("not-an-arn".to_string()), false),
            ("a build that names no role", None, false),
        ];
        for (case, named, mints) in rows {
            let minted = build_role_session(
                &engine,
                &store,
                named.as_deref(),
                build_id,
                project_arn,
                now,
            );
            assert_eq!(
                minted.is_some(),
                mints,
                "case {case:?}: expected a session to be minted={mints}, got {minted:?}"
            );
            let Some(session) = minted else {
                continue;
            };
            // The credential speaks for the session the build acts in, which is what every
            // service that authorizes one of its calls resolves it to.
            let registry =
                sts_store::service_state(&engine).expect("the engine carries a session registry");
            let resolved = registry
                .lock()
                .session(&session.access_key_id)
                .map(|held| held.identity.arn.clone());
            assert_eq!(
                resolved.as_deref(),
                super::super::role_session_arn(&role_arn, build_id).as_deref(),
                "case {case:?}: expected the credential to speak for the build's session, got \
                 {resolved:?}"
            );
            // And the calls made under it carry the project the build belongs to, which is what
            // a grant on the role scoped to that project is decided against.
            let directory = ::engine::InMemoryEngine::state::<
                ::service_common::supplied_request_context::SuppliedRequestContexts,
            >(&engine);
            let supplied = ::service_common::supplied_request_context::supplied_conditions(
                Some(&directory.lock()),
                &session.access_key_id,
                now,
            );
            assert_eq!(
                supplied,
                vec![(
                    "codebuild:projectArn".to_string(),
                    project_arn.to_string()
                )],
                "case {case:?}: expected the build's project in the supplied context, got \
                 {supplied:?}"
            );
        }
    }
}
