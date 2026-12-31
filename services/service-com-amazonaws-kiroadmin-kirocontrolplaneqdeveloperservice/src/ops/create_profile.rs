// SPDX-License-Identifier: CC0-1.0

//! @op CreateProfile
//!
//! Mints the account's profile and persists it under the ARN it reports, so every
//! later read of that ARN projects what this call stored.
//!
//! Three rules the model states decide what this handler does:
//!
//! * "An account can have one profile" — a create for an account that already holds
//!   one is a `ConflictException`, whatever name it asks for;
//! * `clientToken` "returns the profile that the first request created" for a retry
//!   within 8 hours, and is a `ConflictException` when reused "with a different
//!   identity source, profile name, or reference tracker configuration";
//! * "Creation is asynchronous: the profile status is `CREATING` until it is
//!   `ACTIVE`", so the record is stored `CREATING` and the clock settles it.
//!
//! Shared types live in `super::types`; the stored record in [`crate::state`].
//!
//! ---
//!
//! # Modeled contract for `CreateProfile`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-kiroadmin-kirocontrolplaneqdeveloperservice/smithy-model/com-amazonaws-kiroadmin-kirocontrolplaneqdeveloperservice.json")
//! ```
//!
//! Creates a Kiro profile, which you can then use to give the users and groups of an
//! identity source access to Kiro. Creation is asynchronous: the profile status is
//! `CREATING` until it is `ACTIVE` or `CREATE_FAILED`. An account can have one profile.
//!
//! ## Input
//!
//! * `clientToken` (IdempotencyToken, len 1..256, @idempotencyToken) — A unique,
//!   case-sensitive identifier that you provide to ensure the idempotency of the request. If
//!   you retry a request with the same client token within 8 hours, Kiro returns the profile
//!   that the first request created. If you reuse the token with a different identity source,
//!   profile name, or reference tracker configuration, the request fails with a
//!   `ConflictException`. If you don't specify a client token, the AWS SDK generates one.
//! * `description` (ProfileDescription, len 1..256, pattern ^[\sa-zA-Z0-9_-]*$) — A
//!   description of the profile.
//! * `identitySource` (IdentitySource) **required** — The identity source whose users and
//!   groups can use Kiro through this profile.
//! * `kmsKeyArn` (ResourceArn, len 0..1224, pattern
//!   ^arn:([-.a-z0-9]{1,63}:){2}([-.a-z0-9]{0,63}:){2}([a-zA-Z0-9-_:/]){1,1023}$) — The
//!   Amazon Resource Name (ARN) of a customer managed AWS KMS key that Kiro uses to encrypt
//!   the profile's data. Specify a key ARN, not a key ID, alias name, or alias ARN. If you
//!   don't specify a key, Kiro uses an AWS owned key.
//! * `profileName` (ProfileName, len 1..100, pattern ^[a-zA-Z][a-zA-Z0-9_-]*$) **required** —
//!   The name of the profile.
//! * `referenceTrackerConfiguration` (ReferenceTrackerConfiguration) **required** — The
//!   configuration for code suggestions that match publicly available code.
//! * `tags` (TagList, len 0..50) — The tags to attach to the profile. Each tag is a key-value
//!   pair.
//!
//! ## Output
//!
//! * `profileArn` (ProfileArn, len 0..950, pattern
//!   ^arn:[-.a-z0-9]{1,63}:(codewhisperer|transform):[-.a-z0-9]{1,63}:\d{12}:profile\/([a-zA-Z0-9]{12}|[a-z0-9]{24})$)
//!   **required** — The Amazon Resource Name (ARN) of the profile.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — You don't have sufficient access to perform this
//!   action.
//! * `ConflictException` (HTTP 409) — The request conflicts with the current state of the
//!   resource.
//! * `InternalServerException` (HTTP 500) — An unexpected error occurred while processing the
//!   request.
//! * `ResourceNotFoundException` (HTTP 404) — The specified resource doesn't exist.
//! * `ThrottlingException` (HTTP 429) — The request was denied because of request throttling.
//! * `ValidationException` (HTTP 400) — The input fails to satisfy the constraints specified
//!   by the service.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `CreateProfileError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-kiroadmin-kirocontrolplaneqdeveloperservice.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `CreateProfileError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.kiroadmin#CreateProfile")]
#[derive(Debug)]
pub enum CreateProfileErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::create_profile::CreateProfileError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type CreateProfileError = crate::scaffolded::Scaffolded<CreateProfileErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<CreateProfileErrorModeled> for CreateProfileError {
    fn from(modeled: CreateProfileErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `CreateProfile` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct CreateProfile<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> CreateProfile<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for CreateProfile<Eng>
{
    type Input = CreateProfileInput;
    type Output = CreateProfileOutput;
    type Error = CreateProfileError;

    const NAME: &'static str = "CreateProfile";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::CREATE_PROFILE_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::CREATE_PROFILE_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            CreateProfileErrorModeled::InternalServerException(InternalServerException {
                message: crate::state::STORE_UNAVAILABLE.to_string(),
            })
        })?;
        let region = crate::state::request_region(ctx.parts());
        let now = ::service_common::clock::now(&*self.engine);

        check_identity_source(&input.identity_source)?;

        let digest = crate::state::create_request_digest(
            &input.identity_source,
            &input.profile_name,
            &input.reference_tracker_configuration,
        );
        let client_token = input.client_token.clone();

        let mut store = state.lock();
        store.settle_due(now);

        // A retry carrying a token the store still remembers answers with the
        // profile the first request created, rather than creating a second.
        if let Some(token) = client_token.as_deref() {
            if let Some(remembered) = store.create_tokens.get(token).cloned() {
                if store.profiles.contains_key(&remembered.profile_arn) {
                    if remembered.request_digest != digest {
                        return Err(CreateProfileErrorModeled::ConflictException(
                            crate::state::client_token_reused(token),
                        )
                        .into());
                    }
                    return Ok(CreateProfileOutput {
                        profile_arn: remembered.profile_arn,
                    });
                }
                // The profile the token replayed has since been deleted, so the
                // token names nothing and this request is a fresh create.
                store.create_tokens.remove(token);
            }
        }

        if store.profiles.len() >= crate::state::MAX_PROFILES_PER_ACCOUNT {
            let existing = store.profiles.keys().next().cloned().unwrap_or_default();
            return Err(CreateProfileErrorModeled::ConflictException(
                crate::state::account_already_has_a_profile(&existing),
            )
            .into());
        }

        let profile_id = store.mint_profile_id(&input.profile_name, &region);
        let arn = crate::state::profile_arn(&region, &profile_id);
        let record = crate::state::ProfileRecord::new(arn.clone(), input, now);
        // Written into the VACANT slot the mint answered, so a create adds a
        // record and can never replace one it would then report as created. An
        // occupied slot is not the documented account limit — that was already
        // answered above — but a minted id colliding with a stored one, which
        // the monotonic counter behind the mint rules out; it is reported as the
        // server fault it would be rather than dressed as the account limit.
        match store.profiles.entry(arn.clone()) {
            ::std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert(record);
            }
            ::std::collections::btree_map::Entry::Occupied(_) => {
                return Err(CreateProfileErrorModeled::InternalServerException(
                    InternalServerException {
                        message: crate::state::STORE_UNAVAILABLE.to_string(),
                    },
                )
                .into());
            }
        }
        if let Some(token) = client_token {
            store.remember_create_token(token, arn.clone(), digest, now);
        }

        Ok(CreateProfileOutput { profile_arn: arn })
    }
}

