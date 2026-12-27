// SPDX-License-Identifier: CC0-1.0

//! WHO a git request speaks for, and whether that principal may read from or write
//! to the repository it addressed — the decision the git transport takes on every
//! authorization step of a fetch and of a push.
//!
//! CodeCommit's git transport is not an anonymous one: every request to it is made
//! with HTTPS git credentials, and what the principal behind them may do is decided
//! by IAM. The two actions are `codecommit:GitPull` (a fetch or clone) and
//! `codecommit:GitPush` (a push), and a push is decided PER REFERENCE: the
//! `codecommit:References` condition key carries the fully qualified name of the ref
//! an update names, which is what makes a `Deny` on `codecommit:GitPush` scoped to
//! one ref the only branch protection the service has.
//!
//! A push is authorized in more than one STEP, and they do not all carry a
//! reference. The ref advertisement a push begins with names none — the client has
//! not said what it intends to update yet — so that step is decided with NO value
//! for `codecommit:References`, while each ref update command of the pack request is
//! decided with its own. That is why a `Deny` on `codecommit:GitPush` has to carry
//! the guard `Null: {"codecommit:References": "false"}`: without it, the
//! `StringEqualsIfExists` clause that scopes the deny to one ref holds on the
//! keyless step too, and the deny widens from that ref to the whole repository. The
//! steps are evaluated here exactly as they arrive, so that guard behaves here as it
//! does on AWS rather than being an artifact of evaluating the condition once with a
//! ref in hand.
//!
//! The three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the credential the request PRESENTED speaks for. A git
//!    client presents it as HTTP Basic credentials, whose user name is what the two
//!    documented ways of getting CodeCommit git credentials produce: the
//!    `aws codecommit credential-helper` writes the caller's access key id (with its
//!    session token after a `%`), and an IAM service-specific credential for
//!    `codecommit.amazonaws.com` is a generated `ServiceUserName`. Both are resolved
//!    through the stores that MINTED them — the STS session registry and the IAM
//!    account — so the principal a refusal is decided for is the one the caller
//!    reads back for its own credentials, and a credential NO store of this emulator
//!    holds speaks for nobody at all.
//! 2. **what it may do** — the identity-based policy documents in force on that
//!    principal and the permissions boundary that caps them, read through the IAM
//!    service's OWN accessors, where the collection rule lives.
//! 3. **the decision** — [`::service_common::iam_authorization`], the one shared
//!    evaluation of those documents against `(action, resource)` and the condition
//!    context, so this transport and every signed call of this service answer alike.
//!
//! Only the store LOOKUPS live here; neither the collection nor the decision does.
//! They stay in this service crate because the IAM service crate depends on
//! `service-common`, so the shared crate cannot read IAM's store without a
//! dependency cycle — the same reason every other service that decides this keeps
//! its lookups beside its own state.
//!
//! The PASSWORD is verified wherever the store that minted the credential kept
//! something to verify it against. An IAM service-specific credential for this service
//! is a (`ServiceUserName`, `ServicePassword`) pair, and the user name is not the
//! secret — `ListServiceSpecificCredentials` reports it — so the password is the whole
//! proof: the account keeps the VERIFIER of the password it minted, and this transport
//! asks the account whether the pair a request presented is one it issued. A pair whose
//! password does not verify, and a credential no store holds a record of (one deleted,
//! one made inactive, one nothing ever minted), identify nobody: they resolve to no
//! principal, which the transport answers with the same challenge a request presenting
//! NO credential gets ([`crate::service::git_http`]), as the service it emulates answers
//! one. The ambient principal — the account's own credential, which holds no IAM
//! policies — belongs to the access key id this emulator PUBLISHED for itself and to no
//! other presented value.
//!
//! What a credential presented as a SigV4 access key id proves is its IDENTITY and not
//! its signature: the secret half of an access key or a session is held by the
//! emulator's credential store, which hands a secret back to nobody, and the signature
//! the credential helper writes is over a canonical request of its own rather than over
//! this HTTP request, so there is nothing here to recompute it with. Such a credential
//! is therefore resolved only to the principal the registry that minted it names, and
//! an access key id no registry holds is refused like any other credential this
//! emulator never issued.
//!
//! The decision is taken with no guard of this service's own store held, and it
//! writes to neither store it reads.

