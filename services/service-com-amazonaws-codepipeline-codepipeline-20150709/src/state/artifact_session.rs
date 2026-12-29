// SPDX-License-Identifier: CC0-1.0

//! WHAT the temporary credentials a job worker is handed for the artifact store ARE: a
//! session SCOPED to the artifacts of the jobs it was vended for, so the worker reads and
//! writes exactly those objects with it and can do nothing else in that bucket.
//!
//! `JobData$artifactCredentials` is "an Amazon Web Services session credentials object"
//! whose credentials "are temporary credentials that are issued by Amazon Web Services
//! Secure Token Service (STS)" and "can be used to access input and output artifacts in the
//! S3 bucket used to store artifact for the pipeline" (the `AWSSessionCredentials` shape's
//! own documentation). What the credential is FOR is those artifacts: the artifact store is
//! shared by everything the pipeline's bucket holds — the source objects a client put there
//! among them — so a credential that could read any object of that bucket would hand the
//! worker the whole store rather than the artifacts of its job.
//!
//! The narrowing is a SESSION POLICY, the one mechanism AWS caps a vended session's
//! permissions with: "the resulting session's permissions are the intersection of the role's
//! identity-based policies and the session policies" (`AssumeRoleRequest$Policy`, the token
//! service's model). It is recorded on the session the token service holds, because the
//! service that MINTS a session is not the service that serves the calls made with it:
//! Amazon S3's own authorizer reads the scope off the session the presented access key id
//! names, so a read of an object outside the scope is refused THERE, by S3, in the sentence
//! IAM words for a request no session policy allows, while the artifact reads and writes the
//! job needs are served.
//!
//! The session stands on the account's own published credential, the identity every
//! credential this emulator did not mint for an IAM identity resolves to: that identity
//! carries no identity-based document, so what a request signed with the vended credential
//! may do is exactly what the scope below allows
//! (`sts_store::identity_is_account_credential`). Minting a bare credential instead — one
//! the token service holds no session for — hands out that unbounded identity with no scope
//! at all, which is what an artifact credential must not be.
//!
//! WHICH objects the scope names follows from the artifact store's own layout: an artifact
//! of one pipeline is written under the pipeline's folder and that artifact's folder inside
//! it, with a unique object name per production
//! ([`super::driver::artifact_key_prefix`]), so the scope names each artifact folder of the
//! artifacts the execution's worker jobs read and write — every object that artifact can be
//! written as, and no other object of the bucket. The KMS key the artifact store declares is
//! named beside them, because every object CodePipeline writes to the store is encrypted
//! server-side with KMS and a worker needs that key to read and write one — named by the KEY
//! the declaration's reference resolves to ([`ArtifactScope::with_key_resolved`]), since that
//! is the key the objects are encrypted under and the one an authorization decision about
//! them is taken against.
//!
//! LOCK ORDER: every function here reaches the token service's store, and holds no guard of
//! THIS service's store while it does, so it must be called with this service's guard given
//! up — the same discipline as this service's other reaches into another store.

use ::std::time::SystemTime;

use ::emulator_server::CredentialStore;
use ::serde_json::json;
use ::service_com_amazonaws_kms_trentservice::state as kms_store;
use ::service_com_amazonaws_s3_amazons3::state::object_arn;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;

use super::ComAmazonawsCodepipelineCodepipeline20150709State as State;

/// The policy language version the document below declares, which is the current one IAM
/// publishes ("2012-10-17 … the current version of the policy language", IAM User Guide,
/// *IAM JSON policy elements: Version*).
const POLICY_VERSION: &str = "2012-10-17";