/// Refuse an identity source whose members do not hold together, the two ways
/// the model documents but cannot express as a constraint.
fn check_identity_source(identity_source: &IdentitySource) -> Result<(), CreateProfileError> {
    match identity_source {
        IdentitySource::ssoIdentitySource(sso) => {
            // `SSOIdentitySource$ssoRegion`: "Required when you create a
            // profile."
            if sso.sso_region.as_deref().unwrap_or_default().is_empty() {
                return Err(CreateProfileErrorModeled::ValidationException(
                    crate::state::field_validation_failed(
                        "ssoRegion is required when you create a profile.",
                    ),
                )
                .into());
            }
        }
        IdentitySource::externalIdentitySource(external) => {
            // `ExternalIdentitySource$jitSubscriptionRoleArn`: "Required when
            // `subscriptionStartType` is `JUST_IN_TIME`, and not allowed
            // otherwise."
            let just_in_time = external.subscription_start_type.as_deref()
                == Some(crate::state::SUBSCRIPTION_START_TYPE_JUST_IN_TIME);
            let carries_role = external.jit_subscription_role_arn.is_some();
            let refusal = match (just_in_time, carries_role) {
                (true, false) => Some(format!(
                    "jitSubscriptionRoleArn is required when subscriptionStartType is {}.",
                    crate::state::SUBSCRIPTION_START_TYPE_JUST_IN_TIME
                )),
                (false, true) => Some(format!(
                    "jitSubscriptionRoleArn isn't allowed unless subscriptionStartType is {}.",
                    crate::state::SUBSCRIPTION_START_TYPE_JUST_IN_TIME
                )),
                _ => None,
            };
            if let Some(message) = refusal {
                return Err(CreateProfileErrorModeled::ValidationException(
                    crate::state::field_validation_failed(message),
                )
                .into());
            }
        }
    }
    Ok(())
}
