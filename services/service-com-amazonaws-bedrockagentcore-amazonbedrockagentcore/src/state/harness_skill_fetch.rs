// SPDX-License-Identifier: CC0-1.0

//! The SKILLS a harness invocation runs with: where each one keeps its instructions, whether
//! the harness's execution role may fetch them, and what was fetched.
//!
//! A skill is "a skill available to the agent", and `HarnessSkill` is a union of the four
//! places one keeps its instructions — a filesystem path of the runtime, an Amazon S3 URI, a
//! git repository, and the skills baked into the runtime itself (source:
//! `smithy_query(query="shape", shape="HarnessSkill,HarnessSkillS3Source")`). Exactly one of
//! them is somewhere this emulator reaches: the object store it holds itself. A skill stored
//! there is therefore FETCHED before the agent loop runs, and the instructions it holds go into
//! the prompt the turn is composed over, so a harness configured with a skill runs with what
//! that skill says rather than with a member nothing read. A skill naming any of the other
//! three is read and left unfetched: nothing here opens a git connection or reaches a
//! filesystem of a runtime that does not exist, so no instruction is invented for one.
//!
//! A fetch is carried out BY THE RUNTIME rather than by the caller, so what it read is reported
//! to the caller as the result of the load it made ([`super::skills_tool_runs`]): the fetch
//! answers [`FetchedSkill`], which keeps each document beside the URI it was read from, and the
//! documents of one skill are the content of the one result that skill's load is reported with.
//!
//! The fetch is made WITH THE HARNESS'S EXECUTION ROLE — "the IAM role that provides
//! permissions for the harness to access Amazon Web Services services" — so the permissions in
//! force on that role decide whether the agent gets the skill at all. A skill's URI names a
//! PREFIX, so the fetch makes two kinds of Amazon S3 call and each one is decided for the role it
//! is made as: the LISTING of the objects under the prefix ([`SKILL_LIST_ACTION`], the permission
//! `ListObjectsV2` names) and then the READ of each object it reported ([`SKILL_READ_ACTION`]).
//! The decision is the tree's ONE reading of an Amazon S3 call made under a caller-supplied role
//! ([`::service_common::s3_object_authorization`]): the role's own documents are decided by the
//! service that HOLDS them and the bucket's policy by that crate's one evaluation of a policy
//! document, weighed together the way IAM weighs them within one account. A call those documents
//! do not allow is NOT made and the invocation is refused — an agent must not run instructions it
//! had no permission to fetch — rather than served a turn composed as if the skill had been read.
//!
//! What such a refusal SAYS is the error Amazon S3 itself answers the refused call with, relayed
//! as the runtime's own client received it ([`withheld`]): the operation that was called, the
//! code it answered and S3's own sentence naming the principal, the action and the resource. A
//! runtime that substituted a sentence of its own would tell a client that something was denied
//! without saying which principal was refused which action on which resource, which is the whole
//! content of an authorization failure.
//!
//! Only what was ANSWERED withholds a fetch. A harness whose execution role this emulator's IAM
//! holds nothing under, a bucket with no policy and an emulator with no IAM to ask establish
//! NOTHING, so the fetch stands: such a role is routinely provisioned out of band, and refusing
//! on evidence this emulator does not have would refuse an invocation AWS serves.
//!
//! The hop is the one in-process Amazon S3 client every emulated service reads an object
//! through ([`::service_common::s3_client`]): no socket is opened and no name is resolved.
//!
//! What one invocation may spend on this is bounded in every direction
//! ([`MAX_SKILLS_FETCHED`], [`MAX_SKILL_OBJECTS`], [`MAX_SKILL_OBJECT_BYTES`],
//! [`MAX_SKILL_BYTES`]), because the URIs, the objects under them and their sizes are all the
//! caller's own.
//!
//! Nothing here holds a store guard: every question is awaited.

use ::service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as control_plane;

/// Amazon S3's own read of one object, which is the call fetching a skill makes of each object
/// under its URI, and so the action each read is decided for. It is the permission `GetObject`
/// itself names ("you must have the `s3:GetObject` permission for this operation").
const SKILL_READ_ACTION: &str = "s3:GetObject";

/// The Amazon S3 operation that read is, as a refusal of it names the call.
const SKILL_READ_OPERATION: &str = "GetObject";