use std::collections::BTreeMap;
use std::time::SystemTime;

use ::base64::Engine as _;
use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};

/// The IAM action a fetch or clone is performed under: "GitPull — Grants permission
/// to pull information from an CodeCommit repository" (IAM Service Authorization
/// Reference, Actions defined by AWS CodeCommit).
pub const GIT_PULL_ACTION: &str = "codecommit:GitPull";

/// The IAM action a push is performed under: "GitPush — Grants permission to push
/// information to an CodeCommit repository" (same reference).
pub const GIT_PUSH_ACTION: &str = "codecommit:GitPush";

/// The condition key a git authorization step carries the fully qualified name of
/// the reference it is about in: "codecommit:References — Filters access by Git
/// reference to specified AWS CodeCommit actions" (same reference). A step that is
/// about no particular reference carries no value for it.
pub const REFERENCES_KEY: &str = "codecommit:References";

/// What a push to one reference is refused with when the policies in force do not
/// permit `codecommit:GitPush` for it: the sentence CodeCommit's receive-pack
/// reports, which a git client prints as the reason beside
/// `! [remote rejected] <ref>`.
///
/// The refusal of a whole REQUEST — the advertisement a fetch or a push begins with, and
/// a fetch's own pack request — is an HTTP answer rather than a per-reference verdict,
/// and carries IAM's own sentence in the AWS error document a CodeCommit client parses
/// ([`crate::service::git_http`]).
pub const NO_PERMISSION_TO_PUSH_REFERENCE: &str =
    "You don't have permission to push changes to this branch.";

/// The separator the CodeCommit credential helper writes between the access key id
/// and the session token of the credential it signs with, which is how a temporary
/// credential travels in one user-name field.
const SESSION_TOKEN_SEPARATOR: char = '%';

/// The service principal an IAM service-specific credential for this service's git
/// transport is created for: `CreateServiceSpecificCredential`'s own
/// `ServiceName` for CodeCommit git credentials.
const GIT_CREDENTIAL_SERVICE: &str = "codecommit.amazonaws.com";

/// The identity-based policies in force on one principal, and what they decide.
///
/// A snapshot, so the IAM store is read once per request and every step decided for
/// that request — each reference of a push, each repository of a batch — is decided
/// without reaching a store again. It is shared with the API face of this service
/// ([`crate::service::identity_authorization`]), so a signed call and a git request
/// made by one principal are decided from one reading of its policies.
#[derive(Debug, Clone, Default)]
pub struct IdentityPolicies {
    /// The identity-based policy documents in force on the principal.
    documents: Vec<String>,
    /// The permissions boundary in force on it, when it carries one whose document
    /// this emulator holds.
    boundary: Option<String>,
    /// Set when nothing the identity-based decision can read bounds this caller: the
    /// account's own credential, which holds no IAM policies, or a principal
    /// carrying an attachment whose document this emulator does not hold (an entry
    /// of AWS's own catalog). Refusing on evidence this emulator does not have would
    /// deny access AWS permits.
    unbounded: bool,
}

impl IdentityPolicies {
    /// The policies of a principal `documents` are the whole identity-based standing
    /// of: nothing further bounds it and nothing lifts its default deny.
    #[must_use]
    pub fn of_documents(documents: Vec<String>) -> Self {
        Self {
            documents,
            boundary: None,
            unbounded: false,
        }
    }

    /// The standing of a caller nothing identity-based bounds (see [`Self::unbounded`]).
    #[must_use]
    pub fn unbounded() -> Self {
        Self {
            unbounded: true,
            ..Self::default()
        }
    }