/// The S3 actions a job worker performs on the artifacts of its job, and the only ones an
/// artifact credential is scoped to.
///
/// Reading an input artifact is `s3:GetObject`, and reading a NAMED version of one is
/// `s3:GetObjectVersion` — "if you include a `versionId` in your request header, you must
/// have the `s3:GetObjectVersion` permission" (`GetObject`'s own documentation) — while
/// writing an output artifact is `s3:PutObject` ("you must have the `s3:PutObject`
/// permission", `PutObject`'s own documentation). Those are the two things
/// `JobData$artifactCredentials` is documented for, "to access input and output artifacts":
/// nothing that lists the bucket, deletes an object or reads another object's bytes is among
/// them.
pub const ARTIFACT_OBJECT_ACTIONS: &[&str] =
    &["s3:GetObject", "s3:GetObjectVersion", "s3:PutObject"];

/// The KMS actions a job worker performs on the key the artifact store declares.
///
/// "CodePipeline uses server-side encryption with Amazon Web Services KMS" for the objects
/// of its artifact store, and an object encrypted under a KMS key is read and written
/// through that key: "if the object is encrypted with SSE-KMS, you must also have the
/// kms:GenerateDataKey and kms:Decrypt permissions" (`HeadObject`'s own documentation of the
/// permissions an SSE-KMS object's read needs). So a session that may read and write the
/// artifacts may use that one key for exactly those two operations.
pub const ARTIFACT_KEY_ACTIONS: &[&str] = &["kms:Decrypt", "kms:GenerateDataKey"];

/// WHAT one artifact-store session may touch: the bucket the execution's artifacts live in,
/// the key prefix of each artifact its worker jobs read or write, and the customer managed
/// key the store declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactScope {
    /// The artifact store's bucket, as the execution pinned it.
    pub bucket: String,
    /// The object-key prefix of each artifact in the scope, in declaration order: every
    /// object that artifact can be written as is under it
    /// ([`super::driver::artifact_key_prefix`]).
    pub key_prefixes: Vec<String>,
    /// The customer managed key the artifact store declares, where it declares one — the
    /// reference AS DECLARED until [`ArtifactScope::with_key_resolved`] settles which key
    /// it names.
    pub encryption_key: Option<String>,
}

impl ArtifactScope {
    /// The session policy a vend caps its credential with: an `Allow` of exactly the
    /// artifact actions ([`ARTIFACT_OBJECT_ACTIONS`]) on exactly the artifact objects of
    /// this scope, plus the two operations on the key those objects are encrypted through
    /// ([`ARTIFACT_KEY_ACTIONS`], named as [`ArtifactScope::with_key_resolved`] settles it),
    /// and nothing else.
    ///
    /// A session policy GRANTS nothing — it caps what the identity behind the credential may
    /// do — so the document needs no `Deny`: an action or a resource it says nothing about
    /// is withheld, which is what refuses a read of any other object of the artifact bucket
    /// while leaving the job's own artifacts served.
    #[must_use]
    pub fn session_policy(&self) -> String {
        // Every object that artifact can be written as. The key of a produced artifact is
        // its own folder in the artifact store plus a unique object name per production
        // ([`super::driver::artifact_key_prefix`]), and the session is minted before any one
        // production of it, so what the scope names is that artifact's objects rather than
        // the key one run happened to write.
        let objects: Vec<String> = self
            .key_prefixes
            .iter()
            .map(|prefix| object_arn(&self.bucket, &format!("{prefix}*")))
            .collect();
        let mut statements = vec![json!({
            "Effect": "Allow",
            "Action": ARTIFACT_OBJECT_ACTIONS,
            "Resource": objects,
        })];
        if let Some(key) = &self.encryption_key {
            statements.push(json!({
                "Effect": "Allow",
                "Action": ARTIFACT_KEY_ACTIONS,
                "Resource": [key],
            }));
        }
        json!({"Version": POLICY_VERSION, "Statement": statements}).to_string()
    }

