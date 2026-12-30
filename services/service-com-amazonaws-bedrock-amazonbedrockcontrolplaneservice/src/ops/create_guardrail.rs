// SPDX-License-Identifier: CC0-1.0

//! @op CreateGuardrail
//!
//! Mints a guardrail and PERSISTS it in [`crate::state`]: a fresh `guardrailId`, the
//! `guardrail/<id>` ARN for the signing region, the DRAFT revision carrying the
//! request's messaging strings and policy set, and the creation instant. Every member
//! of the response is read back out of the stored record.
//!
//! A replay of the same `clientRequestToken` answers with the guardrail that token
//! already minted (`@idempotencyToken`), and a name another guardrail already holds is
//! refused with `ConflictException`.
//!
//! The `kmsKeyId` a request names is resolved against the service that OWNS keys before
//! anything is minted, and one AWS KMS holds no key for is refused with the modelled
//! `ValidationException` (HTTP 400), so nothing is created
//! ([`crate::state::unresolvable_kms_key_id`]). A key that IS there has to admit the
//! authorization this service needs to encrypt the guardrail under it: the grant is taken on
//! the caller's behalf before anything is written ([`crate::state::kms_grant`]), so a caller
//! whose permissions do not reach the key earns the modelled `AccessDeniedException` (HTTP
//! 403) and every other answer KMS gives about the key is relayed as that same
//! `ValidationException` — and nothing is created either way.
//!
//! A `contentPolicyConfig` whose filters do not go together is refused the same way and at
//! the same point: a harmful category Guardrails evaluates on PROMPTS only carries no
//! response-side strength, so a filter for one that names any strength but `NONE` earns the
//! modelled `ValidationException` (HTTP 400) before an id is minted
//! ([`crate::state::invalid_content_filter_strength`]).
//!
//! A policy TIER the request cannot be served at is refused the same way again: the opt-in
//! tier routes guardrail inference across Regions, so a request configuring it on any policy
//! block while naming no guardrail profile earns that same `ValidationException` before an id
//! is minted ([`crate::state::policy_tier_without_cross_region`]).
//!
//! `TagList` admits up to 200 entries while one RESOURCE may carry at most
//! [`crate::state::MAX_TAGS_PER_RESOURCE`], so a request whose own `tags` list is longer is
//! refused with the modelled `TooManyTagsException` (HTTP 400) — the service's one quota
//! sentence ([`crate::state::too_many_tags_message`]) — before anything is minted.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `CreateGuardrail`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json")
//! ```
//!
//! Creates a guardrail to block topics and to implement safeguards for your generative AI
//! applications. You can configure the following policies in a guardrail to avoid
//! undesirable and harmful content, filter out denied topics and words, and remove
//! sensitive information for privacy protection. Content filters - Adjust filter strengths
//! to block input prompts or model responses containing harmful content. Denied topics -
//! Define a set of topics that are undesirable in the context of your application. These
//! topics will be blocked if detected in user queries or model responses. Word filters -
//! Configure filters to block undesirable words, phrases, and profanity. Such words can
//! include offensive terms, competitor names etc. Sensitive information filters - Block or
//! mask sensitive information such as personally identifiable information (PII) or custom
//! regex in user inputs and model responses. In addition to the above policies, you can
//! also configure the messages to be returned to the user if a user input or model response
//! is in violation of the policies defined in the guardrail. For more information, see
//! Amazon Bedrock Guardrails in the Amazon Bedrock User Guide.
//!
//! ## Input
//!
//! * `automatedReasoningPolicyConfig` (GuardrailAutomatedReasoningPolicyConfig) — Optional
//!   configuration for integrating Automated Reasoning policies with the new guardrail.
//! * `blockedInputMessaging` (GuardrailBlockedMessaging, len 1..500) **required** — The
//!   message to return when the guardrail blocks a prompt.
//! * `blockedOutputsMessaging` (GuardrailBlockedMessaging, len 1..500) **required** — The
//!   message to return when the guardrail blocks a model response.
//! * `clientRequestToken` (IdempotencyToken, len 1..256, pattern
//!   ^[a-zA-Z0-9]([-a-zA-Z0-9]{0,254}[a-zA-Z0-9])?$, @idempotencyToken) — A unique,
//!   case-sensitive identifier to ensure that the API request completes no more than once. If
//!   this token matches a previous request, Amazon Bedrock ignores the request, but does not
//!   return an error. For more information, see Ensuring idempotency in the Amazon S3 User
//!   Guide.
//! * `contentPolicyConfig` (GuardrailContentPolicyConfig) — The content filter policies to
//!   configure for the guardrail.
//! * `contextualGroundingPolicyConfig` (GuardrailContextualGroundingPolicyConfig) — The
//!   contextual grounding policy configuration used to create a guardrail.
//! * `crossRegionConfig` (GuardrailCrossRegionConfig) — The system-defined guardrail profile
//!   that you're using with your guardrail. Guardrail profiles define the destination Amazon
//!   Web Services Regions where guardrail inference requests can be automatically routed. For
//!   more information, see the Amazon Bedrock User Guide.
//! * `description` (GuardrailDescription, len 1..200) — A description of the guardrail.
//! * `kmsKeyId` (KmsKeyId, len 1..2048, pattern
//!   ^(arn:aws(-[^:]+)?:kms:[a-zA-Z0-9-]*:[0-9]{12}:((key/[a-zA-Z0-9-]{36})|(alias/[a-zA-Z0-9-_/]+)))|([a-zA-Z0-9-]{36})|(ali
//!   …) — The ARN of the KMS key that you use to encrypt the guardrail.
//! * `name` (GuardrailName, len 1..50, pattern ^[0-9a-zA-Z-_]+$) **required** — The name to
//!   give the guardrail.
//! * `sensitiveInformationPolicyConfig` (GuardrailSensitiveInformationPolicyConfig) — The
//!   sensitive information policy to configure for the guardrail.
//! * `tags` (TagList, len 0..200) — The tags that you want to attach to the guardrail.
//! * `topicPolicyConfig` (GuardrailTopicPolicyConfig) — The topic policies to configure for
//!   the guardrail.
//! * `wordPolicyConfig` (GuardrailWordPolicyConfig) — The word policy you configure for the
//!   guardrail.
//!
//! ## Output
//!
//! * `createdAt` (Timestamp) **required** — The time at which the guardrail was created.
//! * `guardrailArn` (GuardrailArn, len ..2048, pattern
//!   ^arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:guardrail/[a-z0-9]+$) **required** —
//!   The ARN of the guardrail.
//! * `guardrailId` (GuardrailId, len ..64, pattern ^[a-z0-9]+$) **required** — The unique
//!   identifier of the guardrail that was created.
//! * `version` (GuardrailDraftVersion, len 5..5, pattern ^DRAFT$) **required** — The version
//!   of the guardrail that was created. This value will always be DRAFT.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — The request is denied because of missing access
//!   permissions.
//! * `ConflictException` (HTTP 400) — Error occurred because of a conflict while performing
//!   an operation.
//! * `InternalServerException` (HTTP 500) — An internal server error occurred. Retry your
//!   request.
//! * `ResourceNotFoundException` (HTTP 404) — The specified resource Amazon Resource Name
//!   (ARN) was not found. Check the Amazon Resource Name (ARN) and try your request again.
//! * `ServiceQuotaExceededException` (HTTP 400) — The number of requests exceeds the service
//!   quota. Resubmit your request later.
//! * `ThrottlingException` (HTTP 429) — The number of requests exceeds the limit. Resubmit
//!   your request later.
//! * `TooManyTagsException` (HTTP 400) — The request contains more tags than can be
//!   associated with a resource (50 tags per resource). The maximum number of tags includes
//!   both existing tags and those included in your current request.
//! * `ValidationException` (HTTP 400) — Input validation failed. Check your request
//!   parameters and retry the request.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `CreateGuardrailError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `CreateGuardrailError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.bedrock#CreateGuardrail")]
#[derive(Debug)]
pub enum CreateGuardrailErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ServiceQuotaExceededException(ServiceQuotaExceededException),
    ThrottlingException(ThrottlingException),
    TooManyTagsException(TooManyTagsException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::create_guardrail::CreateGuardrailError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type CreateGuardrailError = crate::scaffolded::Scaffolded<CreateGuardrailErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<CreateGuardrailErrorModeled> for CreateGuardrailError {
    fn from(modeled: CreateGuardrailErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `CreateGuardrail` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct CreateGuardrail<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> CreateGuardrail<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for CreateGuardrail<Eng>
{
    type Input = CreateGuardrailInput;
    type Output = CreateGuardrailOutput;
    type Error = CreateGuardrailError;

    const NAME: &'static str = "CreateGuardrail";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::CREATE_GUARDRAIL_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::CREATE_GUARDRAIL_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 202u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(CreateGuardrailErrorModeled::InternalServerException(
                InternalServerException {
                    message: Some("guardrail state is not available on this engine".to_string()),
                },
            )
            .into());
        };
        let region = crate::state::request_region(ctx.parts());
        // The whole policy set the request carries, read as one: the two cross-member rules
        // below are about members of DIFFERENT policy blocks, so they are asked of the set
        // rather than of one block.
        let policies = crate::state::GuardrailPolicyConfigs {
            topic: input.topic_policy_config,
            content: input.content_policy_config,
            word: input.word_policy_config,
            sensitive_information: input.sensitive_information_policy_config,
            contextual_grounding: input.contextual_grounding_policy_config,
            automated_reasoning: input.automated_reasoning_policy_config,
            cross_region: input.cross_region_config,
        };
        // A content filter for a harmful category Guardrails evaluates on PROMPTS alone has
        // no response side to apply a strength on, so a request configuring one is refused
        // here — ahead of every mutation, so a refused create mints no id and the name it
        // carried names no guardrail ([`crate::state::invalid_content_filter_strength`]).
        if let Some(refusal) =
            crate::state::invalid_content_filter_strength(policies.content.as_ref())
        {
            return Err(
                CreateGuardrailErrorModeled::ValidationException(ValidationException {
                    message: Some(refusal.to_string()),
                })
                .into(),
            );
        }
        // The opt-in policy tier routes guardrail inference across Regions, so a request
        // configuring it on any policy block has to name a guardrail profile on that same
        // request; one that does not is refused here, ahead of every mutation
        // ([`crate::state::policy_tier_without_cross_region`]).
        if let Some(refusal) = crate::state::policy_tier_without_cross_region(&policies) {
            return Err(
                CreateGuardrailErrorModeled::ValidationException(ValidationException {
                    message: Some(refusal.to_string()),
                })
                .into(),
            );
        }
        // A guardrail encrypted under a customer managed key can only be written once that
        // key EXISTS, which is AWS KMS's answer to give: a `kmsKeyId` it holds no key for is
        // refused here, ahead of every mutation, so a refused create mints no id and leaves
        // no guardrail behind ([`crate::state::unresolvable_kms_key_id`]).
        if let Some(refusal) =
            crate::state::unresolvable_kms_key_id(ctx, &region, input.kms_key_id.as_deref()).await
        {
            return Err(
                CreateGuardrailErrorModeled::ValidationException(ValidationException {
                    message: Some(refusal),
                })
                .into(),
            );
        }
        // `TagList` admits up to 200 entries, while one RESOURCE may carry at most
        // `MAX_TAGS_PER_RESOURCE` — the bound `TooManyTagsException` itself documents — so a
        // request past it is refused rather than stored, with the one sentence every quota
        // refusal of this service carries.
        if input.tags.as_ref().map_or(0, Vec::len) > crate::state::MAX_TAGS_PER_RESOURCE {
            return Err(CreateGuardrailErrorModeled::TooManyTagsException(
                TooManyTagsException {
                    message: Some(crate::state::too_many_tags_message()),
                    resource_name: None,
                },
            )
            .into());
        }

        let now = ::std::time::SystemTime::now();
        let token = input.client_request_token;
        // The request this `@idempotencyToken` is bound to: every member a create of this
        // guardrail acts on, each named as the API names it
        // ([`crate::state::create_request_bindings`]). The token itself is not among them — it
        // is what the two requests have in common.
        let bound_members = vec![
            crate::state::token_member("name", &input.name),
            crate::state::token_member("description", &input.description),
            crate::state::token_member("topicPolicyConfig", &policies.topic),
            crate::state::token_member("contentPolicyConfig", &policies.content),
            crate::state::token_member("wordPolicyConfig", &policies.word),
            crate::state::token_member(
                "sensitiveInformationPolicyConfig",
                &policies.sensitive_information,
            ),
            crate::state::token_member(
                "contextualGroundingPolicyConfig",
                &policies.contextual_grounding,
            ),
            crate::state::token_member(
                "automatedReasoningPolicyConfig",
                &policies.automated_reasoning,
            ),
            crate::state::token_member("crossRegionConfig", &policies.cross_region),
            crate::state::token_member("blockedInputMessaging", &input.blocked_input_messaging),
            crate::state::token_member(
                "blockedOutputsMessaging",
                &input.blocked_outputs_messaging,
            ),
            crate::state::token_member("kmsKeyId", &input.kms_key_id),
            crate::state::token_member("tags", &input.tags),
        ];
        // The key the guardrail reports, resolved before this service's own store is
        // locked: an alias is a question for AWS KMS, and one request holds one lock.
        let kms_key_arn =
            crate::state::kms_key_arn(&*self.engine, input.kms_key_id.as_deref(), &region);

        // Everything this create would refuse on its OWN state, settled under one guard that is
        // then given up: what it hands back is the id the guardrail will carry, which the grant
        // below is confined to and which no later request mints again. A create any later step
        // refuses leaves that id unused and writes nothing.
        let id = {
            let mut store = state.lock();

            // `@idempotencyToken`: a replay of the request the token was bound to answers with
            // what the first request minted. A token whose guardrail is gone names none, so it
            // is bound to nothing and mints again.
            if let Some(minted) = token
                .as_deref()
                .and_then(|token| store.create_tokens.get(token))
            {
                if let Some(existing) = store.guardrails.get(minted) {
                    // A token already bound to ANOTHER request asks for a guardrail this token
                    // has not been used for, so it is refused rather than answered with the
                    // guardrail the first request minted. This store's own token index is keyed
                    // by the token alone, since it models the one account this emulator serves,
                    // so the binding is scoped the same way.
                    if let Some(changed) = store.create_request_bindings.changed_members(
                        Self::NAME,
                        "",
                        token.as_deref(),
                        &bound_members,
                    ) {
                        return Err(CreateGuardrailErrorModeled::ConflictException(
                            ConflictException {
                                message: Some(
                                    crate::state::token_bound_to_another_request_message(
                                        Self::NAME,
                                        &changed,
                                    ),
                                ),
                            },
                        )
                        .into());
                    }
                    return Ok(CreateGuardrailOutput {
                        guardrail_id: existing.id.clone(),
                        guardrail_arn: existing.arn.clone(),
                        version: existing.draft.version.clone(),
                        created_at: crate::state::date_time(existing.created_at),
                    });
                }
            }

            if store.guardrail_names.contains_key(&input.name) {
                return Err(CreateGuardrailErrorModeled::ConflictException(ConflictException {
                    message: Some(format!(
                        "a guardrail named {} already exists in this account",
                        input.name
                    )),
                })
                .into());
            }

            // The account's guardrail quota. Enforcing it here is also what bounds this
            // service's store: without a server-side cap a caller could grow it with
            // nothing but fresh names.
            if store.guardrails.len() >= crate::state::MAX_GUARDRAILS_PER_ACCOUNT {
                return Err(CreateGuardrailErrorModeled::ServiceQuotaExceededException(
                    ServiceQuotaExceededException {
                        message: Some(format!(
                            "this account already holds the maximum of {} guardrails; delete one \
                             or request a quota increase",
                            crate::state::MAX_GUARDRAILS_PER_ACCOUNT
                        )),
                    },
                )
                .into());
            }

            store.mint_guardrail_id(now)
        };
        let arn = crate::state::guardrail_arn(&region, &id);

        // The AUTHORIZATION a guardrail encrypted under a customer managed key needs on that
        // key, taken on the caller's behalf with no store of this service held: a key AWS KMS
        // will not let this service take that grant on is a key the guardrail's contents could
        // never be encrypted under, so the create is refused and nothing is written
        // ([`crate::state::kms_grant`]). The grant is confined to THIS guardrail — the ARN it
        // acts on behalf of, and the encryption context that use carries.
        let kms_grants = match crate::state::kms_grant::take(
            &*self.engine,
            ctx,
            &region,
            input.kms_key_id.as_deref(),
            &arn,
            Some((crate::state::kms_grant::GUARDRAIL_ENCRYPTION_CONTEXT_KEY, &id)),
        )
        .await
        {
            Ok(grants) => grants,
            Err(refusal) => {
                // Which of the two modelled errors words it is what KMS answered, and the
                // SENTENCE is this service's own either way: a caller whose permissions do not
                // reach the key is an authorization refusal, stated in this operation's OWN
                // fixed sentence for such a key
                // ([`crate::state::kms_grant::INSUFFICIENT_KMS_PERMISSIONS`]), and everything
                // else KMS said about the key is reported against the request in the sentence
                // this service words that class with
                // ([`crate::state::kms_grant::GrantRefusal::stated_by_this_service`]), never in
                // the words of the call this service made to another service.
                return Err(if refusal.unauthorized() {
                    CreateGuardrailErrorModeled::AccessDeniedException(AccessDeniedException {
                        message: Some(
                            crate::state::kms_grant::INSUFFICIENT_KMS_PERMISSIONS.to_string(),
                        ),
                    })
                } else {
                    CreateGuardrailErrorModeled::ValidationException(ValidationException {
                        message: Some(refusal.stated_by_this_service()),
                    })
                }
                .into());
            }
        };

        // The name was free when the id above was minted, and a create that lost it in between
        // writes no guardrail — so the authorization just taken is given back rather than left
        // on the key for a guardrail that does not exist. Read under a guard of its own, which
        // is released before the retirement below: no store of this service is held across a
        // call into another.
        let lost_the_name = state.lock().guardrail_names.contains_key(&input.name);
        if lost_the_name {
            crate::state::kms_grant::retire(ctx, &region, &kms_grants).await;
            return Err(CreateGuardrailErrorModeled::ConflictException(ConflictException {
                message: Some(format!(
                    "a guardrail named {} already exists in this account",
                    input.name
                )),
            })
            .into());
        }

        let mut store = state.lock();

        let mut draft = crate::state::GuardrailRevision::new(
            crate::state::DRAFT_VERSION,
            input.blocked_input_messaging,
            input.blocked_outputs_messaging,
            now,
        );
        draft.description = input.description;
        draft.set_policies(policies, &region);

        let guardrail = crate::state::Guardrail {
            id: id.clone(),
            arn,
            name: input.name.clone(),
            kms_key_arn,
            kms_grants,
            tags: input.tags.unwrap_or_default(),
            created_at: now,
            draft,
            versions: ::std::collections::BTreeMap::new(),
            version_tokens: ::std::collections::HashMap::new(),
            next_version: 1,
        };

        store.guardrail_names.insert(input.name, id.clone());
        if let Some(key) = token {
            store.create_tokens.insert(key.clone(), id.clone());
            // And the request that token now answers for, so a later create carrying it with
            // other content is told the token is already bound.
            store
                .create_request_bindings
                .bind(Self::NAME, "", Some(&key), bound_members);
        }
        store.guardrails.insert(id.clone(), guardrail);

        // Read the response back out of the STORED record, so what the caller is told
        // is exactly what a later GetGuardrail will find.
        let stored = store
            .guardrails
            .get(&id)
            .expect("the guardrail just inserted under this id")
            .clone();
        // The guardrail's revisions are what the inference plane applies, so the
        // record is published there with no store of this service held.
        drop(store);
        crate::state::publish_guardrail_to_inference(&*self.engine, &stored);
        Ok(CreateGuardrailOutput {
            guardrail_id: stored.id.clone(),
            guardrail_arn: stored.arn.clone(),
            version: stored.draft.version.clone(),
            created_at: crate::state::date_time(stored.created_at),
        })
    }
}