    /// Whether these policies permit `request`, and WHICH of IAM's rules refused it
    /// when they do not — the one evaluation both faces of this service read.
    ///
    /// IAM's order: an explicit `Deny` in a document that CAN be read refuses the
    /// request whatever else the principal carries; otherwise a grant is needed, which
    /// a caller this gate does not bound has by definition; and a grant is capped by
    /// the permissions boundary, since "a permissions boundary sets the maximum
    /// permissions that an identity-based policy can grant".
    ///
    /// `action` is the request's own action, named in the refusal's reason clause.
    pub fn decide(&self, action: &str, request: &iam::Request<'_>) -> Result<(), String> {
        let said = iam::identity_decision(&self.documents, request);
        if said == Decision::Denied {
            return Err(iam::IDENTITY_POLICY_EXPLICIT_DENY.to_string());
        }
        if !(iam::is_allowed(said, Decision::NotStated) || self.unbounded) {
            return Err(iam::no_identity_policy_allows(action));
        }
        match &self.boundary {
            None => Ok(()),
            Some(boundary) => {
                match iam::identity_decision(::std::slice::from_ref(boundary), request) {
                    Decision::Allowed => Ok(()),
                    // An explicit deny is a fact about the boundary document, so the
                    // refusal names it; a boundary that merely states nothing withheld
                    // the grant the identity-based policies gave.
                    Decision::Denied => Err(iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY.to_string()),
                    Decision::NotStated => Err(iam::no_permissions_boundary_allows(action)),
                }
            }
        }
    }

    /// Read what the IAM identity `identity_arn` names may do, through the IAM
    /// service's OWN accessors: the documents in force on it, whether it carries an
    /// attachment whose document this emulator cannot read, and the boundary that
    /// caps it.
    ///
    /// `false` when the account holds no such identity at all, which is not the same as
    /// an identity carrying no policy: there is nothing to read rather than nothing
    /// granted (see [`policies_of_identity`]).
    fn read_policies_of(
        &mut self,
        store: &iam_store::ComAmazonawsIamAwsidentitymanagementv20100508State,
        identity_arn: &str,
    ) -> bool {
        let Some(policies) = store.principal_policies(identity_arn) else {
            return false;
        };
        self.documents = policies.documents;
        // An attachment the collection resolved no document for is an entry of
        // AWS's own catalog this emulator does not carry: a grant it cannot
        // read.
        self.unbounded = self.unbounded || !policies.uncarried.is_empty();
        self.boundary = store.permissions_boundary_document(identity_arn);
        true
    }
}

/// The policies in force on the identity `identity_arn` names, read from an IAM account
/// this caller already holds the guard of.
///
/// Which IAM entity holds them is read through the tree's shared readings of a principal
/// ARN: an assumed-role session's permissions are the ROLE's, held under the ARN the
/// account holds the role by — which carries its PATH, where the session ARN does not —
/// and an IAM user's are its own.
///
/// Nothing identity-based bounds a caller the account holds NO RECORD of: the account's
/// own published credential, which names no IAM identity of the account, and a principal
/// whose role or user record this emulator does not hold. That is the same reading as an
/// attachment whose document cannot be read — this gate refuses on the evidence the
/// account HOLDS, never on its absence — while an identity the account DOES hold is
/// judged on its documents, so one carrying no policy at all falls to IAM's default
/// deny.
fn policies_of_identity(
    store: &iam_store::ComAmazonawsIamAwsidentitymanagementv20100508State,
    identity_arn: &str,
) -> IdentityPolicies {
    let held_under = if let Some(role_name) =
        ::service_common::iam_role::assumed_role_session_role_name(identity_arn)
    {
        store
            .roles
            .get(&iam_store::name_key(role_name))
            .map(|held| held.arn.clone())
    } else if ::service_common::iam_role::user_name(identity_arn).is_some() {
        Some(identity_arn.to_string())
    } else {
        None
    };
    let mut policies = IdentityPolicies::default();
    match held_under {
        Some(held_under) if policies.read_policies_of(store, &held_under) => policies,
        _ => IdentityPolicies::unbounded(),
    }
}