    /// This scope with its artifact key named by the KEY the declaration's reference
    /// resolves to at `region`'s KMS endpoint, rather than by the reference as written.
    ///
    /// `EncryptionKey$id` is "the ID used to identify the key. For an Amazon Web Services KMS
    /// key, you can use the key ID, the key ARN, or the alias ARN", so a declaration names
    /// the artifact store's key in any of those forms — and every object of the store is then
    /// encrypted under the ONE key they all name, whose ARN is what the objects record and
    /// what every authorization decision about that key is taken against. A permission is
    /// granted on a RESOURCE, so the grant has to name that key: a reference that merely
    /// identifies it — a key id, an alias — matches no decision about the key itself, which
    /// would leave the worker unable to open the very artifacts the session is for.
    ///
    /// A reference KMS resolves no key for is left exactly as declared: there is no key for
    /// the grant to name, and an artifact that cannot be encrypted under the store's key is
    /// one no worker is handed anyway ([`super::driver`] takes the data key before any of a
    /// job's work is performed).
    ///
    /// LOCKING: [`key_arn`]'s — the KMS store's lock and no other, with this service's guard
    /// given up.
    #[must_use]
    pub fn with_key_resolved<Eng: Send + Sync + 'static>(
        &self,
        engine: &Eng,
        region: &str,
    ) -> Self {
        Self {
            encryption_key: self.encryption_key.as_ref().map(|reference| {
                key_arn(engine, region, reference).unwrap_or_else(|| reference.clone())
            }),
            bucket: self.bucket.clone(),
            key_prefixes: self.key_prefixes.clone(),
        }
    }
}

/// The ARN of the key `reference` names at `region`'s KMS endpoint, or `None` when that
/// endpoint resolves no key for it.
///
/// A key reference is not an identity: `alias/<name>`, an alias ARN, a key id and a key ARN
/// are four spellings, and only the last is the key itself. KMS resolves every one of them
/// to the ONE key it names ([`kms_store::ComAmazonawsKmsTrentserviceState::resolve`]), which
/// is why this asks that service rather than reading the reference here.
///
/// `None` covers an engine carrying no KMS store, a reference that endpoint holds no key
/// for, and one KMS declines before resolving anything.
///
/// LOCKING: this takes the KMS store's lock and no other, and is called with this service's
/// guard given up (see the module docs).
#[must_use]
fn key_arn<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    reference: &str,
) -> Option<String> {
    let kms = kms_store::service_state(engine)?;
    let held = kms.lock();
    match held.resolve(region, reference) {
        kms_store::KeyRef::Found(key) => Some(key.arn.clone()),
        kms_store::KeyRef::NotFound
        | kms_store::KeyRef::MalformedArn
        | kms_store::KeyRef::UnauthorizedAccount => None,
    }
}

/// What the workers of the execution `execution_id` may touch, or `None` when this store
/// holds no such execution and when the declaration it pinned hands no artifact-touching job
/// to a worker at all — in which case there is nothing to scope a session to, and so no
/// session to vend.
///
/// The artifacts are the ones of the actions this execution HANDS OVER — an action whose
/// `ActionOwner` is `Custom`, whose job a worker polls for, and one backed by a function
/// this service invokes with the job — because those are the actions whose work is performed
/// with these credentials. Both halves of each of them are in the scope, the artifacts it
/// reads and the ones it writes, exactly as `JobData` reports both to the worker.
#[must_use]
pub fn execution_scope(store: &State, execution_id: &str) -> Option<ArtifactScope> {
    let record = store.executions.get(execution_id)?;
    let pipeline = store.pipelines.get(&record.pipeline_name)?;
    let declaration = pipeline.declaration_at(Some(record.pipeline_version))?;
    let mut key_prefixes: Vec<String> = Vec::new();
    for action in declaration
        .stages
        .iter()
        .flat_map(|stage| stage.actions.iter())
        .filter(|action| super::jobs::is_handed_to_a_worker(action))
    {
        let inputs = action
            .input_artifacts
            .iter()
            .flatten()
            .map(|artifact| artifact.name.clone());
        let outputs = action
            .output_artifacts
            .iter()
            .flatten()
            .map(|artifact| artifact.name.clone());
        for name in inputs.chain(outputs) {
            let prefix = super::driver::artifact_key_prefix(&record.pipeline_name, &name);
            if !key_prefixes.contains(&prefix) {
                key_prefixes.push(prefix);
            }
        }
    }
    (!key_prefixes.is_empty()).then(|| ArtifactScope {
        bucket: record.artifact_bucket.clone(),
        key_prefixes,
        encryption_key: record.artifact_encryption_key.clone(),
    })
}