/// Amazon S3's own listing of the objects under a prefix, which is the call a fetch of a skill's
/// URI makes FIRST, and so the action that listing is decided for. It is the permission
/// `ListObjectsV2` itself names ("you must have READ access to the bucket", granted by
/// `s3:ListBucket`), and it is a permission on the BUCKET rather than on any object under it.
const SKILL_LIST_ACTION: &str = "s3:ListBucket";

/// The Amazon S3 operation that listing is, as a refusal of it names the call: the current list
/// operation of the object store's API (`ListObjectsV2`).
const SKILL_LIST_OPERATION: &str = "ListObjectsV2";

/// The code Amazon S3 answers a call the permissions in force do not allow with, which a relayed
/// refusal carries (`::service_common::s3_object_read::OBJECT_DENIED_CODES` reads the same code
/// off an answer).
const ACCESS_DENIED_CODE: &str = "AccessDenied";

/// The name of the session the runtime opens of the harness's execution role to fetch a skill:
/// what the principal of such a call is named by, which is what a refusal of it blames.
///
/// A role is never acted as directly — a service that assumes one makes its calls as a SESSION
/// of it ([`::service_common::iam_role::assumed_role_session_arn`]) — so the identity a refused
/// fetch names is that session. The name is fixed, so the principal in such a refusal states
/// that the call came from a harness fetching its skills rather than from anything else the role
/// is assumed for.
const FETCH_SESSION_NAME: &str = "harness-skill-fetch";

/// The partition an Amazon S3 ARN of a skill's object carries when the harness's execution role
/// names none this emulator can read.
const DEFAULT_PARTITION: &str = "aws";

/// How many of an invocation's skills are fetched.
pub const MAX_SKILLS_FETCHED: usize = 16;

/// How many objects under ONE skill's URI are fetched.
pub const MAX_SKILL_OBJECTS: usize = 32;

/// How many bytes of ONE of those objects are read.
pub const MAX_SKILL_OBJECT_BYTES: usize = 256 * 1024;

/// How many bytes of skill instructions one invocation holds in total.
pub const MAX_SKILL_BYTES: usize = 1024 * 1024;

/// Where one configured skill keeps its instructions, read off either the invocation or the
/// stored harness and normalised to the one thing a fetch needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfiguredSkill {
    /// The skill's instructions stand in Amazon S3, under this `s3://bucket/prefix` URI.
    ObjectStore(String),
    /// The skill names somewhere this emulator does not reach: a filesystem path of the
    /// runtime, a git repository, or the skills baked into the runtime.
    Unreachable,
}

impl ConfiguredSkill {
    /// The skills a STORED HARNESS is configured with, in the order it holds them. The control
    /// plane declares the same four sources for its own copy of the shape, so the two readings
    /// agree member for member.
    pub fn of_harness(
        skills: &[control_plane::ops::types_local::harness_types::HarnessSkill],
    ) -> Vec<Self> {
        use control_plane::ops::types_local::harness_types::HarnessSkill as Configured;
        skills
            .iter()
            .map(|skill| match skill {
                Configured::S3(source) => Self::ObjectStore(source.uri.clone()),
                Configured::Path(_) | Configured::Git(_) | Configured::awsSkills(_) => {
                    Self::Unreachable
                }
            })
            .collect()
    }

    /// The skills an INVOCATION declared. `InvokeHarnessRequest$skills` "overrides the harness
    /// default", so an invocation that declares skills runs with exactly these.
    pub fn of_request(skills: &[crate::ops::types::HarnessSkill]) -> Vec<Self> {
        use crate::ops::types::HarnessSkill as Declared;
        skills
            .iter()
            .map(|skill| match skill {
                Declared::S3(source) => Self::ObjectStore(source.uri.clone()),
                Declared::Path(_) | Declared::Git(_) | Declared::awsSkills(_) => Self::Unreachable,
            })
            .collect()
    }
}

/// One skill the fetch really READ, and the documents that stood under its URI.
///
/// What one of them says is instruction the agent runs with, so it stands in the prompt the turn
/// is composed over; the documents are kept beside the URI they were read from because the load
/// of a skill is also REPORTED to the caller, under the URI it was asked for
/// ([`super::skills_tool_runs`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchedSkill {
    /// The `s3://bucket/prefix` URI the skill is configured with, which is what the load of it
    /// was asked for.
    pub uri: String,
    /// The text of each object the fetch read under that URI, in the order the listing reported
    /// them. Never empty: a URI nothing was read under is no fetched skill.
    pub documents: Vec<String>,
}

