// SPDX-License-Identifier: CC0-1.0

//! @op Subscribe
//!
//! Associates one target with a stored notification rule: the target is upserted on the
//! rule (one subscription per `TargetAddress`) and registered in the account-wide
//! target registry, so the next `DescribeNotificationRule` and `ListTargets` both see
//! it. Returns the rule's ARN.
//!
//! The input rules the MODEL cannot express that this handler applies are the entries of
//! the census in [`crate::state`] that bear on a single submitted target: its `TargetType`
//! must be one the service publishes ([`crate::state::target_types_violation`]) and it must
//! carry both of its members ([`crate::state::rule_target_from`]), exactly as on the create
//! and update paths, and the rule it is added to carries at most
//! [`crate::state::MAX_TARGETS_PER_RULE`] targets — a bound the model states for the
//! `Targets` LIST and so not for the one target this path adds
//! ([`crate::state::over_target_limit`]).
//!
//! ---
//!
//! # Modeled contract for `Subscribe`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-codestarnotifications-codestarnotifications-20191015/smithy-model/com-amazonaws-codestarnotifications-codestarnotifications-20191015.json")
//! ```
//!
//! Creates an association between a notification rule and an Amazon Q Developer in chat
//! applications topic or Amazon Q Developer in chat applications client so that the
//! associated target can receive notifications when the events described in the rule are
//! triggered.
//!
//! ## Input
//!
//! * `Arn` (NotificationRuleArn, pattern
//!   ^arn:aws[^:\s]*:codestar-notifications:[^:\s]+:\d{12}:notificationrule\/(.*\S)?$)
//!   **required** — The Amazon Resource Name (ARN) of the notification rule for which you
//!   want to create the association.
//! * `ClientRequestToken` (ClientRequestToken, len 1..256, pattern ^[\w:/-]+$) — An
//!   enumeration token that, when provided in a request, returns the next batch of the
//!   results.
//! * `Target` (Target) **required** — Information about the Amazon Q Developer in chat
//!   applications topics or Amazon Q Developer in chat applications clients associated with a
//!   notification rule.
//!
//! ## Output
//!
//! * `Arn` (NotificationRuleArn, pattern
//!   ^arn:aws[^:\s]*:codestar-notifications:[^:\s]+:\d{12}:notificationrule\/(.*\S)?$) — The
//!   Amazon Resource Name (ARN) of the notification rule for which you have created
//!   assocations.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — widened in through `extra_errors` (see below):
//!   the `Arn` names a resource no policy for these actions can grant.
//! * `ConfigurationException` (HTTP 400) — Some or all of the configuration is incomplete,
//!   missing, or not valid.
//! * `ResourceNotFoundException` (HTTP 404) — CodeStar Notifications can't find a resource
//!   that matches the provided ARN.
//! * `ValidationException` (HTTP 400) — One or more parameter values are not valid.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `SubscribeError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-codestarnotifications-codestarnotifications-20191015.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `SubscribeError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
// `extra_errors` widens the accepted set with a shape the SERVICE models but this operation
// does not list: `AccessDeniedException` (HTTP 403), which is what a request naming a
// resource no policy for these actions can grant is refused with, before anything is
// validated or looked up (`crate::state::rule_arn`).
#[smithy_macros::operation_error(
    "com.amazonaws.codestarnotifications#Subscribe",
    extra_errors = ["AccessDeniedException"]
)]
#[derive(Debug)]
pub enum SubscribeErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConfigurationException(ConfigurationException),
    ResourceNotFoundException(ResourceNotFoundException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::subscribe::SubscribeError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type SubscribeError = crate::scaffolded::Scaffolded<SubscribeErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<SubscribeErrorModeled> for SubscribeError {
    fn from(modeled: SubscribeErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// HTTP 400 `ConfigurationException`: "Some or all of the configuration is incomplete,
/// missing, or not valid."
fn misconfigured(message: impl Into<String>) -> SubscribeError {
    SubscribeErrorModeled::ConfigurationException(ConfigurationException {
        message: Some(message.into()),
    })
    .into()
}

/// HTTP 400 `ValidationException`: "One or more parameter values are not valid."
fn invalid(message: impl Into<String>) -> SubscribeError {
    SubscribeErrorModeled::ValidationException(ValidationException {
        message: Some(message.into()),
    })
    .into()
}

/// HTTP 403 `AccessDeniedException`: the caller may not act on the resource the request
/// named.
fn access_denied(message: impl Into<String>) -> SubscribeError {
    SubscribeErrorModeled::AccessDeniedException(AccessDeniedException {
        message: Some(message.into()),
    })
    .into()
}

/// The modelled error this operation answers a refused `Arn` with: the class comes from the
/// condition the value broke, as [`crate::state::rule_arn_refusal`] names it, so every
/// operation that names a rule by ARN answers one submitted value with the same code, status
/// and text.
///
/// Which class reaches which modelled shape, and the text it is stated with, live once in
/// [`crate::state::RuleArnRefusal::into_error`]; this operation supplies only its own two
/// error constructors, because the error enum is per-operation.
fn refused_arn(refusal: crate::state::RuleArnRefusal) -> SubscribeError {
    refusal.into_error(access_denied, invalid)
}

/// The `Subscribe` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct Subscribe<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> Subscribe<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for Subscribe<Eng>
{
    type Input = SubscribeInput;
    type Output = SubscribeOutput;
    type Error = SubscribeError;

    const NAME: &'static str = "Subscribe";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::SUBSCRIBE_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::SUBSCRIBE_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use crate::state as st;

        let region = st::request_region(ctx.parts());

        // The `Arn` is judged FIRST, and by what it NAMES before the form it is in: a
        // request that addresses a resource by ARN is authorized on that resource ahead of
        // being validated or looked up, so a value naming a resource type no policy for
        // these actions can grant is refused 403 here, ahead of every test below
        // (`crate::state::rule_arn`, which is why the member carries `skip_validation` in
        // `super::types`).
        if let Some(refusal) = st::rule_arn_refusal(&input.arn) {
            return Err(refused_arn(refusal));
        }

        let target_list = std::slice::from_ref(&input.target);
        // The type a caller subscribes an address with must be one the service publishes:
        // the modelled pattern accepts any run of letters, so the restriction is the
        // service's, and this path states it exactly as the create and update paths do.
        if let Some(reason) = st::target_types_violation(target_list) {
            return Err(invalid(reason));
        }
        // ONE target, normalized by the ONE function that normalizes a target: a target
        // that did not carry both of its members is refused with the text
        // `crate::state` declares for that class, exactly as the create and update paths
        // refuse it, so this handler words nothing of its own for it.
        let target = st::rule_target_from(&input.target).map_err(misconfigured)?;
        let fingerprint = st::fingerprint(&[
            input.arn.clone(),
            target.target_type.clone(),
            target.target_address.clone(),
        ]);

        let Some(state) = st::service_state(&*self.engine) else {
            // This service's store is the shared `InMemoryEngine`. Mounted on any other
            // engine there is no notification-rule store to subscribe on, which is a
            // "not written for this engine" condition, not a client error.
            return Err(crate::scaffolded::Scaffolded::not_implemented(
                "Subscribe (no state store on this engine)",
            ));
        };
        let mut store = state.lock();

        // Read with the request's own region, for the same reason the rule lookup below
        // is: a token first used at another regional endpoint bought a subscription on a
        // rule this endpoint does not hold, so it has no record here.
        //
        // When the replay is judged, and the sentence a replay that changed a parameter is
        // refused with, are the ledger's business and live beside it
        // (`crate::state::replayed_request`), exactly as the bound below takes its sentence
        // from the bound itself: this path supplies only the modelled error constructor that
        // class reaches, so it words nothing of its own that could drift from the text the
        // create path states.
        if let Some(previous) = store
            .replayed_request(
                &region,
                Self::NAME,
                input.client_request_token.as_deref(),
                &fingerprint,
            )
            .map_err(invalid)?
        {
            // Same token, same parameters: report the rule that token subscribed on.
            return Ok(SubscribeOutput {
                arn: Some(previous.arn.clone()),
            });
        }

        // Upsert: an address already subscribed to this rule is one subscription, whose
        // type the new call re-states; a new address is appended, up to the modelled
        // maximum the rule's `Targets` list carries.
        //
        // ONE region-scoped lookup, through the accessor every handler in this crate that
        // mutates a stored rule resolves it with: the rule the write below changes is the
        // very rule the region predicate admitted, so the write cannot drift away from
        // it. A rule this region does not hold is not found.
        let arn = input.arn.clone();
        {
            let Some(rule) = store.rule_in_region_mut(&region, &arn) else {
                // This operation names the missing rule by the whole ARN it was given.
                return Err(SubscribeErrorModeled::ResourceNotFoundException(
                    ResourceNotFoundException {
                        message: Some(st::no_rule_with_identifier(&arn)),
                    },
                )
                .into());
            };
            let attached = match rule
                .targets
                .iter_mut()
                .find(|existing| existing.target_address == target.target_address)
            {
                // An address the rule already carries keeps its ONE subscription, so the
                // only thing this call can leave different there is the type it is
                // subscribed with: re-stating the type the rule already holds writes
                // nothing, here or in the account-wide registry (see
                // `register_target`, which keeps the subscription it already holds).
                Some(existing) => {
                    let restated = existing.target_type == target.target_type;
                    existing.target_type = target.target_type.clone();
                    !restated
                }
                None => {
                    if rule.targets.len() >= st::MAX_TARGETS_PER_RULE {
                        // The bound's refusal sentence is the one `crate::state` declares
                        // beside the bound itself, as every other bound this service keeps
                        // states its own: this path words nothing of its own that could
                        // drift from the text the bound declares.
                        return Err(misconfigured(st::over_target_limit()));
                    }
                    rule.targets.push(target.clone());
                    true
                }
            };
            // Subscribing MODIFIES the rule, so a call that leaves it carrying different
            // targets moves the instant the rule reports as the one it was most recently
            // updated at — the same step every other mutator of a stored rule in this
            // crate takes. A call that re-states a subscription the rule already holds
            // modified nothing, so it leaves that instant alone too, which is what keeps
            // a repeated request at the same state.
            if attached {
                rule.last_modified_timestamp = st::now_timestamp();
            }
        }
        store.register_target(&arn, &target);
        if let Some(token) = input.client_request_token.as_deref() {
            store.remember_idempotent_request(
                &region,
                Self::NAME,
                token,
                st::IdempotentRequest {
                    arn: arn.clone(),
                    fingerprint,
                    // What this token wrote is the SUBSCRIPTION — the (address, type)
                    // pair, which is the unit this store holds — so naming it is what
                    // lets the store forget the token the moment that subscription is
                    // dropped, whether the address left the rule or the rule restated it
                    // with another type: a replay then subscribes the address with this
                    // type again instead of reporting an association the rule no longer
                    // carries.
                    subscribed_target: Some(target.clone()),
                },
            );
        }

        Ok(SubscribeOutput { arn: Some(arn) })
    }
}