/// Vend a credential scoped to `scope`, for the execution `execution_id` whose artifacts it
/// is for.
///
/// `region` is the Region the artifact store's key is resolved at
/// ([`ArtifactScope::with_key_resolved`]), so the grant the session carries names the key the
/// artifacts are really encrypted under whatever form the declaration named it in.
///
/// `None` when no such session can be recorded at all — an engine carrying no token-service
/// store, or a bounded session registry with no room left. The caller then vends NOTHING: a
/// credential this emulator cannot scope is a credential that would act as the whole
/// account.
///
/// Call it with this service's guard given up (see the module docs).
#[must_use]
pub fn vend<Eng: Send + Sync + 'static>(
    engine: &Eng,
    store: &CredentialStore,
    now: SystemTime,
    region: &str,
    execution_id: &str,
    scope: &ArtifactScope,
) -> Option<crate::ops::types::AWSSessionCredentials> {
    let scope = scope.with_key_resolved(engine, region);
    let account = ::engine::emulator_account_id().to_string();
    // The principal the credential speaks for, which is what `sts:GetCallerIdentity` reports
    // for it and what a refusal of a request it signs names: a session of the account that
    // owns the pipeline, named by the execution whose artifacts it is for. It is no IAM
    // identity of the account and carries no document of its own, which is why the scope is
    // the whole of what it may do.
    let session_arn = sts_store::sts_arn(&account, &format!("federated-user/{execution_id}"));
    let identity = sts_store::Identity {
        user_id: format!("{account}:{execution_id}"),
        account,
        arn: session_arn,
    };
    let registry = sts_store::service_state(engine)?;
    let minted = {
        let mut held = registry.lock();
        sts_store::mint_session(
            engine,
            store,
            &mut held,
            now,
            sts_store::NewSession {
                // The artifacts-only cap, which is the whole point of the vend.
                policies: sts_store::SessionPolicies {
                    inline: Some(scope.session_policy()),
                    managed_arns: Vec::new(),
                    // The credential's permissions come from the scope and from nothing
                    // else: the identity it stands on bounds it with no document, so an
                    // empty scope would have to grant nothing rather than withhold nothing
                    // ([`sts_store::SessionPolicies::none_means_no_permissions`]).
                    none_means_no_permissions: true,
                    ..sts_store::SessionPolicies::default()
                },
                // The identity whose own policies the session's permissions are the
                // intersection with: the account's own published credential, which this
                // service hands the job over on the authority of.
                federating_user_arn: Some(sts_store::ambient_identity().arn),
                ..sts_store::NewSession::new(
                    identity,
                    sts_store::SessionKind::FederationToken,
                    // The session lasts as long as this service holds the credential for
                    // ([`super::ARTIFACT_CREDENTIAL_LIFETIME`]), so the two cannot disagree
                    // about when the worker's credential stops working.
                    i32::try_from(super::ARTIFACT_CREDENTIAL_LIFETIME.as_secs())
                        .unwrap_or(sts_store::VENDED_SESSION_DEFAULT_DURATION_SECONDS),
                )
            },
        )
        .ok()?
    };
    // Which CLASS of credential this vend minted, for the service that decides a request
    // signed with it: a federated-user credential, which may not call IAM at all
    // (`sts_store::publish_minted_credential`). The session registry's guard is given up
    // first, so no caller holds the IAM lock and the session lock at once.
    sts_store::publish_minted_credential(sts_store::iam_state(engine).as_ref(), &minted, now);
    Some(crate::ops::types::AWSSessionCredentials {
        access_key_id: minted.credentials.access_key_id,
        secret_access_key: minted.credentials.secret_access_key,
        session_token: minted.credentials.session_token,
    })
}