/// Why an invocation cannot be served: the permissions in force on the harness's execution role
/// withhold a skill it is configured with, so the agent would be running instructions it had no
/// permission to fetch.
///
/// Carries the whole sentence; which modelled error it travels in is the operation's own choice
/// ([`crate::ops::invoke_harness`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillFetchWithheld {
    pub message: String,
}

/// Fetch the documents of every skill `skills` names, as the execution role `role_arn`, and
/// answer them in the order the skills are configured in.
///
/// `region` is the Region the request was signed for, which is the Region of the object store
/// the URIs are read from. The answer is the text of the objects the fetch really read, each
/// beside the URI it was read under: a skill this emulator does not reach contributes nothing,
/// and so does a URI the object store holds no object under.
///
/// `Err` only where the permissions in force WITHHELD a fetch, which refuses the invocation.
///
/// Call it with NO store guard held — it awaits.
pub async fn fetched_skills(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    role_arn: &str,
    skills: &[ConfiguredSkill],
) -> Result<Vec<FetchedSkill>, SkillFetchWithheld> {
    // A Region that is not a Region LABEL would re-point the authority of the endpoint URL the
    // client below carries, so nothing is asked of it and no skill is fetched.
    let Some(region) = ::service_common::arn::region_label(region) else {
        return Ok(Vec::new());
    };
    let mut fetched: Vec<FetchedSkill> = Vec::new();
    let mut budget = MAX_SKILL_BYTES;
    for skill in skills.iter().take(MAX_SKILLS_FETCHED) {
        let ConfiguredSkill::ObjectStore(uri) = skill else {
            continue;
        };
        let Some((bucket, prefix)) = ::service_common::s3_uri::bucket_and_prefix(uri) else {
            continue;
        };
        // Read ONCE per skill: the bucket's own policy is a property of the bucket rather than
        // of any one object under the URI.
        let bucket_policy = ::service_common::s3_object_authorization::bucket_policy_document(
            ctx.callback(),
            region,
            &bucket,
        )
        .await;
        // The fetch LISTS the objects under the URI before it reads any of them, and a listing
        // is a call on the BUCKET: a role the permissions in force do not allow to list it never
        // learns what stands under the prefix, so the invocation is refused with what Amazon S3
        // answers that call rather than with anything about an object.
        let listing = decided(
            ctx,
            region,
            role_arn,
            bucket_policy.as_deref(),
            SKILL_LIST_ACTION,
            &bucket_arn(role_arn, &bucket),
        )
        .await;
        if listing.withholds_the_call() {
            ::tracing::debug!(
                uri = ?uri,
                "the permissions in force on a harness's execution role do not allow the objects \
                 of its skill to be listed"
            );
            return Err(withheld(
                SKILL_LIST_OPERATION,
                role_arn,
                SKILL_LIST_ACTION,
                &bucket_arn(role_arn, &bucket),
                listing,
            ));
        }
        let client = ::service_common::s3_client::s3_client(ctx.callback(), region);
        let listed = client
            .list_objects_v2()
            .bucket(&bucket)
            .prefix(&prefix)
            .max_keys(i32::try_from(MAX_SKILL_OBJECTS).unwrap_or(i32::MAX))
            .send()
            .await;
        let keys: Vec<String> = match &listed {
            Ok(page) => page
                .contents()
                .iter()
                .filter_map(|object| object.key())
                .take(MAX_SKILL_OBJECTS)
                .map(str::to_string)
                .collect(),
            Err(failure) => {
                ::tracing::debug!(
                    uri = ?uri,
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(failure),
                    "the objects of a harness skill could not be listed"
                );
                Vec::new()
            }
        };
        // The fetch reads each object the URI holds, so each one is decided for the role. A URI
        // the listing reported nothing under identifies no object to be granted, so only an
        // EXPLICIT deny covering the URI itself withholds it — an implicit deny there would
        // refuse a grant written per object.
        if keys.is_empty() {
            let under_the_uri = object_arn(role_arn, &bucket, &format!("{prefix}*"));
            let reading = decided(
                ctx,
                region,
                role_arn,
                bucket_policy.as_deref(),
                SKILL_READ_ACTION,
                &under_the_uri,
            )
            .await;
            if reading.explicitly_denies_the_call() {
                return Err(withheld(
                    SKILL_READ_OPERATION,
                    role_arn,
                    SKILL_READ_ACTION,
                    &under_the_uri,
                    reading,
                ));
            }
            continue;
        }
        // The documents of THIS skill, which are the content the load of it is reported with.
        let mut documents: Vec<String> = Vec::new();
        for key in &keys {
            let resource = object_arn(role_arn, &bucket, key);
            let reading = decided(
                ctx,
                region,
                role_arn,
                bucket_policy.as_deref(),
                SKILL_READ_ACTION,
                &resource,
            )
            .await;
            if reading.withholds_the_call() {
                ::tracing::debug!(
                    uri = ?uri,
                    key = ?key,
                    "the permissions in force on a harness's execution role do not allow its \
                     skill to be fetched"
                );
                return Err(withheld(
                    SKILL_READ_OPERATION,
                    role_arn,
                    SKILL_READ_ACTION,
                    &resource,
                    reading,
                ));
            }
            if budget == 0 {
                break;
            }
            let bound = budget.min(MAX_SKILL_OBJECT_BYTES);
            if let ::service_common::s3_object_read::ObjectRead::Served(bytes) =
                ::service_common::s3_object_read::read_object(
                    ctx.callback(),
                    region,
                    &bucket,
                    key,
                    None,
                    bound,
                )
                .await
            {
                budget = budget.saturating_sub(bytes.len());
                if let Ok(text) = String::from_utf8(bytes) {
                    documents.push(text);
                }
            }
        }
        if !documents.is_empty() {
            fetched.push(FetchedSkill {
                uri: uri.clone(),
                documents,
            });
        }
    }
    Ok(fetched)
}