/// The policies in force on the IAM identity `identity_arn` names, read from the IAM
/// store on `engine`: the one place this crate resolves a principal ARN to what it may
/// do, so the API gate and the git transport cannot read one principal differently.
pub fn policies_in_force_on<Eng: Send + Sync + 'static>(
    engine: &Eng,
    identity_arn: &str,
) -> IdentityPolicies {
    let Some(iam) = iam_store::service_state(engine) else {
        // No IAM store on this engine: no principal of it could carry a policy, so
        // nothing identity-based bounds this caller.
        return IdentityPolicies::unbounded();
    };
    let store = iam.lock();
    policies_of_identity(&store, identity_arn)
}

/// The principal a git request speaks for, with everything its decision is made
/// from: a snapshot, so the IAM store is read once per request and the per-reference
/// steps are decided without reaching a store again.
#[derive(Debug, Clone, Default)]
pub struct GitPrincipal {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it for the credential
    /// that was presented. Recorded on the audit line of a refusal.
    pub arn: String,
    /// What the policies in force on it decide.
    policies: IdentityPolicies,
}

impl GitPrincipal {
    /// Whether the policies in force permit `action` on the repository `resource`
    /// for the authorization step about `reference` — `None` for a step that is
    /// about no particular reference — with `tags` the tags that repository carries
    /// at request time.
    pub fn permits(
        &self,
        action: &str,
        resource: &str,
        reference: Option<&str>,
        tags: &BTreeMap<String, String>,
    ) -> bool {
        self.decide(action, resource, reference, tags).is_ok()
    }

    /// The same decision with its reason: `Err` carries the clause naming which of
    /// IAM's rules refused the step, which is what the refusal's sentence closes with.
    ///
    /// The condition context is this service's one context
    /// ([`crate::service::condition_context`]): the repository's tags as they stand, and
    /// [`REFERENCES_KEY`] declared whether or not this step carries a value for it, which
    /// is what makes IAM's `IfExists` and `Null` readings of it decidable — absence means
    /// the step carries no reference, not that the key is unknown here.
    pub fn decide(
        &self,
        action: &str,
        resource: &str,
        reference: Option<&str>,
        tags: &BTreeMap<String, String>,
    ) -> Result<(), String> {
        let context =
            crate::service::condition_context::ConditionContext::new(Some(tags), reference);
        self.policies
            .decide(action, &context.request(action, resource))
    }
}

/// The principal the credentials a git request PRESENTED speak for, or `None` for a
/// request this transport can authenticate nobody for: one that presented no credential
/// at all, and one whose credential no store of this emulator holds or whose password
/// does not verify against what the store that minted it kept. Each of those is
/// answered with a challenge rather than with a decision.
pub fn presented_principal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    authorization: Option<&str>,
) -> Option<GitPrincipal> {
    let presented = presented_credential(authorization?)?;
    principal_of(engine, &presented)
}

/// The credential a git request presents: the id it NAMES, and the secret half it
/// offers as proof of holding it.
#[derive(Clone)]
struct PresentedCredential {
    /// The id, as the two clients of this transport present one: the user name of HTTP
    /// Basic credentials (a git client), or the access key id in the credential scope of
    /// a SigV4 signature (an SDK or a test driving the same endpoint).
    id: String,
    /// The password of HTTP Basic credentials — the `ServicePassword` of a git
    /// credential, or the signature the CodeCommit credential helper writes for a
    /// caller's access key. `None` for a request that presents a SigV4 `Authorization`
    /// header instead, which names a credential and carries no password.
    secret: Option<String>,
}

/// Prints the id and whether a secret was presented, never the secret: this type holds
/// the password a request offered, so a formatter of it must not be able to put that
/// password anywhere a value of it can be read back.
impl std::fmt::Debug for PresentedCredential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PresentedCredential")
            .field("id", &self.id)
            .field("presented_a_secret", &self.secret.is_some())
            .finish()
    }
}