/// Give up an artifact credential this module vended, and the session it belongs to: the one
/// whose life the clock has ended, and one a call decided after minting that it cannot
/// record.
///
/// Both halves go together, so an access key id this emulator no longer honours neither
/// verifies nor resolves a principal. Call it with this service's guard given up (see the
/// module docs).
pub fn forget<Eng: Send + Sync + 'static>(
    engine: &Eng,
    store: &CredentialStore,
    access_key_id: &str,
) {
    match sts_store::service_state(engine) {
        Some(registry) => registry.lock().discard(access_key_id, store),
        None => {
            let _ = store.delete(access_key_id);
        }
    }
    // The account's audit view of its sessions names only sessions a caller holds, so a
    // credential that is withdrawn leaves no record of a session nobody can sign with.
    sts_store::forget_audited_session(engine, access_key_id);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scope over `prefixes` of `bucket`, with no declared key.
    fn scope(bucket: &str, prefixes: &[&str]) -> ArtifactScope {
        ArtifactScope {
            bucket: bucket.to_string(),
            key_prefixes: prefixes.iter().map(|prefix| (*prefix).to_string()).collect(),
            encryption_key: None,
        }
    }

    /// RULE: the document allows the artifact actions on every object of each artifact
    /// folder in the scope and names nothing else — whatever the number of artifacts and
    /// whether the store declares a key.
    ///
    /// The rows differ along what the rule generalises over: how many artifacts the scope
    /// holds and whether a customer managed key is declared beside them.
    #[test]
    fn the_scope_allows_the_artifact_actions_on_the_artifacts_it_was_written_for() {
        let rows: [(&str, ArtifactScope); 3] = [
            (
                "one artifact, no declared key",
                scope("pipeline-store", &["release/Payload/"]),
            ),
            (
                "two artifacts, no declared key",
                scope("pipeline-store", &["release/Payload/", "release/Built/"]),
            ),
            (
                "one artifact, a customer managed key",
                ArtifactScope {
                    encryption_key: Some(::engine::emulator_arn("kms", "us-east-1", "key/abcd")),
                    ..scope("pipeline-store", &["release/Payload/"])
                },
            ),
        ];
        for (case, scope) in rows {
            let document = scope.session_policy();
            for action in ARTIFACT_OBJECT_ACTIONS {
                assert!(
                    document.contains(&format!("\"{action}\"")),
                    "case {case:?}: expected the scope to allow {action}, got {document}"
                );
            }
            for withheld in ["s3:ListBucket", "s3:DeleteObject", "s3:GetBucketPolicy"] {
                assert!(
                    !document.contains(&format!("\"{withheld}\"")),
                    "case {case:?}: expected the scope to withhold {withheld}, got {document}"
                );
            }
            for prefix in &scope.key_prefixes {
                assert!(
                    document.contains(&format!(
                        "\"arn:aws:s3:::{}/{prefix}*\"",
                        scope.bucket
                    )),
                    "case {case:?}: expected the scope to name every object of {prefix}, got \
                     {document}"
                );
            }
            let names_key = scope
                .encryption_key
                .as_ref()
                .is_some_and(|key| document.contains(key.as_str()));
            assert_eq!(
                names_key,
                scope.encryption_key.is_some(),
                "case {case:?}: the declared key is named exactly where one is declared, got \
                 {document}"
            );
            for action in ARTIFACT_KEY_ACTIONS {
                assert_eq!(
                    document.contains(&format!("\"{action}\"")),
                    scope.encryption_key.is_some(),
                    "case {case:?}: {action} is allowed exactly where a key is declared, got \
                     {document}"
                );
            }
        }
    }
}