/// The sentence an invocation whose skill the permissions in force withheld is refused with: the
/// error Amazon S3 ITSELF answers the call the fetch made, relayed as the runtime's own client
/// received it.
///
/// A fetch is a call of the object store, so what the runtime reports is what that store said
/// about it: the `operation` the client called, the code the store answers a call the permissions
/// in force do not allow with, and the store's own sentence naming the principal that made the
/// call, the `action` it asked for and the `resource` it addressed
/// ([`::service_common::s3_object_authorization::withheld_call_denial`], the tree's one wording of
/// such a refusal, inside the envelope a client renders a service error in
/// [`::service_common::aws_s3_cli::service_answered`]). The principal is the SESSION of the
/// execution role the call is made as ([`FETCH_SESSION_NAME`]), because a role is never acted as
/// directly.
fn withheld(
    operation: &str,
    role_arn: &str,
    action: &str,
    resource: &str,
    decision: CallDecision,
) -> SkillFetchWithheld {
    SkillFetchWithheld {
        message: ::service_common::aws_s3_cli::service_answered(
            operation,
            ACCESS_DENIED_CODE,
            &::service_common::s3_object_authorization::withheld_call_denial(
                &::service_common::iam_role::assumed_role_session_arn(
                    role_arn,
                    FETCH_SESSION_NAME,
                ),
                action,
                resource,
                decision.from_role,
                decision.from_bucket,
            ),
        ),
    }
}

/// What the two documents in force SAID about one call the fetch makes, kept side by side because
/// a refusal states which of them withheld the grant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CallDecision {
    /// What the role's own documents said, and `None` when nothing about the role was
    /// established at all.
    from_role: Option<::service_common::iam_authorization::Decision>,
    /// What the bucket's own policy said.
    from_bucket: ::service_common::iam_authorization::Decision,
}

impl CallDecision {
    /// Whether the permissions in force WITHHOLD the call.
    ///
    /// The same reading the recording a browser session delivers is decided by
    /// ([`super::browser_recording`]): a call the role's documents and the bucket's policy
    /// together do not ALLOW is withheld, and a call nothing was established about is not.
    fn withholds_the_call(self) -> bool {
        ::service_common::s3_object_authorization::weighed_decision(
            self.from_role,
            self.from_bucket,
        )
        .is_some_and(|said| said != ::service_common::iam_authorization::Decision::Allowed)
    }

    /// Whether they EXPLICITLY deny it — a statement that says no about the call, rather than the
    /// absence of one that says yes.
    fn explicitly_denies_the_call(self) -> bool {
        ::service_common::s3_object_authorization::weighed_decision(
            self.from_role,
            self.from_bucket,
        ) == Some(::service_common::iam_authorization::Decision::Denied)
    }
}