/// The credential a git request presents, or `None` when the header carries neither
/// form, which is a request that identifies nobody.
fn presented_credential(authorization: &str) -> Option<PresentedCredential> {
    let value = authorization.trim();
    if let Some((scheme, rest)) = value.split_once(' ') {
        if scheme.eq_ignore_ascii_case("basic") {
            return basic_credential(rest.trim());
        }
    }
    sigv4_access_key_id(value).map(|id| PresentedCredential { id, secret: None })
}

/// The HTTP Basic credentials a git client presents, with the session token the
/// CodeCommit credential helper appends to an access key id removed: `user:password`
/// base64-encoded is what the scheme carries, and the helper writes
/// `<access key id>%<session token>` as the user.
fn basic_credential(encoded: &str) -> Option<PresentedCredential> {
    let decoded = ::base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()?;
    let text = String::from_utf8(decoded).ok()?;
    let (user, secret) = match text.split_once(':') {
        Some((user, secret)) => (user, Some(secret.to_string())),
        // A value carrying no separator presents a user name and no password at all,
        // which proves nothing about any credential that has one.
        None => (text.as_str(), None),
    };
    let user = user
        .split_once(SESSION_TOKEN_SEPARATOR)
        .map_or(user, |(id, _)| id);
    (!user.is_empty()).then(|| PresentedCredential {
        id: user.to_string(),
        secret,
    })
}

/// The access key id a SigV4 `Authorization` header names, read by the CORE's own
/// reader of that field rather than by a second parse of it, so this transport and
/// the framework resolve one header alike. `None` for a header that names none.
fn sigv4_access_key_id(authorization: &str) -> Option<String> {
    let value = ::http::HeaderValue::from_str(authorization).ok()?;
    let mut headers = ::http::HeaderMap::new();
    headers.insert(::http::header::AUTHORIZATION, value);
    let access_key_id = ::engine::extract_akid(&headers);
    // What the core's reader answers for a header it could not read at all.
    (access_key_id != "default").then_some(access_key_id)
}

/// The principal the presented credential speaks for, and the documents in force on
/// it, or `None` when this emulator issued no such credential.
///
/// Resolved in the order the credential forms are minted in: a session of one of the
/// account's roles (the STS registry `sts:AssumeRole` writes), an IAM user's own
/// long-term access key (the map `iam:GetUser` resolves a caller through), and an
/// IAM service-specific credential's generated user name together with the password
/// minted for it (the registry `CreateServiceSpecificCredential` writes). The access
/// key id this emulator published for itself resolves to the account's own published
/// credential, which holds no identity-based policies — the position AWS account root
/// credentials are in. Anything else is a credential this account never issued.
fn principal_of<Eng: Send + Sync + 'static>(
    engine: &Eng,
    presented: &PresentedCredential,
) -> Option<GitPrincipal> {
    let now = SystemTime::now();
    let session = sts_store::service_state(engine).and_then(|sts| {
        let store = sts.lock();
        let session = store.session(&presented.id)?;
        // An expired session credential speaks for nobody: it carries no document,
        // so every step it asks for is refused, and the refusal still names what was
        // presented rather than a blank principal.
        Some((session.identity.arn.clone(), session.is_expired(now)))
    });
    if let Some((arn, true)) = session {
        return Some(GitPrincipal {
            arn: format!("an expired session credential ({arn})"),
            ..GitPrincipal::default()
        });
    }
    let Some(iam) = iam_store::service_state(engine) else {
        // No IAM store on this engine: it holds no credential record for anything to
        // be resolved through, and no principal of it could carry a policy — so only a
        // session the STS registry itself named speaks for anybody here.
        return session.map(|(arn, _)| GitPrincipal {
            arn,
            policies: IdentityPolicies::unbounded(),
        });
    };
    let store = iam.lock();
    let mut principal = match session {
        Some((arn, _)) => GitPrincipal {
            arn,
            ..GitPrincipal::default()
        },
        None => long_term_principal(&store, presented, now)?,
    };
    // What the principal may do is read in the ONE place this crate reads it, so a git
    // request and a signed call by the same principal are decided from one reading.
    principal.policies = policies_of_identity(&store, &principal.arn);
    Some(principal)
}