/// What each of the two sides says about `action` on `resource` as `role_arn`.
///
/// The decision is the tree's own ([`::service_common::s3_object_authorization`]): what the
/// ROLE's documents say is put to the service that holds them, and what the BUCKET's policy says
/// is read off the document the object store holds. The two are kept apart rather than weighed
/// here, because a refusal has to state which of them withheld the grant.
async fn decided(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    role_arn: &str,
    bucket_policy: Option<&str>,
    action: &str,
    resource: &str,
) -> CallDecision {
    CallDecision {
        from_role: ::service_common::iam_role::role_action_decision_through(
            ctx.callback(),
            region,
            role_arn,
            action,
            resource,
            // The call carries no condition context of its own.
            &[],
        )
        .await,
        from_bucket: ::service_common::s3_object_authorization::bucket_policy_decision(
            bucket_policy,
            role_arn,
            // The spelling a bucket policy written to open a bucket to the SERVICE names the
            // reader by, beside the role's own ARN.
            &[control_plane::state::SERVICE_PRINCIPAL.to_string()],
            action,
            resource,
        ),
    }
}

/// The ARN of an object a fetch reads, in the partition the harness's execution role carries —
/// the resource a statement about this read names.
fn object_arn(role_arn: &str, bucket: &str, key: &str) -> String {
    format!("{}/{key}", bucket_arn(role_arn, bucket))
}

/// The ARN of the BUCKET a fetch lists, in that same partition — the resource a statement about
/// the listing names, since `s3:ListBucket` is a permission on the bucket and not on any object
/// under it.
fn bucket_arn(role_arn: &str, bucket: &str) -> String {
    let partition = ::service_common::arn::parse(role_arn)
        .map_or(DEFAULT_PARTITION, |parsed| parsed.partition);
    format!("arn:{partition}:s3:::{bucket}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        HarnessSkill, HarnessSkillAwsSkillsSource, HarnessSkillGitSource, HarnessSkillS3Source,
    };

    /// RULE: a skill is normalised to the one place a fetch can reach — the object store URI
    /// for an `s3` source, and nothing reachable for the three sources outside this process.
    ///
    /// The rows span every member of the union, so a source this emulator cannot reach is read
    /// and left unfetched rather than treated as an object.
    #[test]
    fn a_skill_is_normalised_to_where_a_fetch_can_reach_it() {
        let rows: &[(&str, HarnessSkill, ConfiguredSkill)] = &[
            (
                "an object store source",
                HarnessSkill::S3(HarnessSkillS3Source {
                    uri: "s3://skills/agent/".to_string(),
                }),
                ConfiguredSkill::ObjectStore("s3://skills/agent/".to_string()),
            ),
            (
                "a filesystem path of the runtime",
                HarnessSkill::Path("/opt/skills/agent".to_string()),
                ConfiguredSkill::Unreachable,
            ),
            (
                "a git repository",
                HarnessSkill::Git(HarnessSkillGitSource {
                    url: "https://example.invalid/skills.git".to_string(),
                    path: None,
                    auth: None,
                }),
                ConfiguredSkill::Unreachable,
            ),
            (
                "the skills baked into the runtime",
                HarnessSkill::awsSkills(HarnessSkillAwsSkillsSource { paths: None }),
                ConfiguredSkill::Unreachable,
            ),
        ];
        for (case, declared, expected) in rows {
            let read = ConfiguredSkill::of_request(::std::slice::from_ref(declared));
            assert_eq!(
                read,
                vec![expected.clone()],
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }

    /// RULE: the object a fetch reads is named in the partition the harness's execution role
    /// carries, under the bucket and the key the fetch addresses.
    #[test]
    fn a_fetched_objects_arn_is_the_bucket_and_key_in_the_roles_partition() {
        for (role_arn, bucket, key, expected) in [
            (
                "arn:aws:iam::000000000000:role/HarnessRole",
                "skills",
                "agent/SKILL.md",
                "arn:aws:s3:::skills/agent/SKILL.md",
            ),
            (
                "arn:aws-us-gov:iam::210987654321:role/service-role/HarnessRole",
                "skills",
                "agent/*",
                "arn:aws-us-gov:s3:::skills/agent/*",
            ),
            (
                "not-an-arn",
                "skills",
                "agent/SKILL.md",
                "arn:aws:s3:::skills/agent/SKILL.md",
            ),
        ] {
            let built = object_arn(role_arn, bucket, key);
            assert_eq!(
                built, expected,
                "case {role_arn:?}/{key:?}: expected {expected:?}, got {built:?}"
            );
        }
    }

    /// RULE: the refusal of a withheld fetch is the error Amazon S3 itself answers the call the
    /// fetch made — the operation that was called, the code the store answers a call the
    /// permissions in force do not allow with, and the store's own sentence naming the session the
    /// call was made as, the action it asked for and the resource it addressed.
    ///
    /// The rows span what the rule generalises over: which of the fetch's two calls was refused
    /// (the listing of the bucket and the read of one object), and which of the documents in force
    /// withheld the grant (an explicit deny on either side, and no grant at all).
    #[test]
    fn a_withheld_fetch_relays_the_error_the_object_store_answered() {
        use ::service_common::iam_authorization::Decision;

        let role_arn = format!(
            "arn:aws:iam::{}:role/HarnessRole",
            ::engine::emulator_account_id()
        );
        let session = format!(
            "arn:aws:sts::{}:assumed-role/HarnessRole/{FETCH_SESSION_NAME}",
            ::engine::emulator_account_id()
        );
        // One row: the call that was refused, what each side said about it, and the clause the
        // sentence closes with — IAM's own: an explicit deny overrides an allow, and a request no
        // policy allows falls to the implicit deny.
        struct Refused {
            case: &'static str,
            operation: &'static str,
            action: &'static str,
            resource: &'static str,
            from_role: Option<Decision>,
            from_bucket: Decision,
            reason: &'static str,
        }
        let rows: &[Refused] = &[
            Refused {
                case: "a listing no document allows",
                operation: SKILL_LIST_OPERATION,
                action: SKILL_LIST_ACTION,
                resource: "arn:aws:s3:::skills",
                from_role: Some(Decision::NotStated),
                from_bucket: Decision::NotStated,
                reason: "because no identity-based policy allows the s3:ListBucket action",
            },
            Refused {
                case: "a listing the role's own documents explicitly deny",
                operation: SKILL_LIST_OPERATION,
                action: SKILL_LIST_ACTION,
                resource: "arn:aws:s3:::skills",
                from_role: Some(Decision::Denied),
                from_bucket: Decision::NotStated,
                reason: "with an explicit deny in an identity-based policy",
            },
            Refused {
                case: "a read no document allows",
                operation: SKILL_READ_OPERATION,
                action: SKILL_READ_ACTION,
                resource: "arn:aws:s3:::skills/agent/SKILL.md",
                from_role: Some(Decision::NotStated),
                from_bucket: Decision::NotStated,
                reason: "because no identity-based policy allows the s3:GetObject action",
            },
            Refused {
                case: "a read the bucket's own policy explicitly denies",
                operation: SKILL_READ_OPERATION,
                action: SKILL_READ_ACTION,
                resource: "arn:aws:s3:::skills/agent/SKILL.md",
                from_role: Some(Decision::Allowed),
                from_bucket: Decision::Denied,
                reason: "with an explicit deny in a resource-based policy",
            },
        ];
        for row in rows {
            let (case, operation, action, resource, reason) =
                (row.case, row.operation, row.action, row.resource, row.reason);
            let said = withheld(
                operation,
                &role_arn,
                action,
                resource,
                CallDecision {
                    from_role: row.from_role,
                    from_bucket: row.from_bucket,
                },
            )
            .message;
            let expected = format!(
                "An error occurred (AccessDenied) when calling the {operation} operation: User: \
                 {session} is not authorized to perform: {action} on resource: \"{resource}\" \
                 {reason}"
            );
            assert_eq!(
                said, expected,
                "case {case:?}: expected {expected:?}, got {said:?}"
            );
        }
    }

    /// RULE: the resources a fetch's calls address are named in the partition the harness's
    /// execution role carries — the BUCKET for the listing, and the bucket and key for one
    /// object's read.
    #[test]
    fn a_fetchs_resources_are_named_in_the_roles_partition() {
        for (role_arn, bucket, expected) in [
            (
                "arn:aws:iam::000000000000:role/HarnessRole",
                "skills",
                "arn:aws:s3:::skills",
            ),
            (
                "arn:aws-us-gov:iam::210987654321:role/service-role/HarnessRole",
                "skills",
                "arn:aws-us-gov:s3:::skills",
            ),
            ("not-an-arn", "skills", "arn:aws:s3:::skills"),
        ] {
            let built = bucket_arn(role_arn, bucket);
            assert_eq!(
                built, expected,
                "case {role_arn:?}/{bucket:?}: expected {expected:?}, got {built:?}"
            );
        }
    }
}