/// The principal a credential that names no STS session speaks for: the IAM user that
/// holds the long-term access key, the user that holds the service-specific git
/// credential the presented user name and password are one issued pair of, or the
/// account's own published credential when the presented id is the access key id this
/// emulator published for itself.
///
/// `None` for everything else — a user name the account holds no credential for, a
/// credential it no longer holds, and a right user name with a wrong password — because
/// none of those is a credential this account issued, and a credential it did not issue
/// identifies nobody to decide anything for.
fn long_term_principal(
    store: &iam_store::ComAmazonawsIamAwsidentitymanagementv20100508State,
    presented: &PresentedCredential,
    now: SystemTime,
) -> Option<GitPrincipal> {
    if let Some(user) = store
        .access_keys
        .get(&presented.id)
        .and_then(|record| store.users.get(&record.user_key))
    {
        return Some(GitPrincipal {
            arn: user.arn.clone(),
            ..GitPrincipal::default()
        });
    }
    if let Some(user) = git_credential_holder(store, presented, now) {
        return Some(GitPrincipal {
            arn: user,
            ..GitPrincipal::default()
        });
    }
    if published_by_this_emulator(&presented.id) {
        // The account's own published credential: the account holds that user, and what
        // it may do is read with every other principal's — nothing identity-based
        // restricts it, which is the position AWS account root credentials are in.
        return Some(GitPrincipal {
            arn: ::service_common::caller_principal::ambient_user_arn(),
            ..GitPrincipal::default()
        });
    }
    None
}

/// The ARN of the IAM user that holds the ACTIVE service-specific credential for this
/// service whose generated user name and password are the pair `presented` offers, or
/// `None` when the account issued no such pair.
///
/// The question is the ACCOUNT's, asked through its own accessor: the account keeps the
/// verifier of every `ServicePassword` it minted, and nothing else in this emulator can
/// say whether a password is one it issued. A request presenting no password at all
/// offers no proof of such a credential, so it is not one.
fn git_credential_holder(
    store: &iam_store::ComAmazonawsIamAwsidentitymanagementv20100508State,
    presented: &PresentedCredential,
    now: SystemTime,
) -> Option<String> {
    let secret = presented.secret.as_deref()?;
    let held = store.service_specific_credential_for_user_name(
        GIT_CREDENTIAL_SERVICE,
        &presented.id,
        secret,
        unix_seconds(now),
    )?;
    let user = store.users.get(&iam_store::name_key(&held.user_name))?;
    Some(user.arn.clone())
}

/// Whether `presented` is the access key id this emulator PUBLISHED for itself: the
/// credential a caller is handed at start, which this emulator mints and nothing else
/// holds a record of.
///
/// Asked of the IAM account's OWN reading of that question
/// (`iam_store::authorization::caller_identity::is_published`), which is the same one its
/// handlers resolve a nameless caller through, so this transport and that account cannot
/// disagree about which presented id is the account's own credential.
///
/// `false` when this emulator published none — authentication off, so nothing was minted
/// — and then nothing reaches the ambient principal this way: a git client must present
/// a credential the ACCOUNT holds, which for this transport is a service-specific
/// credential of an IAM user.
fn published_by_this_emulator(presented: &str) -> bool {
    iam_store::authorization::caller_identity::is_published(presented)
}

/// `now` as whole seconds since the epoch, the unit the IAM account counts a
/// credential's expiry in.
fn unix_seconds(now: SystemTime) -> i64 {
    now.duration_since(SystemTime::UNIX_EPOCH)
        .ok()
        .and_then(|since| i64::try_from(since.as_secs()).ok())
        .unwrap_or_default()
}
